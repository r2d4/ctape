use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::diff::{Kind, Record};
use crate::render::InteractiveState;
use crate::render::diff;

pub(super) fn draw(frame: &mut Frame<'_>, state: &dyn InteractiveState) {
    let chunks = chunks(frame.area());
    draw_header(frame, chunks[0], state);
    draw_body(frame, chunks[1], state);
    draw_footer(frame, chunks[2], state);
}

pub(super) fn body_width(area: Rect) -> u16 {
    chunks(area)[1].width
}

pub(super) fn body_height(area: Rect) -> u16 {
    chunks(area)[1].height
}

pub(super) fn body_lines_for_records(records: &[Record], width: u16) -> Vec<Line<'static>> {
    diff_lines(records, width)
}

pub(super) fn tail_scroll(row_count: usize, height: u16) -> u16 {
    let scroll = row_count.saturating_sub(usize::from(height));
    u16::try_from(scroll).unwrap_or(u16::MAX)
}

fn chunks(area: Rect) -> Vec<Rect> {
    Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area)
        .to_vec()
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &dyn InteractiveState) {
    let thread_text = format!(
        "threads {}/{}/{} active {} diffs {}",
        state.observed_thread_count(),
        state.attached_thread_count(),
        state.failed_thread_count(),
        state.active_thread_count(),
        state.record_count(),
    );
    let lines = vec![
        Line::from(vec![
            Span::styled("ctape", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" "),
            Span::styled(state.status_label(), status_style(state.status_label())),
            Span::raw(format!(" source {}", state.source_label())),
        ]),
        Line::from(thread_text),
    ];
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_body(frame: &mut Frame<'_>, area: Rect, state: &dyn InteractiveState) {
    let lines = state.body_lines();
    if lines.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "No diffs yet.",
                Style::default().fg(Color::DarkGray),
            ))),
            area,
        );
        return;
    }

    let scroll = usize::from(state.scroll());
    let end = scroll
        .saturating_add(usize::from(area.height))
        .min(lines.len());
    let visible = lines.get(scroll..end).map_or_else(Vec::new, <[_]>::to_vec);

    if visible.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "No diffs yet.",
                Style::default().fg(Color::DarkGray),
            ))),
            area,
        );
        return;
    }

    frame.render_widget(Paragraph::new(visible), area);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, state: &dyn InteractiveState) {
    let text = if let Some(error) = state.error_message() {
        error.to_owned()
    } else if state.at_bottom() {
        "wheel k/j PgUp/PgDn scroll  End bottom  q quit".to_owned()
    } else if state.newer() == 0 {
        "scrollback  End bottom  q quit".to_owned()
    } else {
        format!("scrollback  {} new  End bottom  q quit", state.newer())
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            text,
            Style::default().fg(Color::DarkGray),
        ))),
        area,
    );
}

fn diff_lines(records: &[Record], width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    for record in records {
        let header = vec![
            Span::styled(record.kind.as_str().to_owned(), kind_style(&record.kind)),
            Span::raw(" "),
            Span::styled(
                record.path.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ];
        lines.extend(diff::wrapped_lines_from_spans(&header, width));

        if let Some(path) = &record.moved_path {
            let moved = vec![
                Span::styled("from", Style::default().fg(Color::DarkGray)),
                Span::raw(" "),
                Span::raw(path.clone()),
            ];
            lines.extend(diff::wrapped_lines_from_spans(&moved, width));
        }

        lines.extend(diff::lines_for_record(record, width));
        lines.push(Line::default());
    }
    lines
}

fn kind_style(kind: &Kind) -> Style {
    let color = match kind {
        Kind::Added => Color::Green,
        Kind::Deleted => Color::Red,
        Kind::Modified => Color::Cyan,
        Kind::Moved => Color::Yellow,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn status_style(status: &str) -> Style {
    match status {
        "connected" => Style::default().fg(Color::Green),
        "error" => Style::default().fg(Color::Red),
        _ => Style::default().fg(Color::Yellow),
    }
}

#[cfg(test)]
mod tests {
    use crate::diff::{Body, Kind, PatchBody, PatchLine, Record};

    use super::{body_lines_for_records, tail_scroll};

    #[test]
    fn renders_only_one_file_header_and_wraps_rows() {
        let record = Record {
            thread_id: "thread-id".to_owned(),
            turn_id: "turn".to_owned(),
            item_id: "item".to_owned(),
            change_index: 0,
            sequence: 7,
            path: "src/very_long_path_name.rs".to_owned(),
            moved_path: Some("src/old.rs".to_owned()),
            kind: Kind::Modified,
            raw: String::new(),
            body: Body::Patch(PatchBody {
                lines: vec![
                    PatchLine::Header("*** Update File: src/very_long_path_name.rs".to_owned()),
                    PatchLine::Hunk("@@".to_owned()),
                    PatchLine::Delete("old line".to_owned()),
                    PatchLine::Insert("new line".to_owned()),
                ],
            }),
        };

        let lines = body_lines_for_records(std::slice::from_ref(&record), 24);
        let text = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(tail_scroll(lines.len(), 4) > 0);
        assert!(!text.contains("*** Update File"));
        assert!(!text.contains("thread-id"));
        assert!(!text.contains("#7"));
        assert_eq!(text.matches("modified").count(), 1);
    }
}
