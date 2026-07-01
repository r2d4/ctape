use diffy::{Line, Patch};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Added,
    Deleted,
    Modified,
    Moved,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Record {
    pub(super) thread_id: String,
    pub(super) turn_id: String,
    pub(super) item_id: String,
    pub(super) change_index: usize,
    pub(super) sequence: u64,
    pub(super) path: String,
    pub(super) moved_path: Option<String>,
    pub(super) kind: Kind,
    pub(super) raw: String,
    pub(super) body: Body,
}

#[cfg(test)]
impl Record {
    pub(super) fn test(body: Body) -> Self {
        Self {
            thread_id: "thread".to_owned(),
            turn_id: "turn".to_owned(),
            item_id: "item".to_owned(),
            change_index: 0,
            sequence: 0,
            path: "src/main.rs".to_owned(),
            moved_path: None,
            kind: Kind::Modified,
            raw: String::new(),
            body,
        }
    }

    pub(super) fn test_patch(lines: Vec<PatchLine>) -> Self {
        Self::test(Body::Patch(PatchBody { lines }))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Body {
    AddedContent(String),
    DeletedContent(String),
    Patch(PatchBody),
    UnifiedDiff(ParsedPatch),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PatchBody {
    pub(super) lines: Vec<PatchLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PatchLine {
    Header(String),
    Hunk(String),
    Insert(String),
    Delete(String),
    Context(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ParsedPatch {
    pub(super) original: Option<String>,
    pub(super) modified: Option<String>,
    pub(super) hunks: Vec<Hunk>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Hunk {
    pub(super) old_range: String,
    pub(super) new_range: String,
    pub(super) old_start: usize,
    pub(super) new_start: usize,
    pub(super) function_context: Option<String>,
    pub(super) lines: Vec<ParsedLine>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ParsedLine {
    Context(String),
    Delete(String),
    Insert(String),
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct PatchNotification {
    thread_id: String,
    turn_id: String,
    item_id: String,
    changes: Vec<Change>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Change {
    path: String,
    kind: ChangeKind,
    diff: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ChangeKind {
    Add,
    Delete,
    Update { move_path: Option<String> },
}

struct RecordInput<'a> {
    path: String,
    kind: Kind,
    moved_path: Option<String>,
    raw: &'a str,
}

struct PatchSection {
    path: String,
    moved_path: Option<String>,
    kind: Kind,
    lines: Vec<PatchLine>,
    raw_lines: Vec<String>,
}

impl PatchNotification {
    pub(super) const fn new(
        thread_id: String,
        turn_id: String,
        item_id: String,
        changes: Vec<Change>,
    ) -> Self {
        Self {
            thread_id,
            turn_id,
            item_id,
            changes,
        }
    }
}

impl Change {
    pub(super) const fn new(path: String, kind: ChangeKind, diff: String) -> Self {
        Self { path, kind, diff }
    }
}

impl Kind {
    pub(super) const fn as_str(&self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Deleted => "deleted",
            Self::Modified => "modified",
            Self::Moved => "moved",
        }
    }
}

pub(super) fn normalize(notification: PatchNotification) -> Vec<Record> {
    let thread_id = notification.thread_id;
    let turn_id = notification.turn_id;
    let item_id = notification.item_id;

    notification
        .changes
        .into_iter()
        .enumerate()
        .filter_map(|(index, change)| {
            record_from_change(&thread_id, &turn_id, &item_id, index, change)
        })
        .collect()
}

pub(super) fn normalize_turn_diff(thread_id: &str, turn_id: &str, raw: &str) -> Vec<Record> {
    if raw.trim().is_empty() {
        return Vec::new();
    }

    split_aggregate_diff(raw)
        .into_iter()
        .enumerate()
        .filter_map(|(index, segment)| {
            let body = patch_body(&segment);
            let path = diff_path(body)
                .or_else(|| git_diff_path(&segment))
                .unwrap_or_else(|| "turn.diff".to_owned());
            let kind = diff_kind(body);
            let item_id = format!("turn-diff:{path}");
            record_from_unified_diff(
                thread_id,
                turn_id,
                &item_id,
                index,
                RecordInput {
                    path,
                    kind,
                    moved_path: None,
                    raw: body,
                },
            )
        })
        .collect()
}

pub(super) fn normalize_apply_patch(
    thread_id: &str,
    turn_id: &str,
    item_id: &str,
    raw: &str,
) -> Vec<Record> {
    parse_apply_patch(raw)
        .into_iter()
        .enumerate()
        .map(|(change_index, section)| Record {
            thread_id: thread_id.to_owned(),
            turn_id: turn_id.to_owned(),
            item_id: item_id.to_owned(),
            change_index,
            sequence: 0,
            path: section.path,
            moved_path: section.moved_path,
            kind: section.kind,
            raw: section.raw_lines.join("\n"),
            body: Body::Patch(PatchBody {
                lines: section.lines,
            }),
        })
        .collect()
}

fn record_from_change(
    thread_id: &str,
    turn_id: &str,
    item_id: &str,
    change_index: usize,
    change: Change,
) -> Option<Record> {
    let (kind, moved_path) = match change.kind {
        ChangeKind::Add => (Kind::Added, None),
        ChangeKind::Delete => (Kind::Deleted, None),
        ChangeKind::Update { move_path: None } => (Kind::Modified, None),
        ChangeKind::Update {
            move_path: Some(path),
        } => (Kind::Moved, Some(path)),
    };
    let body = match kind {
        Kind::Added => Some(Body::AddedContent(change.diff.clone())),
        Kind::Deleted => Some(Body::DeletedContent(change.diff.clone())),
        Kind::Modified | Kind::Moved => parse_patch(&change.diff).map(Body::UnifiedDiff),
    }?;

    Some(Record {
        thread_id: thread_id.to_owned(),
        turn_id: turn_id.to_owned(),
        item_id: item_id.to_owned(),
        change_index,
        sequence: 0,
        path: change.path,
        moved_path,
        kind,
        raw: change.diff,
        body,
    })
}

fn parse_apply_patch(raw: &str) -> Vec<PatchSection> {
    let mut sections = Vec::new();
    let mut current: Option<PatchSection> = None;

    for line in raw.lines() {
        if line == "*** Begin Patch" || line == "*** End Patch" {
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Add File: ") {
            push_section(&mut sections, current.take());
            current = Some(PatchSection::new(path, Kind::Added, line));
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Delete File: ") {
            push_section(&mut sections, current.take());
            current = Some(PatchSection::new(path, Kind::Deleted, line));
            continue;
        }
        if let Some(path) = line.strip_prefix("*** Update File: ") {
            push_section(&mut sections, current.take());
            current = Some(PatchSection::new(path, Kind::Modified, line));
            continue;
        }

        let Some(section) = current.as_mut() else {
            continue;
        };
        section.push_raw(line);
        if let Some(path) = line.strip_prefix("*** Move to: ") {
            let old_path = std::mem::replace(&mut section.path, path.to_owned());
            section.moved_path = Some(old_path);
            section.kind = Kind::Moved;
            section.lines.push(PatchLine::Header(line.to_owned()));
        } else if line.starts_with("@@") {
            section.lines.push(PatchLine::Hunk(line.to_owned()));
        } else if let Some(text) = line.strip_prefix('+') {
            section.lines.push(PatchLine::Insert(text.to_owned()));
        } else if let Some(text) = line.strip_prefix('-') {
            section.lines.push(PatchLine::Delete(text.to_owned()));
        } else {
            section.lines.push(PatchLine::Context(line.to_owned()));
        }
    }

    push_section(&mut sections, current);
    sections
}

fn push_section(sections: &mut Vec<PatchSection>, section: Option<PatchSection>) {
    let Some(section) = section else {
        return;
    };
    if !section.lines.is_empty() {
        sections.push(section);
    }
}

impl PatchSection {
    fn new(path: &str, kind: Kind, header: &str) -> Self {
        Self {
            path: path.to_owned(),
            moved_path: None,
            kind,
            lines: vec![PatchLine::Header(header.to_owned())],
            raw_lines: vec![header.to_owned()],
        }
    }

    fn push_raw(&mut self, line: &str) {
        self.raw_lines.push(line.to_owned());
    }
}

fn record_from_unified_diff(
    thread_id: &str,
    turn_id: &str,
    item_id: &str,
    change_index: usize,
    input: RecordInput<'_>,
) -> Option<Record> {
    let parsed = parse_patch(input.raw)?;

    Some(Record {
        thread_id: thread_id.to_owned(),
        turn_id: turn_id.to_owned(),
        item_id: item_id.to_owned(),
        change_index,
        sequence: 0,
        path: input.path,
        moved_path: input.moved_path,
        kind: input.kind,
        raw: input.raw.to_owned(),
        body: Body::UnifiedDiff(parsed),
    })
}

fn split_aggregate_diff(raw: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();

    for line in raw.split_inclusive('\n') {
        if line.starts_with("diff --git ") && !current.is_empty() {
            segments.push(current);
            current = String::new();
        }
        current.push_str(line);
    }

    if !current.is_empty() {
        segments.push(current);
    }

    segments
}

fn patch_body(segment: &str) -> &str {
    for (index, _) in segment.match_indices("--- ") {
        if segment[..index]
            .lines()
            .next_back()
            .is_none_or(|line| !line.starts_with('-'))
        {
            return &segment[index..];
        }
    }
    segment
}

fn diff_path(body: &str) -> Option<String> {
    let modified = header_path(body, "+++ ");
    if modified.as_deref() != Some("/dev/null") {
        return modified;
    }

    header_path(body, "--- ")
}

fn diff_kind(body: &str) -> Kind {
    let original = header_path(body, "--- ");
    let modified = header_path(body, "+++ ");

    if original.as_deref() == Some("/dev/null") {
        Kind::Added
    } else if modified.as_deref() == Some("/dev/null") {
        Kind::Deleted
    } else {
        Kind::Modified
    }
}

fn header_path(body: &str, prefix: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .and_then(normalize_path)
}

fn git_diff_path(segment: &str) -> Option<String> {
    segment
        .lines()
        .find_map(|line| line.strip_prefix("diff --git "))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(normalize_path)
}

fn normalize_path(value: &str) -> Option<String> {
    let path = value.split_whitespace().next()?.trim_matches('"');
    if path.is_empty() {
        return None;
    }
    if path == "/dev/null" {
        return Some(path.to_owned());
    }
    Some(
        path.strip_prefix("a/")
            .or_else(|| path.strip_prefix("b/"))
            .unwrap_or(path)
            .to_owned(),
    )
}

fn parse_patch(raw: &str) -> Option<ParsedPatch> {
    if !looks_like_unified_diff(raw) {
        return None;
    }
    let patch = Patch::from_str(raw).ok()?;
    Some(ParsedPatch {
        original: patch.original().map(ToOwned::to_owned),
        modified: patch.modified().map(ToOwned::to_owned),
        hunks: patch
            .hunks()
            .iter()
            .map(|hunk| Hunk {
                old_range: hunk.old_range().to_string(),
                new_range: hunk.new_range().to_string(),
                old_start: hunk.old_range().start(),
                new_start: hunk.new_range().start(),
                function_context: hunk.function_context().map(ToOwned::to_owned),
                lines: hunk
                    .lines()
                    .iter()
                    .map(|line| match line {
                        Line::Context(value) => ParsedLine::Context((*value).to_owned()),
                        Line::Delete(value) => ParsedLine::Delete((*value).to_owned()),
                        Line::Insert(value) => ParsedLine::Insert((*value).to_owned()),
                    })
                    .collect(),
            })
            .collect(),
    })
}

fn looks_like_unified_diff(raw: &str) -> bool {
    let has_original = raw.lines().any(|line| line.starts_with("--- "));
    let has_modified = raw.lines().any(|line| line.starts_with("+++ "));
    let has_hunk = raw.lines().any(|line| line.starts_with("@@ "));
    has_original && has_modified && has_hunk
}

#[cfg(test)]
mod tests {
    use super::{
        Body, Change, ChangeKind, Kind, ParsedLine, PatchLine, Record, normalize,
        normalize_apply_patch, normalize_turn_diff, parse_patch,
    };

    #[test]
    fn parses_unified_diff_lines() {
        let parsed = parse_patch("--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1 @@\n-old\n+new\n")
            .expect("expected parsed patch");

        assert_eq!(parsed.original.as_deref(), Some("a/src/main.rs"));
        assert_eq!(parsed.modified.as_deref(), Some("b/src/main.rs"));
        assert_eq!(
            parsed.hunks[0].lines,
            vec![
                ParsedLine::Delete("old\n".to_owned()),
                ParsedLine::Insert("new\n".to_owned()),
            ]
        );
    }

    #[test]
    fn drops_unparsable_update_records() {
        let records = normalize(super::PatchNotification::new(
            "thread-1".to_owned(),
            "turn-1".to_owned(),
            "item-1".to_owned(),
            vec![Change::new(
                "src/main.rs".to_owned(),
                ChangeKind::Update { move_path: None },
                "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-old\n+new\n*** End Patch\n"
                    .to_owned(),
            )],
        ));

        assert!(records.is_empty());
    }

    #[test]
    fn preserves_structured_add_content_records() {
        let records = normalize(super::PatchNotification::new(
            "thread-1".to_owned(),
            "turn-1".to_owned(),
            "item-1".to_owned(),
            vec![Change::new(
                "src/main.rs".to_owned(),
                ChangeKind::Add,
                "fn main() {}\n".to_owned(),
            )],
        ));

        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].body,
            Body::AddedContent("fn main() {}\n".to_owned())
        );
    }

    #[test]
    fn splits_aggregate_turn_diff_by_file() {
        let records = normalize_test_turn_diff(
            "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1 @@\n-old\n+new\ndiff --git a/src/lib.rs b/src/lib.rs\n--- /dev/null\n+++ b/src/lib.rs\n@@ -0,0 +1 @@\n+pub fn run() {}\n",
        );

        assert_main_and_lib_records(&records);
        assert!(matches!(records[1].body, Body::UnifiedDiff(_)));
    }

    #[test]
    fn splits_apply_patch_by_file_section() {
        let records = normalize_test_apply_patch(
            "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-old\n+new\n*** Add File: src/lib.rs\n+pub fn run() {}\n*** End Patch\n",
        );

        assert_main_and_lib_records(&records);
        assert!(matches!(
            &records[0].body,
            Body::Patch(body) if body.lines.contains(&PatchLine::Delete("old".to_owned()))
        ));
    }

    #[test]
    fn tracks_apply_patch_move_target() {
        let records = normalize_test_apply_patch(
            "*** Begin Patch\n*** Update File: old.rs\n*** Move to: new.rs\n@@\n-old\n+new\n*** End Patch\n",
        );

        assert_eq!(records.len(), 1);
        assert_eq!(records[0].path, "new.rs");
        assert_eq!(records[0].moved_path.as_deref(), Some("old.rs"));
        assert_eq!(records[0].kind, Kind::Moved);
    }

    fn normalize_test_turn_diff(raw: &str) -> Vec<Record> {
        normalize_turn_diff("thread-1", "turn-1", raw)
    }

    fn normalize_test_apply_patch(raw: &str) -> Vec<Record> {
        normalize_apply_patch("thread-1", "turn-1", "item-1", raw)
    }

    fn assert_main_and_lib_records(records: &[Record]) {
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].path, "src/main.rs");
        assert_eq!(records[0].kind, Kind::Modified);
        assert_eq!(records[1].path, "src/lib.rs");
        assert_eq!(records[1].kind, Kind::Added);
    }
}
