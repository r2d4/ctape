//! Renders unified diffs with line numbers, gutter signs, and optional syntax
//! highlighting.
//!
//! Extracted from upstream Codex `codex-rs/tui/src/diff_render.rs`.

use std::path::Path;

use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::style::Stylize;
use ratatui::text::Line as RtLine;
use ratatui::text::Span as RtSpan;
use unicode_width::UnicodeWidthChar;

use crate::diff::{Body, ParsedLine, PatchBody, PatchLine, Record};
use crate::render::highlight::DiffScopeBackgroundRgbs;
use crate::render::highlight::diff_scope_background_rgbs;
use crate::render::highlight::exceeds_highlight_limits;
use crate::render::highlight::highlight_code_to_styled_spans;

const TAB_WIDTH: usize = 4;

const DARK_TC_ADD_LINE_BG_RGB: (u8, u8, u8) = (33, 58, 43);
const DARK_TC_DEL_LINE_BG_RGB: (u8, u8, u8) = (74, 34, 29);
const LIGHT_TC_ADD_LINE_BG_RGB: (u8, u8, u8) = (218, 251, 225);
const LIGHT_TC_DEL_LINE_BG_RGB: (u8, u8, u8) = (255, 235, 233);
const LIGHT_TC_ADD_NUM_BG_RGB: (u8, u8, u8) = (172, 238, 187);
const LIGHT_TC_DEL_NUM_BG_RGB: (u8, u8, u8) = (255, 206, 203);
const LIGHT_TC_GUTTER_FG_RGB: (u8, u8, u8) = (31, 35, 40);

const DARK_256_ADD_LINE_BG_IDX: u8 = 22;
const DARK_256_DEL_LINE_BG_IDX: u8 = 52;
const LIGHT_256_ADD_LINE_BG_IDX: u8 = 194;
const LIGHT_256_DEL_LINE_BG_IDX: u8 = 224;
const LIGHT_256_ADD_NUM_BG_IDX: u8 = 157;
const LIGHT_256_DEL_NUM_BG_IDX: u8 = 217;
const LIGHT_256_GUTTER_FG_IDX: u8 = 236;

#[derive(Clone, Copy)]
enum DiffLineType {
    Insert,
    Delete,
    Context,
}

