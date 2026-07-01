use serde::Deserialize;

use crate::diff;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PatchUpdated {
    thread_id: String,
    turn_id: String,
    item_id: String,
    changes: Vec<Change>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ItemCompleted {
    thread_id: String,
    turn_id: String,
    item: CompletedItem,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ItemStarted {
    thread_id: String,
    turn_id: String,
    item: CompletedItem,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TurnDiffUpdated {
    thread_id: String,
    turn_id: String,
    diff: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum CompletedItem {
    #[serde(rename = "fileChange")]
    FileChange { id: String, changes: Vec<Change> },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
struct Change {
    path: String,
    kind: ChangeKind,
    diff: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type")]
enum ChangeKind {
    #[serde(rename = "add")]
    Add,
    #[serde(rename = "delete")]
    Delete,
    #[serde(rename = "update")]
    Update {
        #[serde(rename = "move_path")]
        move_path: Option<String>,
    },
}

impl PatchUpdated {
    pub(super) fn into_diff_notification(self) -> diff::PatchNotification {
        let changes = self.changes.into_iter().map(Change::into_diff).collect();

        diff::PatchNotification::new(self.thread_id, self.turn_id, self.item_id, changes)
    }
}

impl ItemCompleted {
    pub(super) fn into_diff_notification(self) -> Option<diff::PatchNotification> {
        item_diff_notification(self.thread_id, self.turn_id, self.item)
    }
}

impl ItemStarted {
    pub(super) fn into_diff_notification(self) -> Option<diff::PatchNotification> {
        item_diff_notification(self.thread_id, self.turn_id, self.item)
    }
}

impl TurnDiffUpdated {
    pub(super) fn into_records(self) -> Vec<diff::Record> {
        diff::normalize_turn_diff(&self.thread_id, &self.turn_id, &self.diff)
    }
}

impl Change {
    fn into_diff(self) -> diff::Change {
        let kind = match self.kind {
            ChangeKind::Add => diff::ChangeKind::Add,
            ChangeKind::Delete => diff::ChangeKind::Delete,
            ChangeKind::Update { move_path } => diff::ChangeKind::Update { move_path },
        };
        diff::Change::new(self.path, kind, self.diff)
    }
}

fn item_diff_notification(
    thread_id: String,
    turn_id: String,
    item: CompletedItem,
) -> Option<diff::PatchNotification> {
    let CompletedItem::FileChange { id, changes } = item else {
        return None;
    };
    let changes = changes.into_iter().map(Change::into_diff).collect();

    Some(diff::PatchNotification::new(
        thread_id, turn_id, id, changes,
    ))
}
