use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::{Duration, Instant};

use crate::args::Source;
use crate::codex::jsonrpc::{JsonRpc, Message};
use crate::codex::protocol::{ItemCompleted, ItemStarted, PatchUpdated, TurnDiffUpdated};
use crate::codex::session::Tail;
use crate::codex::transport::Transport;
use crate::codex::{StreamEvent, ThreadEvent, ThreadUpdate};
use crate::diff;
use crate::error::{Error, Result};
use serde_json::{Value, json};

const RECONCILE_INTERVAL: Duration = Duration::from_secs(3);
const TAIL_INTERVAL: Duration = Duration::from_millis(250);
const THREAD_LIST_PAGE_SIZE: u32 = 40;
const THREAD_LIST_MAX_THREADS: usize = 40;

pub(crate) struct Client {
    rpc: JsonRpc,
    subscriptions: BTreeSet<String>,
    tails: BTreeMap<String, Tail>,
}

#[derive(Clone, Debug, Default)]
struct ThreadRef {
    id: String,
    active: bool,
    path: Option<String>,
}

impl Client {
    pub(super) fn connect(source: &Source) -> Result<Self> {
        Ok(Self {
            rpc: JsonRpc::new(Transport::connect(source)?),
            subscriptions: BTreeSet::new(),
            tails: BTreeMap::new(),
        })
    }

    pub(super) fn initialize(&mut self) -> Result<()> {
        let _result = self.rpc.request(
            "initialize",
            &json!({
                "clientInfo": {
                    "name": "ctape",
                    "title": "ctape",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": {
                    "experimentalApi": true,
                    "requestAttestation": false,
                },
            }),
        )?;
        self.rpc.notify("initialized", &json!({}))
    }

    pub(super) fn run<F>(&mut self, emit: &mut F) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        self.reconcile_observable_threads(emit)?;
        let mut next_reconcile = Instant::now() + RECONCILE_INTERVAL;
        loop {
            self.drain_tails(emit)?;
            self.process_queued_notifications(emit)?;
            if Instant::now() >= next_reconcile {
                self.reconcile_observable_threads(emit)?;
                next_reconcile = Instant::now() + RECONCILE_INTERVAL;
            }
            thread::sleep(TAIL_INTERVAL);
        }
    }

    fn attach_thread<F>(&mut self, thread: ThreadRef, emit: &mut F) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        emit_thread(emit, thread.id.clone(), ThreadUpdate::Observed)?;
        if thread.active {
            emit_thread(emit, thread.id.clone(), ThreadUpdate::Active(true))?;
        }
        if self.subscriptions.contains(&thread.id) {
            return Ok(());
        }

        match self.resume_thread(&thread.id) {
            Ok(resumed) => {
                let thread_id = resumed.id;
                let active = thread.active || resumed.active;
                let path = resumed.path.or(thread.path);
                emit_thread(emit, thread_id.clone(), ThreadUpdate::Attached)?;
                emit_thread(emit, thread_id.clone(), ThreadUpdate::Active(active))?;
                self.subscriptions.insert(thread_id.clone());
                if let Some(path) = path
                    && let Some(tail) = Tail::open(path)?
                {
                    self.tails.insert(thread_id, tail);
                }
            }
            Err(Error::AppServer(_message)) => {
                emit_thread(emit, thread.id, ThreadUpdate::AttachFailed)?;
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    fn reconcile_observable_threads<F>(&mut self, emit: &mut F) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        let threads = self.list_threads()?;
        let selected_threads: BTreeSet<String> =
            threads.iter().map(|thread| thread.id.clone()).collect();
        for thread in threads {
            self.attach_thread(thread, emit)?;
        }
        self.detach_unselected_threads(&selected_threads, emit)
    }

    fn detach_unselected_threads<F>(
        &mut self,
        selected_threads: &BTreeSet<String>,
        emit: &mut F,
    ) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        let stale_threads: Vec<String> = self
            .subscriptions
            .difference(selected_threads)
            .cloned()
            .collect();
        for thread_id in stale_threads {
            self.unsubscribe_thread(&thread_id)?;
            self.subscriptions.remove(&thread_id);
            self.tails.remove(&thread_id);
            emit_thread(emit, thread_id, ThreadUpdate::Removed)?;
        }
        Ok(())
    }

    fn drain_tails<F>(&mut self, emit: &mut F) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        let thread_ids: Vec<String> = self.tails.keys().cloned().collect();
        for thread_id in thread_ids {
            let Some(tail) = self.tails.get_mut(&thread_id) else {
                continue;
            };
            for record in tail.drain(&thread_id)? {
                emit(StreamEvent::Record(Box::new(record)))?;
            }
        }
        Ok(())
    }

    fn process_queued_notifications<F>(&mut self, emit: &mut F) -> Result<()>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        let mut should_reconcile = false;
        for message in self.rpc.drain_pending() {
            let Message::Notification { method, params } = message else {
                continue;
            };
            should_reconcile |= Self::handle_notification(&method, params, emit)?;
        }
        if should_reconcile {
            self.reconcile_observable_threads(emit)?;
        }
        Ok(())
    }

    fn handle_notification<F>(method: &str, params: Value, emit: &mut F) -> Result<bool>
    where
        F: FnMut(StreamEvent) -> Result<()>,
    {
        if method == "item/fileChange/patchUpdated" {
            let notification: PatchUpdated = serde_json::from_value(params)?;
            for record in diff::normalize(notification.into_diff_notification()) {
                emit(StreamEvent::Record(Box::new(record)))?;
            }
            return Ok(false);
        } else if method == "turn/diff/updated" {
            let notification: TurnDiffUpdated = serde_json::from_value(params)?;
            for record in notification.into_records() {
                emit(StreamEvent::Record(Box::new(record)))?;
            }
            return Ok(false);
        } else if method == "item/started" {
            let notification: ItemStarted = serde_json::from_value(params)?;
            if let Some(notification) = notification.into_diff_notification() {
                for record in diff::normalize(notification) {
                    emit(StreamEvent::Record(Box::new(record)))?;
                }
            }
            return Ok(false);
        } else if method == "item/completed" {
            let notification: ItemCompleted = serde_json::from_value(params)?;
            if let Some(notification) = notification.into_diff_notification() {
                for record in diff::normalize(notification) {
                    emit(StreamEvent::Record(Box::new(record)))?;
                }
            }
            return Ok(false);
        } else if method == "thread/started" {
            return Ok(true);
        } else if method == "thread/status/changed"
            && let Some((thread_id, active)) = thread_status(&params)
        {
            emit_thread(emit, thread_id, ThreadUpdate::Active(active))?;
            return Ok(true);
        } else if matches!(
            method,
            "thread/closed" | "thread/archived" | "thread/unarchived"
        ) {
            return Ok(true);
        }
        Ok(false)
    }

    fn resume_thread(&mut self, thread_id: &str) -> Result<ThreadRef> {
        let params = json!({
            "threadId": thread_id,
            "excludeTurns": true,
        });
        let result = self.rpc.request("thread/resume", &params)?;
        let mut thread = result
            .get("thread")
            .map(parse_thread_ref)
            .transpose()?
            .unwrap_or_else(|| ThreadRef {
                id: thread_id.to_owned(),
                ..ThreadRef::default()
            });
        if thread.id.is_empty() {
            thread_id.clone_into(&mut thread.id);
        }
        Ok(thread)
    }

    fn unsubscribe_thread(&mut self, thread_id: &str) -> Result<()> {
        let params = json!({
            "threadId": thread_id,
        });
        let _result = self.rpc.request("thread/unsubscribe", &params)?;
        Ok(())
    }

    fn list_threads(&mut self) -> Result<Vec<ThreadRef>> {
        let result = self.rpc.request("thread/list", &thread_list_params())?;
        let mut threads = parse_thread_refs(&result)?;
        if threads.len() > THREAD_LIST_MAX_THREADS {
            threads.truncate(THREAD_LIST_MAX_THREADS);
        }
        Ok(threads)
    }
}