#[derive(Clone, Copy, Debug)]
enum DiffTheme {
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DiffColorLevel {
    TrueColor,
    Ansi256,
    Ansi16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RichDiffColorLevel {
    TrueColor,
    Ansi256,
}

impl RichDiffColorLevel {
    const fn from_diff_color_level(level: DiffColorLevel) -> Option<Self> {
        match level {
            DiffColorLevel::TrueColor => Some(Self::TrueColor),
            DiffColorLevel::Ansi256 => Some(Self::Ansi256),
            DiffColorLevel::Ansi16 => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct ResolvedDiffBackgrounds {
    add: Option<Color>,
    del: Option<Color>,
}

#[derive(Clone, Copy, Debug)]
struct DiffRenderStyleContext {
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
}

pub(super) fn lines_for_record(record: &Record, width: usize) -> Vec<RtLine<'static>> {
    let lang = language_for_path(&record.path);
    let style_context = current_diff_render_style_context();
    let mut out = Vec::new();
    match &record.body {
        Body::AddedContent(content) => render_content(
            content,
            DiffLineType::Insert,
            &mut out,
            width,
            lang.as_deref(),
            style_context,
        ),
        Body::DeletedContent(content) => render_content(
            content,
            DiffLineType::Delete,
            &mut out,
            width,
            lang.as_deref(),
            style_context,
        ),
        Body::UnifiedDiff(patch) => {
            render_update(patch, &mut out, width, lang.as_deref(), style_context);
        }
        Body::Patch(patch) => {
            render_history_patch(patch, &mut out, width, lang.as_deref(), style_context);
        }
    }
    out
}

fn language_for_path(path: &str) -> Option<String> {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(ToOwned::to_owned)
}

fn render_content(
    content: &str,
    kind: DiffLineType,
    out: &mut Vec<RtLine<'static>>,
    width: usize,
    lang: Option<&str>,
    style_context: DiffRenderStyleContext,
) {
    let syntax_lines = lang.and_then(|language| highlight_code_to_styled_spans(content, language));
    let line_number_width = line_number_width(content.lines().count());
    for (i, raw) in content.lines().enumerate() {
        let syntax_spans = syntax_lines.as_ref().and_then(|lines| lines.get(i));
        push_record_line(
            out,
            i + 1,
            kind,
            raw,
            width,
            line_number_width,
            syntax_spans,
            style_context,
        );
    }
}

fn render_update(
    patch: &crate::diff::ParsedPatch,
    out: &mut Vec<RtLine<'static>>,
    width: usize,
    lang: Option<&str>,
    style_context: DiffRenderStyleContext,
) {
    let mut max_line_number = 0;
    let mut total_diff_bytes: usize = 0;
    let mut total_diff_lines: usize = 0;
    for h in &patch.hunks {
        let mut old_ln = h.old_start;
        let mut new_ln = h.new_start;
        for l in &h.lines {
            let text = match l {
                ParsedLine::Insert(t) | ParsedLine::Delete(t) | ParsedLine::Context(t) => t,
            };
            total_diff_bytes += text.len();
            total_diff_lines += 1;
            match l {
                ParsedLine::Insert(_) => {
                    max_line_number = max_line_number.max(new_ln);
                    new_ln += 1;
                }
                ParsedLine::Delete(_) => {
                    max_line_number = max_line_number.max(old_ln);
                    old_ln += 1;
                }
                ParsedLine::Context(_) => {
                    max_line_number = max_line_number.max(new_ln);
                    old_ln += 1;
                    new_ln += 1;
                }
            }
        }
    }

    let diff_lang = if exceeds_highlight_limits(total_diff_bytes, total_diff_lines) {
        None
    } else {
        lang
    };

    let line_number_width = line_number_width(max_line_number);
    let mut is_first_hunk = true;
    for h in &patch.hunks {
        if !is_first_hunk {
            let spacer = format!("{:width$} ", "", width = line_number_width.max(1));
            let spacer_span = RtSpan::styled(
                spacer,
                style_gutter_for(
                    DiffLineType::Context,
                    style_context.theme,
                    style_context.color_level,
                ),
            );
            out.push(RtLine::from(vec![spacer_span, "⋮".dim()]));
        }
        is_first_hunk = false;

        let hunk_syntax_lines = diff_lang.and_then(|language| {
            let hunk_text: String = h
                .lines
                .iter()
                .map(|line| match line {
                    ParsedLine::Insert(text)
                    | ParsedLine::Delete(text)
                    | ParsedLine::Context(text) => text.as_str(),
                })
                .collect();
            let syntax_lines = highlight_code_to_styled_spans(&hunk_text, language)?;
            (syntax_lines.len() == h.lines.len()).then_some(syntax_lines)
        });

        let mut old_ln = h.old_start;
        let mut new_ln = h.new_start;
        for (line_idx, l) in h.lines.iter().enumerate() {
            let syntax_spans = hunk_syntax_lines
                .as_ref()
                .and_then(|syntax_lines| syntax_lines.get(line_idx));
            match l {
                ParsedLine::Insert(text) => {
                    let s = text.trim_end_matches('\n');
                    push_record_line(
                        out,
                        new_ln,
                        DiffLineType::Insert,
                        s,
                        width,
                        line_number_width,
                        syntax_spans,
                        style_context,
                    );
                    new_ln += 1;
                }
                ParsedLine::Delete(text) => {
                    let s = text.trim_end_matches('\n');
                    push_record_line(
                        out,
                        old_ln,
                        DiffLineType::Delete,
                        s,
                        width,
                        line_number_width,
                        syntax_spans,
                        style_context,
                    );
                    old_ln += 1;
                }
                ParsedLine::Context(text) => {
                    let s = text.trim_end_matches('\n');
                    push_record_line(
                        out,
                        new_ln,
                        DiffLineType::Context,
                        s,
                        width,
                        line_number_width,
                        syntax_spans,
                        style_context,
                    );
                    old_ln += 1;
                    new_ln += 1;
                }
            }
        }
    }
}

fn render_history_patch(
    patch: &PatchBody,
    out: &mut Vec<RtLine<'static>>,
    width: usize,
    lang: Option<&str>,
    style_context: DiffRenderStyleContext,
) {
    let syntax_lines = lang.and_then(|language| syntax_lines_for_history_patch(patch, language));
    let mut syntax_index = 0;
    for line in &patch.lines {
        match line {
            PatchLine::Header(_) => {}
            PatchLine::Hunk(text) => {
                push_wrapped_line(out, text, width, Style::default().fg(Color::Magenta));
            }
            PatchLine::Insert(text) => {
                let syntax_spans = syntax_lines
                    .as_ref()
                    .and_then(|lines| lines.get(syntax_index));
                syntax_index += 1;
                push_patch_line(
                    out,
                    DiffLineType::Insert,
                    text,
                    width,
                    syntax_spans,
                    style_context,
                );
            }
            PatchLine::Delete(text) => {
                let syntax_spans = syntax_lines
                    .as_ref()
                    .and_then(|lines| lines.get(syntax_index));
                syntax_index += 1;
                push_patch_line(
                    out,
                    DiffLineType::Delete,
                    text,
                    width,
                    syntax_spans,
                    style_context,
                );
            }
            PatchLine::Context(text) => {
                let syntax_spans = syntax_lines
                    .as_ref()
                    .and_then(|lines| lines.get(syntax_index));
                syntax_index += 1;
                push_patch_line(
                    out,
                    DiffLineType::Context,
                    text,
                    width,
                    syntax_spans,
                    style_context,
                );
            }
        }
    }
}

fn syntax_lines_for_history_patch(
    patch: &PatchBody,
    lang: &str,
) -> Option<Vec<Vec<RtSpan<'static>>>> {
    let mut code = String::new();
    let mut line_count = 0;
    for line in &patch.lines {
        let text = match line {
            PatchLine::Insert(text) | PatchLine::Delete(text) | PatchLine::Context(text) => text,
            PatchLine::Header(_) | PatchLine::Hunk(_) => continue,
        };
        code.push_str(text);
        code.push('\n');
        line_count += 1;
    }

    if line_count == 0 || exceeds_highlight_limits(code.len(), line_count) {
        return None;
    }

    let syntax_lines = highlight_code_to_styled_spans(&code, lang)?;
    (syntax_lines.len() == line_count).then_some(syntax_lines)
}

fn push_wrapped_line(out: &mut Vec<RtLine<'static>>, text: &str, width: usize, style: Style) {
    let spans = [RtSpan::styled(text.to_owned(), style)];
    out.extend(wrapped_lines_from_spans(&spans, width));
}

fn push_patch_line(
    out: &mut Vec<RtLine<'static>>,
    kind: DiffLineType,
    text: &str,
    width: usize,
    syntax_spans: Option<&Vec<RtSpan<'static>>>,
    render_style: DiffRenderStyleContext,
) {
    let (sign_char, sign_style, content_style) = match kind {
        DiffLineType::Insert => (
            '+',
            style_sign_add(
                render_style.theme,
                render_style.color_level,
                render_style.diff_backgrounds,
            ),
            style_add(
                render_style.theme,
                render_style.color_level,
                render_style.diff_backgrounds,
            ),
        ),
        DiffLineType::Delete => (
            '-',
            style_sign_del(
                render_style.theme,
                render_style.color_level,
                render_style.diff_backgrounds,
            ),
            style_del(
                render_style.theme,
                render_style.color_level,
                render_style.diff_backgrounds,
            ),
        ),
        DiffLineType::Context => (' ', style_context(), style_context()),
    };
    let line_bg = style_line_bg_for(kind, render_style.diff_backgrounds);
    let available_content_cols = width.saturating_sub(3).max(1);
    let styled = syntax_spans.map_or_else(
        || vec![RtSpan::styled(text.to_owned(), content_style)],
        |spans| {
            spans
                .iter()
                .map(|span| {
                    let style = if matches!(kind, DiffLineType::Delete) {
                        span.style.add_modifier(Modifier::DIM)
                    } else {
                        span.style
                    };
                    RtSpan::styled(span.content.clone().into_owned(), style)
                })
                .collect()
        },
    );
    let wrapped_chunks = wrap_styled_spans(&styled, available_content_cols);

    for (index, chunk) in wrapped_chunks.into_iter().enumerate() {
        let mut row_spans: Vec<RtSpan<'static>> = Vec::new();
        if index == 0 {
            row_spans.push(RtSpan::raw("  "));
            row_spans.push(RtSpan::styled(sign_char.to_string(), sign_style));
        } else {
            row_spans.push(RtSpan::raw("   "));
        }
        row_spans.extend(chunk);
        out.push(RtLine::from(row_spans).style(line_bg));
    }
}

#[allow(clippy::too_many_arguments)]
fn push_record_line(
    out: &mut Vec<RtLine<'static>>,
    line_number: usize,
    kind: DiffLineType,
    text: &str,
    width: usize,
    line_number_width: usize,
    syntax_spans: Option<&Vec<RtSpan<'static>>>,
    style_context: DiffRenderStyleContext,
) {
    out.extend(push_wrapped_diff_line_inner_with_theme_and_color_level(
        line_number,
        kind,
        text,
        width,
        line_number_width,
        syntax_spans.map(Vec::as_slice),
        style_context.theme,
        style_context.color_level,
        style_context.diff_backgrounds,
    ));
}

fn current_diff_render_style_context() -> DiffRenderStyleContext {
    let theme = diff_theme();
    let color_level = diff_color_level();
    let diff_backgrounds = resolve_diff_backgrounds(theme, color_level);
    DiffRenderStyleContext {
        theme,
        color_level,
        diff_backgrounds,
    }
}

fn diff_theme() -> DiffTheme {
    match crate::terminal_palette::default_bg() {
        Some(bg) if crate::color::is_light(bg) => DiffTheme::Light,
        _ => DiffTheme::Dark,
    }
}

fn resolve_diff_backgrounds(
    theme: DiffTheme,
    color_level: DiffColorLevel,
) -> ResolvedDiffBackgrounds {
    resolve_diff_backgrounds_for(theme, color_level, diff_scope_background_rgbs())
}

fn resolve_diff_backgrounds_for(
    theme: DiffTheme,
    color_level: DiffColorLevel,
    scope_rgbs: DiffScopeBackgroundRgbs,
) -> ResolvedDiffBackgrounds {
    let rich = RichDiffColorLevel::from_diff_color_level(color_level);
    let default_backgrounds = default_diff_backgrounds(theme, color_level);
    let Some(rich_level) = rich else {
        return ResolvedDiffBackgrounds::default();
    };
    ResolvedDiffBackgrounds {
        add: scope_rgbs
            .inserted
            .map(|rgb| color_from_rgb_for_level(rgb, rich_level))
            .or(default_backgrounds.add),
        del: scope_rgbs
            .deleted
            .map(|rgb| color_from_rgb_for_level(rgb, rich_level))
            .or(default_backgrounds.del),
    }
}

fn default_diff_backgrounds(
    theme: DiffTheme,
    color_level: DiffColorLevel,
) -> ResolvedDiffBackgrounds {
    let Some(rich_level) = RichDiffColorLevel::from_diff_color_level(color_level) else {
        return ResolvedDiffBackgrounds::default();
    };
    ResolvedDiffBackgrounds {
        add: Some(add_line_bg(theme, rich_level)),
        del: Some(del_line_bg(theme, rich_level)),
    }
}

fn color_from_rgb_for_level(rgb: (u8, u8, u8), color_level: RichDiffColorLevel) -> Color {
    match color_level {
        RichDiffColorLevel::TrueColor => rgb_color(rgb),
        RichDiffColorLevel::Ansi256 => indexed_color(nearest_xterm_index(rgb)),
    }
}

fn diff_color_level() -> DiffColorLevel {
    match supports_color::on_cached(supports_color::Stream::Stdout) {
        Some(level) if level.has_16m => DiffColorLevel::TrueColor,
        Some(level) if level.has_256 => DiffColorLevel::Ansi256,
        Some(_) | None => DiffColorLevel::Ansi16,
    }
}

#[allow(clippy::disallowed_methods)]
const fn rgb_color((r, g, b): (u8, u8, u8)) -> Color {
    Color::Rgb(r, g, b)
}

#[allow(clippy::disallowed_methods)]
const fn indexed_color(index: u8) -> Color {
    Color::Indexed(index)
}

fn nearest_xterm_index(target: (u8, u8, u8)) -> u8 {
    xterm_colors()
        .min_by_key(|(_, color)| color_distance_squared(target, *color))
        .map_or(0, |(index, _)| index)
}

fn color_distance_squared(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let red = i32::from(a.0) - i32::from(b.0);
    let green = i32::from(a.1) - i32::from(b.1);
    let blue = i32::from(a.2) - i32::from(b.2);
    u32::try_from((red * red) + (green * green) + (blue * blue)).unwrap_or(u32::MAX)
}

fn xterm_colors() -> impl Iterator<Item = (u8, (u8, u8, u8))> {
    (16u8..=231).map(|index| {
        let value = index - 16;
        let red = value / 36;
        let green = (value % 36) / 6;
        let blue = value % 6;
        (
            index,
            (
                xterm_channel(red),
                xterm_channel(green),
                xterm_channel(blue),
            ),
        )
    })
}

const fn xterm_channel(value: u8) -> u8 {
    if value == 0 { 0 } else { 55 + (value * 40) }
}

#[allow(clippy::too_many_arguments)]
fn push_wrapped_diff_line_inner_with_theme_and_color_level(
    line_number: usize,
    kind: DiffLineType,
    text: &str,
    width: usize,
    line_number_width: usize,
    syntax_spans: Option<&[RtSpan<'static>]>,
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
) -> Vec<RtLine<'static>> {
    let ln_str = line_number.to_string();
    let gutter_width = line_number_width.max(1);
    let prefix_cols = gutter_width + 1;

    let (sign_char, sign_style, content_style) = match kind {
        DiffLineType::Insert => (
            '+',
            style_sign_add(theme, color_level, diff_backgrounds),
            style_add(theme, color_level, diff_backgrounds),
        ),
        DiffLineType::Delete => (
            '-',
            style_sign_del(theme, color_level, diff_backgrounds),
            style_del(theme, color_level, diff_backgrounds),
        ),
        DiffLineType::Context => (' ', style_context(), style_context()),
    };

    let line_bg = style_line_bg_for(kind, diff_backgrounds);
    let gutter_style = style_gutter_for(kind, theme, color_level);

    let styled: Vec<RtSpan<'static>> = if let Some(syn_spans) = syntax_spans {
        syn_spans
            .iter()
            .map(|sp| {
                let style = if matches!(kind, DiffLineType::Delete) {
                    sp.style.add_modifier(Modifier::DIM)
                } else {
                    sp.style
                };
                RtSpan::styled(sp.content.clone().into_owned(), style)
            })
            .collect()
    } else {
        vec![RtSpan::styled(text.to_string(), content_style)]
    };

    let available_content_cols = width.saturating_sub(prefix_cols + 1).max(1);
    let wrapped_chunks = wrap_styled_spans(&styled, available_content_cols);
    diff_rows(
        wrapped_chunks,
        &DiffRowPrefix {
            gutter: format!("{ln_str:>gutter_width$} "),
            sign: format!("{sign_char}"),
            continuation_gutter: format!("{:gutter_width$}  ", ""),
            gutter_style,
            sign_style,
            line_bg,
        },
    )
}

struct DiffRowPrefix {
    gutter: String,
    sign: String,
    continuation_gutter: String,
    gutter_style: Style,
    sign_style: Style,
    line_bg: Style,
}

fn diff_rows(
    wrapped_chunks: Vec<Vec<RtSpan<'static>>>,
    prefix: &DiffRowPrefix,
) -> Vec<RtLine<'static>> {
    let mut lines: Vec<RtLine<'static>> = Vec::new();
    for (i, chunk) in wrapped_chunks.into_iter().enumerate() {
        let mut row_spans: Vec<RtSpan<'static>> = Vec::new();
        if i == 0 {
            row_spans.push(RtSpan::styled(prefix.gutter.clone(), prefix.gutter_style));
            row_spans.push(RtSpan::styled(prefix.sign.clone(), prefix.sign_style));
        } else {
            row_spans.push(RtSpan::styled(
                prefix.continuation_gutter.clone(),
                prefix.gutter_style,
            ));
        }
        row_spans.extend(chunk);
        lines.push(RtLine::from(row_spans).style(prefix.line_bg));
    }

    lines
}

pub(super) fn wrapped_lines_from_spans(
    spans: &[RtSpan<'static>],
    width: usize,
) -> Vec<RtLine<'static>> {
    wrap_styled_spans(spans, width.max(1))
        .into_iter()
        .map(RtLine::from)
        .collect()
}

fn wrap_styled_spans(spans: &[RtSpan<'static>], max_cols: usize) -> Vec<Vec<RtSpan<'static>>> {
    let mut result: Vec<Vec<RtSpan<'static>>> = Vec::new();
    let mut current_line: Vec<RtSpan<'static>> = Vec::new();
    let mut col: usize = 0;

    for span in spans {
        let style = span.style;
        let text = span.content.as_ref();
        let mut remaining = text;

        while !remaining.is_empty() {
            let mut byte_end = 0;
            let mut chars_col = 0;

            for ch in remaining.chars() {
                let w = ch.width().unwrap_or(if ch == '\t' { TAB_WIDTH } else { 0 });
                if col + chars_col + w > max_cols {
                    break;
                }
                byte_end += ch.len_utf8();
                chars_col += w;
            }

            if byte_end == 0 {
                if !current_line.is_empty() {
                    result.push(std::mem::take(&mut current_line));
                }
                let Some(ch) = remaining.chars().next() else {
                    break;
                };
                let ch_len = ch.len_utf8();
                current_line.push(RtSpan::styled(remaining[..ch_len].to_string(), style));
                col = ch.width().unwrap_or(if ch == '\t' { TAB_WIDTH } else { 1 });
                remaining = &remaining[ch_len..];
                continue;
            }

            let (chunk, rest) = remaining.split_at(byte_end);
            current_line.push(RtSpan::styled(chunk.to_string(), style));
            col += chars_col;
            remaining = rest;

            if col >= max_cols {
                result.push(std::mem::take(&mut current_line));
                col = 0;
            }
        }
    }

    if !current_line.is_empty() || result.is_empty() {
        result.push(current_line);
    }

    result
}

fn line_number_width(max_line_number: usize) -> usize {
    if max_line_number == 0 {
        1
    } else {
        max_line_number.to_string().len()
    }
}

fn style_line_bg_for(kind: DiffLineType, diff_backgrounds: ResolvedDiffBackgrounds) -> Style {
    match kind {
        DiffLineType::Insert => diff_backgrounds
            .add
            .map_or_else(Style::default, |bg| Style::default().bg(bg)),
        DiffLineType::Delete => diff_backgrounds
            .del
            .map_or_else(Style::default, |bg| Style::default().bg(bg)),
        DiffLineType::Context => Style::default(),
    }
}

fn style_context() -> Style {
    Style::default()
}

const fn add_line_bg(theme: DiffTheme, color_level: RichDiffColorLevel) -> Color {
    match (theme, color_level) {
        (DiffTheme::Dark, RichDiffColorLevel::TrueColor) => rgb_color(DARK_TC_ADD_LINE_BG_RGB),
        (DiffTheme::Dark, RichDiffColorLevel::Ansi256) => indexed_color(DARK_256_ADD_LINE_BG_IDX),
        (DiffTheme::Light, RichDiffColorLevel::TrueColor) => rgb_color(LIGHT_TC_ADD_LINE_BG_RGB),
        (DiffTheme::Light, RichDiffColorLevel::Ansi256) => indexed_color(LIGHT_256_ADD_LINE_BG_IDX),
    }
}

const fn del_line_bg(theme: DiffTheme, color_level: RichDiffColorLevel) -> Color {
    match (theme, color_level) {
        (DiffTheme::Dark, RichDiffColorLevel::TrueColor) => rgb_color(DARK_TC_DEL_LINE_BG_RGB),
        (DiffTheme::Dark, RichDiffColorLevel::Ansi256) => indexed_color(DARK_256_DEL_LINE_BG_IDX),
        (DiffTheme::Light, RichDiffColorLevel::TrueColor) => rgb_color(LIGHT_TC_DEL_LINE_BG_RGB),
        (DiffTheme::Light, RichDiffColorLevel::Ansi256) => indexed_color(LIGHT_256_DEL_LINE_BG_IDX),
    }
}

const fn light_gutter_fg(color_level: DiffColorLevel) -> Color {
    match color_level {
        DiffColorLevel::TrueColor => rgb_color(LIGHT_TC_GUTTER_FG_RGB),
        DiffColorLevel::Ansi256 => indexed_color(LIGHT_256_GUTTER_FG_IDX),
        DiffColorLevel::Ansi16 => Color::Black,
    }
}

const fn light_add_num_bg(color_level: RichDiffColorLevel) -> Color {
    match color_level {
        RichDiffColorLevel::TrueColor => rgb_color(LIGHT_TC_ADD_NUM_BG_RGB),
        RichDiffColorLevel::Ansi256 => indexed_color(LIGHT_256_ADD_NUM_BG_IDX),
    }
}

const fn light_del_num_bg(color_level: RichDiffColorLevel) -> Color {
    match color_level {
        RichDiffColorLevel::TrueColor => rgb_color(LIGHT_TC_DEL_NUM_BG_RGB),
        RichDiffColorLevel::Ansi256 => indexed_color(LIGHT_256_DEL_NUM_BG_IDX),
    }
}

fn style_gutter_for(kind: DiffLineType, theme: DiffTheme, color_level: DiffColorLevel) -> Style {
    match (
        theme,
        kind,
        RichDiffColorLevel::from_diff_color_level(color_level),
    ) {
        (DiffTheme::Light, DiffLineType::Insert | DiffLineType::Delete, None) => {
            Style::default().fg(light_gutter_fg(color_level))
        }
        (DiffTheme::Light, DiffLineType::Insert, Some(level)) => Style::default()
            .fg(light_gutter_fg(color_level))
            .bg(light_add_num_bg(level)),
        (DiffTheme::Light, DiffLineType::Delete, Some(level)) => Style::default()
            .fg(light_gutter_fg(color_level))
            .bg(light_del_num_bg(level)),
        _ => style_gutter_dim(),
    }
}

fn style_sign_add(
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
) -> Style {
    match theme {
        DiffTheme::Light => Style::default().fg(Color::Green),
        DiffTheme::Dark => style_add(theme, color_level, diff_backgrounds),
    }
}

fn style_sign_del(
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
) -> Style {
    match theme {
        DiffTheme::Light => Style::default().fg(Color::Red),
        DiffTheme::Dark => style_del(theme, color_level, diff_backgrounds),
    }
}

fn style_add(
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
) -> Style {
    match (theme, color_level, diff_backgrounds.add) {
        (DiffTheme::Light, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, Some(bg)) => {
            Style::default().bg(bg)
        }
        (DiffTheme::Dark, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, Some(bg)) => {
            Style::default().fg(Color::Green).bg(bg)
        }
        (DiffTheme::Light, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, None) => {
            Style::default()
        }
        (_, DiffColorLevel::Ansi16, _)
        | (DiffTheme::Dark, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, None) => {
            Style::default().fg(Color::Green)
        }
    }
}

fn style_del(
    theme: DiffTheme,
    color_level: DiffColorLevel,
    diff_backgrounds: ResolvedDiffBackgrounds,
) -> Style {
    match (theme, color_level, diff_backgrounds.del) {
        (DiffTheme::Light, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, Some(bg)) => {
            Style::default().bg(bg)
        }
        (DiffTheme::Dark, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, Some(bg)) => {
            Style::default().fg(Color::Red).bg(bg)
        }
        (DiffTheme::Light, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, None) => {
            Style::default()
        }
        (_, DiffColorLevel::Ansi16, _)
        | (DiffTheme::Dark, DiffColorLevel::TrueColor | DiffColorLevel::Ansi256, None) => {
            Style::default().fg(Color::Red)
        }
    }
}

fn style_gutter_dim() -> Style {
    Style::default().add_modifier(Modifier::DIM)
}

#[cfg(test)]
mod tests {
    use crate::diff::{Body, Hunk, ParsedLine, ParsedPatch, PatchLine, Record};

    use super::lines_for_record;

    #[test]
    fn renders_codex_style_line_numbers_for_replacement() {
        let record = Record::test(Body::UnifiedDiff(ParsedPatch {
            original: Some("a/src/main.rs".to_owned()),
            modified: Some("b/src/main.rs".to_owned()),
            hunks: vec![Hunk {
                old_range: "41,1".to_owned(),
                new_range: "41,1".to_owned(),
                old_start: 41,
                new_start: 41,
                function_context: None,
                lines: vec![
                    ParsedLine::Delete("old\n".to_owned()),
                    ParsedLine::Insert("new\n".to_owned()),
                ],
            }],
        }));

        let lines = lines_for_record(&record, 80);
        let text: Vec<String> = lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect();

        assert_eq!(text, vec!["41 -old", "41 +new"]);
    }

    #[test]
    fn syntax_highlights_history_patch_lines() {
        let record = Record::test_patch(vec![
            PatchLine::Header("*** Update File: src/main.rs".to_owned()),
            PatchLine::Hunk("@@".to_owned()),
            PatchLine::Insert("fn main() {".to_owned()),
            PatchLine::Insert("    let value = 1;".to_owned()),
            PatchLine::Insert("}".to_owned()),
        ]);

        let lines = lines_for_record(&record, 80);
        let has_syntax_color = lines.iter().flat_map(|line| &line.spans).any(|span| {
            span.content.contains("fn") && span.style.fg.is_some()
                || span.content.contains("let") && span.style.fg.is_some()
        });

        assert!(has_syntax_color);
    }
}
