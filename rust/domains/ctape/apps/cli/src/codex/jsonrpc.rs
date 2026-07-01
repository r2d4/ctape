use std::collections::VecDeque;

use serde_json::{Value, json};

use crate::codex::transport::Transport;
use crate::error::{Error, Result};

#[derive(Debug)]
pub(super) enum Message {
    Notification { method: String, params: Value },
    Response { id: u64, result: Option<Value> },
}

pub(super) struct JsonRpc {
    transport: Transport,
    next_id: u64,
    pending: VecDeque<Message>,
}

impl JsonRpc {
    pub(super) const fn new(transport: Transport) -> Self {
        Self {
            transport,
            next_id: 1,
            pending: VecDeque::new(),
        }
    }

    pub(super) fn request(&mut self, method: &str, params: &Value) -> Result<Value> {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.send(&json!({
            "id": id,
            "method": method,
            "params": params,
        }))?;

        loop {
            match self.read_transport()? {
                Some(Message::Response {
                    id: response_id,
                    result,
                }) if response_id == id => {
                    return result.ok_or_else(|| {
                        Error::Protocol(format!("response for {method} omitted result"))
                    });
                }
                Some(message @ (Message::Response { .. } | Message::Notification { .. })) => {
                    self.pending.push_back(message);
                }
                None => return Err(Error::Protocol(format!("eof before {method} response"))),
            }
        }
    }

    pub(super) fn notify(&mut self, method: &str, params: &Value) -> Result<()> {
        self.send(&json!({
            "method": method,
            "params": params,
        }))
    }

    pub(super) fn drain_pending(&mut self) -> Vec<Message> {
        self.pending.drain(..).collect()
    }

    fn read_transport(&mut self) -> Result<Option<Message>> {
        let Some(line) = self.transport.read_line()? else {
            return Ok(None);
        };
        let value: Value = serde_json::from_str(&line)?;
        if let Some(error) = value.get("error") {
            return Err(Error::AppServer(error.to_string()));
        }
        if let Some(id) = value.get("id") {
            let response_id = id.as_u64().ok_or_else(|| {
                Error::Protocol("response id must be an unsigned integer".to_owned())
            })?;
            return Ok(Some(Message::Response {
                id: response_id,
                result: value.get("result").cloned(),
            }));
        }

        let method = value
            .get("method")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Protocol("notification omitted method".to_owned()))?
            .to_owned();
        let params = value.get("params").cloned().unwrap_or_else(|| json!({}));
        Ok(Some(Message::Notification { method, params }))
    }

    fn send(&mut self, value: &Value) -> Result<()> {
        self.transport.write_line(&serde_json::to_string(&value)?)
    }
}
