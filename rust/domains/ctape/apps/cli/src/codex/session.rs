use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::diff::{self, Record};
use crate::error::Result;

pub(super) struct Tail {
    path: PathBuf,
    offset: u64,
    pending: String,
}

#[derive(Deserialize)]
struct SessionLine {
    #[serde(rename = "type")]
    record_type: String,
    payload: Option<Value>,
}

#[derive(Deserialize)]
struct ApplyPatchPayload {
    #[serde(rename = "type")]
    payload_type: String,
    call_id: Option<String>,
    name: String,
    input: String,
}

impl Tail {
    pub(super) fn open(path: impl Into<PathBuf>) -> Result<Option<Self>> {
        let path = path.into();
        let Some(offset) = file_len(&path)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            path,
            offset,
            pending: String::new(),
        }))
    }

    pub(super) fn drain(&mut self, thread_id: &str) -> Result<Vec<Record>> {
        let Some(appended) = self.read_appended()? else {
            return Ok(Vec::new());
        };
        let text = format!("{}{}", self.pending, appended);
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines
            .pop()
            .unwrap_or_default()
            .clone_into(&mut self.pending);

        let mut records = Vec::new();
        for line in lines {
            records.extend(records_from_line(thread_id, line));
        }
        Ok(records)
    }

    fn read_appended(&mut self) -> Result<Option<String>> {
        let Some(file_size) = file_len(&self.path)? else {
            return Ok(None);
        };
        if file_size < self.offset {
            self.offset = 0;
            self.pending.clear();
        }
        if file_size == self.offset {
            return Ok(None);
        }

        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.offset))?;
        let mut appended = String::new();
        file.read_to_string(&mut appended)?;
        self.offset = file_size;
        Ok(Some(appended))
    }
}

fn file_len(path: &Path) -> Result<Option<u64>> {
    match path.metadata() {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn records_from_line(thread_id: &str, line: &str) -> Vec<Record> {
    let Ok(session_line) = serde_json::from_str::<SessionLine>(line) else {
        return Vec::new();
    };
    if session_line.record_type != "response_item" {
        return Vec::new();
    }
    let Some(payload) = session_line.payload else {
        return Vec::new();
    };
    let Ok(payload) = serde_json::from_value::<ApplyPatchPayload>(payload) else {
        return Vec::new();
    };
    if payload.payload_type != "custom_tool_call" || payload.name != "apply_patch" {
        return Vec::new();
    }

    let item_id = payload
        .call_id
        .unwrap_or_else(|| format!("session-{thread_id}"));
    diff::normalize_apply_patch(thread_id, &item_id, &item_id, &payload.input)
}

#[cfg(test)]
mod tests {
    use super::records_from_line;
    use crate::diff::{Body, Kind};

    #[test]
    fn decodes_apply_patch_response_item() {
        let line = r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"call_1","name":"apply_patch","input":"*** Begin Patch\n*** Add File: src/lib.rs\n+pub fn run() {}\n*** End Patch\n"}}"#;

        let records = records_from_line("thread-1", line);

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].thread_id, "thread-1");
        assert_eq!(records[0].item_id, "call_1");
        assert_eq!(records[0].path, "src/lib.rs");
        assert_eq!(records[0].kind, Kind::Added);
        assert!(matches!(records[0].body, Body::Patch(_)));
    }

    #[test]
    fn ignores_non_patch_records() {
        let records = records_from_line(
            "thread-1",
            r#"{"type":"response_item","payload":{"type":"message","content":[]}}"#,
        );

        assert!(records.is_empty());
    }
}
