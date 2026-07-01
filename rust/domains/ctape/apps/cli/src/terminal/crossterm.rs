use std::io::{self, IsTerminal};
use std::sync::mpsc;
use std::time::Duration;

use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::text::Line;

use super::Mode;
use crate::args::Source;
use crate::codex;
use crate::codex::{StreamEvent, ThreadUpdate};
use crate::error::{Error, Result};
use crate::render;
use crate::state::State;

const POLL_INTERVAL: Duration = Duration::from_millis(100);

pub(super) fn mode() -> Mode {
    if io::stdin().is_terminal() && io::stdout().is_terminal() {
        Mode::Interactive
    } else {
        Mode::Stream
    }
}

pub(super) fn run(source: Source) -> Result<()> {
    let client = codex::connect(&source)?;
    let mut session = TerminalSession::enter()?;
    let (event_sender, event_receiver) = mpsc::channel();

    let _observer = std::thread::Builder::new()
        .name("ctape-observer".to_owned())
        .spawn(move || {
            let result = codex::observe(client, |event| {
                event_sender
                    .send(UiEvent::Stream(event))
                    .map_err(|_error| crate::error::Error::Protocol("TUI closed".to_owned()))
            });
            if let Err(error) = result {
                let _ignored = event_sender.send(UiEvent::Error(error));
            }
        })?;

    let mut state = UiState::new(source);

    loop {
        state.drain_events(&event_receiver)?;
        session.terminal.draw(|frame| {
            let body_height = render::interactive_body_height(frame.area());
            let body_width = render::interactive_body_width(frame.area());
            state.sync_tail_scroll(body_width, body_height);
            render::draw_interactive(frame, &state);
        })?;

        if event::poll(POLL_INTERVAL)? && drain_terminal_events(&mut state)? {
            break;
        }
    }

    Ok(())
}

enum UiEvent {
    Stream(StreamEvent),
    Error(Error),
}

struct TerminalSession {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalSession {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
            Clear(ClearType::All)
        )?;
        let backend = CrosstermBackend::new(io::stdout());
        let terminal = Terminal::new(backend)?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ignored = disable_raw_mode();
        let _ignored = execute!(
            self.terminal.backend_mut(),
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ignored = self.terminal.show_cursor();
    }
}

struct UiState {
    source: Source,
    state: State,
    render_cache: RenderCache,
    connected: bool,
    error: Option<String>,
    at_bottom: bool,
    scroll: u16,
    tail_scroll: u16,
    new_records_while_scrolled: usize,
}

impl UiState {
    const fn new(source: Source) -> Self {
        Self {
            source,
            state: State::new(),
            render_cache: RenderCache::new(),
            connected: false,
            error: None,
            at_bottom: true,
            scroll: 0,
            tail_scroll: 0,
            new_records_while_scrolled: 0,
        }
    }