fn emit_thread<F>(emit: &mut F, thread_id: String, update: ThreadUpdate) -> Result<()>
where
    F: FnMut(StreamEvent) -> Result<()>,
{
    emit(StreamEvent::Thread(ThreadEvent { thread_id, update }))
}

fn thread_list_params() -> Value {
    json!({
        "limit": THREAD_LIST_PAGE_SIZE,
        "archived": false,
        "sortKey": "updated_at",
        "sourceKinds": [
            "cli",
            "vscode",
            "exec",
            "appServer",
            "subAgent",
            "subAgentReview",
            "subAgentCompact",
            "subAgentThreadSpawn",
            "subAgentOther",
            "unknown",
        ],
    })
}

fn thread_status(params: &Value) -> Option<(String, bool)> {
    let thread_id = params.get("threadId").and_then(Value::as_str)?.to_owned();
    let status_type = params
        .get("status")
        .and_then(|status| status.get("type"))
        .and_then(Value::as_str)?;
    Some((thread_id, status_type == "active"))
}

fn parse_thread_refs(result: &Value) -> Result<Vec<ThreadRef>> {
    let Some(data) = result.get("data").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };

    data.iter().map(parse_thread_ref).collect()
}

fn parse_thread_ref(thread: &Value) -> Result<ThreadRef> {
    if let Some(id) = thread.as_str() {
        return Ok(ThreadRef {
            id: id.to_owned(),
            ..ThreadRef::default()
        });
    }
    let id = thread
        .get("id")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| Error::Protocol("thread item omitted string id".to_owned()))?;
    let active = thread
        .get("status")
        .and_then(|status| status.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|status| status == "active");
    let path = thread
        .get("path")
        .and_then(Value::as_str)
        .filter(|path| !path.is_empty())
        .map(ToOwned::to_owned);
    Ok(ThreadRef { id, active, path })
}
