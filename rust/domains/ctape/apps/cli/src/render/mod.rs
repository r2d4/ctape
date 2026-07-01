mod diff;
mod highlight;
mod interactive;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use crate::diff::Record;

pub(super) trait InteractiveState {
    fn source_label(&self) -> String;
    fn status_label(&self) -> &'static str;
    fn error_message(&self) -> Option<&str>;
    fn body_lines(&self) -> &[Line<'static>];
    fn record_count(&self) -> usize;
    fn observed_thread_count(&self) -> usize;
    fn attached_thread_count(&self) -> usize;
    fn failed_thread_count(&self) -> usize;
    fn active_thread_count(&self) -> usize;
    fn scroll(&self) -> u16;
    fn at_bottom(&self) -> bool;
    fn newer(&self) -> usize;
}

pub(super) fn draw_interactive(frame: &mut Frame<'_>, state: &dyn InteractiveState) {
    self::interactive::draw(frame, state);
}

pub(super) fn interactive_body_width(area: Rect) -> u16 {
    self::interactive::body_width(area)
}

pub(super) fn interactive_body_height(area: Rect) -> u16 {
    self::interactive::body_height(area)
}

pub(super) fn interactive_body_lines_for_records(
    records: &[Record],
    width: u16,
) -> Vec<Line<'static>> {
    self::interactive::body_lines_for_records(records, width)
}

pub(super) fn interactive_tail_scroll(row_count: usize, height: u16) -> u16 {
    self::interactive::tail_scroll(row_count, height)
}