    fn drain_events(&mut self, receiver: &mpsc::Receiver<UiEvent>) -> Result<()> {
        while let Ok(event) = receiver.try_recv() {
            match event {
                UiEvent::Stream(event) => match event {
                    StreamEvent::Connected => self.connected = true,
                    StreamEvent::Thread(event) => match event.update {
                        ThreadUpdate::Observed => self.state.observe_thread(event.thread_id),
                        ThreadUpdate::Attached => self.state.attach_thread(event.thread_id),
                        ThreadUpdate::AttachFailed => {
                            self.state.fail_thread_attach(event.thread_id);
                        }
                        ThreadUpdate::Active(active) => {
                            self.state.set_thread_active(event.thread_id, active);
                        }
                        ThreadUpdate::Removed => {
                            self.state.remove_thread(&event.thread_id);
                        }
                    },
                    StreamEvent::Record(record) => {
                        self.state.push(*record);
                        if self.at_bottom {
                            self.scroll = self.tail_scroll;
                        } else {
                            self.new_records_while_scrolled =
                                self.new_records_while_scrolled.saturating_add(1);
                        }
                    }
                },
                UiEvent::Error(error) => {
                    self.error = Some(error.to_string());
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn sync_tail_scroll(&mut self, width: u16, body_height: u16) {
        self.render_cache
            .refresh(self.state.records_by_sequence(), width);
        self.tail_scroll =
            render::interactive_tail_scroll(self.render_cache.lines.len(), body_height);
        if self.at_bottom || self.scroll > self.tail_scroll {
            self.scroll = self.tail_scroll;
        }
    }

    const fn scroll_up(&mut self, rows: u16) {
        self.at_bottom = false;
        self.scroll = self.scroll.saturating_sub(rows);
    }

    fn scroll_down(&mut self, rows: u16) {
        self.scroll = self.scroll.saturating_add(rows).min(self.tail_scroll);
        if self.scroll == self.tail_scroll {
            self.jump_to_bottom();
        }
    }

    const fn jump_to_top(&mut self) {
        self.at_bottom = false;
        self.scroll = 0;
    }

    const fn jump_to_bottom(&mut self) {
        self.scroll = self.tail_scroll;
        self.at_bottom = true;
        self.new_records_while_scrolled = 0;
    }
}

struct RenderCache {
    width: u16,
    record_count: usize,
    lines: Vec<Line<'static>>,
}

impl RenderCache {
    const fn new() -> Self {
        Self {
            width: 0,
            record_count: 0,
            lines: Vec::new(),
        }
    }

    fn refresh(&mut self, records: &[crate::diff::Record], width: u16) {
        let record_count = records.len();
        if self.width == width && self.record_count == record_count {
            return;
        }

        self.lines = render::interactive_body_lines_for_records(records, width);
        self.width = width;
        self.record_count = record_count;
    }
}

impl render::InteractiveState for UiState {
    fn source_label(&self) -> String {
        match &self.source {
            Source::Auto => "auto".to_owned(),
            Source::Proxy => "proxy".to_owned(),
            Source::Stdio => "stdio".to_owned(),
            Source::Unix(path) => format!("unix://{path}"),
            Source::WebSocket(address) => format!("ws://{address}"),
        }
    }

    fn status_label(&self) -> &'static str {
        if self.error.is_some() {
            "error"
        } else if self.connected {
            "connected"
        } else {
            "connecting"
        }
    }

    fn error_message(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn body_lines(&self) -> &[Line<'static>] {
        &self.render_cache.lines
    }

    fn record_count(&self) -> usize {
        self.state.len()
    }

    fn observed_thread_count(&self) -> usize {
        self.state.observed_thread_count()
    }

    fn attached_thread_count(&self) -> usize {
        self.state.attached_thread_count()
    }

    fn failed_thread_count(&self) -> usize {
        self.state.failed_thread_count()
    }

    fn active_thread_count(&self) -> usize {
        self.state.active_thread_count()
    }

    fn scroll(&self) -> u16 {
        self.scroll
    }

    fn at_bottom(&self) -> bool {
        self.at_bottom
    }

    fn newer(&self) -> usize {
        self.new_records_while_scrolled
    }
}

fn handle_key(key: KeyEvent, state: &mut UiState) -> bool {
    if key.kind != KeyEventKind::Press {
        return false;
    }

    match (key.code, key.modifiers) {
        (KeyCode::Char('c'), KeyModifiers::CONTROL) | (KeyCode::Char('q') | KeyCode::Esc, _) => {
            true
        }
        (KeyCode::Up | KeyCode::Char('k'), _) => {
            state.scroll_up(1);
            false
        }
        (KeyCode::Down | KeyCode::Char('j'), _) => {
            state.scroll_down(1);
            false
        }
        (KeyCode::PageUp, _) | (KeyCode::Char('u'), KeyModifiers::CONTROL) => {
            state.scroll_up(10);
            false
        }
        (KeyCode::PageDown, _) | (KeyCode::Char('d'), KeyModifiers::CONTROL) => {
            state.scroll_down(10);
            false
        }
        (KeyCode::Home, _) => {
            state.jump_to_top();
            false
        }
        (KeyCode::End | KeyCode::Char('g'), _) => {
            state.jump_to_bottom();
            false
        }
        _ => false,
    }
}

fn drain_terminal_events(state: &mut UiState) -> Result<bool> {
    loop {
        match event::read()? {
            Event::Key(key) => {
                if handle_key(key, state) {
                    return Ok(true);
                }
            }
            Event::Mouse(mouse) => handle_mouse(mouse.kind, state),
            Event::Resize(_, _) | Event::FocusGained | Event::FocusLost | Event::Paste(_) => {}
        }
        if !event::poll(Duration::ZERO)? {
            return Ok(false);
        }
    }
}

fn handle_mouse(kind: MouseEventKind, state: &mut UiState) {
    match kind {
        MouseEventKind::ScrollUp => state.scroll_up(3),
        MouseEventKind::ScrollDown => state.scroll_down(3),
        MouseEventKind::ScrollLeft
        | MouseEventKind::ScrollRight
        | MouseEventKind::Down(_)
        | MouseEventKind::Up(_)
        | MouseEventKind::Drag(_)
        | MouseEventKind::Moved => {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{UiEvent, UiState, handle_key};
    use crate::args::Source;
    use crate::codex::StreamEvent;
    use crate::diff::{PatchLine, Record};

    #[test]
    fn scrolls_back_until_bottom_jump() {
        let mut state = UiState::new(Source::Auto);
        push_record_event(&mut state);
        state.sync_tail_scroll(20, 3);

        assert!(state.at_bottom);
        assert!(state.scroll > 0);

        let quits = handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), &mut state);
        assert!(!quits);
        assert!(!state.at_bottom);

        let old_scroll = state.scroll;
        push_record_event(&mut state);
        state.sync_tail_scroll(20, 3);

        assert_eq!(state.scroll, old_scroll);
        assert_eq!(state.new_records_while_scrolled, 1);

        let quits = handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE), &mut state);
        assert!(!quits);
        assert!(state.at_bottom);
        assert_eq!(state.scroll, state.tail_scroll);
        assert_eq!(state.new_records_while_scrolled, 0);
    }

    fn push_record_event(state: &mut UiState) {
        let (sender, receiver) = mpsc::channel();
        sender
            .send(UiEvent::Stream(StreamEvent::Record(Box::new(record()))))
            .expect("test event receiver is open");
        state
            .drain_events(&receiver)
            .expect("record event drains successfully");
    }

    fn record() -> Record {
        Record::test_patch(vec![
            PatchLine::Hunk("@@".to_owned()),
            PatchLine::Delete("old line".to_owned()),
            PatchLine::Insert("new line".to_owned()),
            PatchLine::Context("context line".to_owned()),
            PatchLine::Context("more context".to_owned()),
        ])
    }
}
