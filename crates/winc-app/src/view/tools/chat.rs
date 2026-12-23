//! Native `cpui_render` view for the Agent chat panel (pi).

use cpui_render::{Color, Font, Frame, Rect};
use pi_chat_core::session::{DialogKind, NoticeKind, Status, ToolStatus};
use pi_chat_core::settings::AccessMode;

use super::{
    CodeHighlight, draw_action_button, draw_code_area, draw_input_frame, draw_panel_scrollbar,
    draw_panel_subheader, draw_row_highlight,
};
use crate::app::tools::chat::{
    ChatPlace, ChatRow, MENTION_VISIBLE, chat_place, dialog_buttons, tool_status_label,
    transcript_rows,
};
use crate::app::tools::{ToolFocus, ToolHit};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::Palette;
use crate::view::{draw_bar_field, ellipsize, ui_text, ui_text_small};

const PAD: f32 = 12.0;
const MENTION_ROW_H: f32 = 26.0;
const ACCESS_ROW_H: f32 = 44.0;
const MODEL_ROW_H: f32 = 24.0;
const MODEL_VISIBLE: usize = 10;
const FOOTER_H: f32 = 28.0;

/// One wrapped line of the transcript.
struct Line {
    text: String,
    color: Color,
    small: bool,
    /// Space above the line.
    gap: f32,
}

/// Draw the Agent chat inside `area`.
pub(super) fn draw_chat(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        app.tools.chat.mention_rect = None;
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let chat = app.tools.chat.chat.clone();
    let status = chat.as_ref().map(|c| c.read(|s| s.status().clone()));

    // Header: AGENT, the status, and New, Stop, or Restart.
    let small_font = Font::ui(app.fonts.ui_small);
    let button = match &status {
        Some(Status::Idle) => Some(("New", ToolHit::ChatNew)),
        Some(Status::Running) => Some(("Stop", ToolHit::ChatStop)),
        Some(Status::Stopped(_)) => Some(("Restart", ToolHit::ChatRestart)),
        Some(Status::Starting) | None => None,
    };
    let button_w = button.map_or(0.0, |(label, _)| {
        frame.measure(small_font, label).ceil() + 14.0
    });
    let header = draw_panel_subheader(app, frame, area, "AGENT", button_w + PAD);
    let place = chat_place(app.editor.root());
    if matches!(place, ChatPlace::Local(_)) {
        let title_w = frame.measure(small_font, "AGENT");
        let label = app.tools.chat.status_label();
        let color = match &status {
            Some(Status::Stopped(_)) => p.error,
            Some(Status::Running) => p.accent,
            _ => p.text_dim,
        };
        ui_text_small(
            frame,
            app,
            header.x + PAD + title_w + 10.0,
            header,
            label,
            color,
            header,
        );
    }
    if let Some((label, hit)) = button {
        let rect = Rect::new(
            header.right() - PAD - button_w,
            header.y + 4.0,
            button_w,
            22.0,
        );
        draw_action_button(app, frame, rect, header, label, false, hit);
    }

    let body = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );
    let message = match place {
        ChatPlace::NoFolder => Some("Open a folder to chat with the agent."),
        ChatPlace::Remote => Some("Agent chat works only with local folders."),
        ChatPlace::Local(_) => None,
    };
    if let Some(message) = message {
        app.tools.chat.mention_rect = None;
        app.tools.chat.composer_rect = Rect::default();
        draw_note(app, frame, body, message);
        return;
    }

    // Footer: the access mode picker button.
    let footer = Rect::new(body.x, body.bottom() - FOOTER_H, body.w, FOOTER_H);
    let mode = app.tools.chat.access_mode;
    let access_label = format!("{} ▾", mode.label());
    let access_w = frame.measure(small_font, &access_label).ceil() + 16.0;
    let access_rect = Rect::new(footer.x + 8.0, footer.y + 3.0, access_w, 22.0);
    let access_open = app.tools.chat.access_open;
    draw_action_button(
        app,
        frame,
        access_rect,
        footer,
        &access_label,
        access_open,
        ToolHit::ChatAccess,
    );
    let model_label = format!("{} ▾", app.tools.chat.model_label());
    let model_room = (footer.right() - access_rect.right() - PAD - 6.0).max(40.0);
    let model_shown = ellipsize(frame, &model_label, app.fonts.ui_small, model_room - 16.0);
    let model_w = (frame.measure(small_font, &model_shown).ceil() + 16.0).min(model_room);
    let model_rect = Rect::new(access_rect.right() + 6.0, footer.y + 3.0, model_w, 22.0);
    let model_open = app.tools.chat.model_open;
    draw_action_button(
        app,
        frame,
        model_rect,
        footer,
        &model_shown,
        model_open,
        ToolHit::ChatModel,
    );
    let hint = "Enter to send · Shift+Enter for a new line";
    let room = footer.right() - model_rect.right() - PAD - 8.0;
    if room > 60.0 {
        let shown = ellipsize(frame, hint, app.fonts.ui_small, room);
        let w = frame.measure(small_font, &shown);
        ui_text_small(
            frame,
            app,
            footer.right() - PAD - w,
            footer,
            &shown,
            p.text_dim,
            footer,
        );
    }

    // Composer: about five lines high.
    let font_size = (app.fonts.code - 1.0).max(11.0);
    let line_h = (font_size * 1.55).round().max(18.0);
    let composer_h = (line_h * 5.0 + 8.0).min((body.h - FOOTER_H - 40.0).max(line_h + 8.0));
    let composer = Rect::new(
        body.x + 8.0,
        footer.y - composer_h,
        (body.w - 16.0).max(20.0),
        composer_h,
    );
    app.tools.chat.composer_rect = composer;
    let focused = app.focus == Focus::Tool(ToolFocus::ChatComposer);
    draw_input_frame(frame, p, composer, body, focused, false);
    let mut field = std::mem::take(&mut app.tools.chat.composer);
    let caret = frame.within(composer.intersect(body), |frame| {
        draw_code_area(
            app,
            frame,
            composer.inset(1.0, 1.0),
            &mut field,
            "Message the agent. Type @ to mention a file.",
            focused,
            false,
            CodeHighlight::Plain,
        )
    });
    app.tools.chat.composer = field;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }

    // Bars above the composer: the stop reason or the open dialog.
    let mut bottom = composer.y - 6.0;
    if let Some(Status::Stopped(reason)) = &status {
        bottom = draw_stop_bar(app, frame, body, bottom, reason);
    } else if let Some(dialog) = chat.as_ref().and_then(|c| c.read(|s| s.dialog().cloned())) {
        bottom = draw_dialog_bar(app, frame, body, bottom, &dialog);
    }

    // Transcript.
    let transcript = Rect::new(body.x, body.y, body.w, (bottom - body.y).max(0.0));
    app.tools.chat.transcript_rect = transcript;
    draw_transcript(app, frame, transcript);
    let visible = composer.intersect(body);
    if visible.w > 0.0 && visible.h > 0.0 {
        app.hits.tools.push((visible, ToolHit::ChatComposer));
    }

    // Overlays: the mention list above the composer and the access mode picker above its button.
    // Overlay hits go first, so that they win over the transcript under them.
    app.tools.chat.mention_rect = None;
    let base = app.hits.tools.len();
    if app.tools.chat.mention.is_some() {
        draw_mentions(app, frame, body, composer);
    }
    if access_open {
        draw_access_picker(app, frame, body, access_rect);
    }
    if model_open {
        draw_model_picker(app, frame, body, model_rect);
    }
    let overlay: Vec<_> = app.hits.tools.drain(base..).collect();
    app.hits.tools.splice(0..0, overlay);
}

fn draw_note(app: &App, frame: &mut Frame<'_>, body: Rect, text: &str) {
    let p = &*app.palette;
    let lines = wrap(
        frame,
        Font::ui(app.fonts.ui_small),
        text,
        (body.w - PAD * 2.0).max(40.0),
    );
    let mut y = body.y + 16.0;
    for line in lines {
        let row = Rect::new(body.x + PAD, y, body.w - PAD * 2.0, 20.0);
        ui_text_small(frame, app, row.x, row, &line, p.text_muted, body);
        y += 20.0;
    }
}

/// Wraps `text` to `max_w`, keeping its line breaks.
fn wrap(frame: &mut Frame<'_>, font: Font, text: &str, max_w: f32) -> Vec<String> {
    let max_w = max_w.max(24.0);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split(' ') {
            let candidate = if current.is_empty() {
                word.to_owned()
            } else {
                format!("{current} {word}")
            };
            if frame.measure(font, &candidate) <= max_w {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if frame.measure(font, word) <= max_w {
                current = word.to_owned();
            } else {
                for ch in word.chars() {
                    let mut next = current.clone();
                    next.push(ch);
                    if !current.is_empty() && frame.measure(font, &next) > max_w {
                        lines.push(std::mem::take(&mut current));
                    }
                    current.push(ch);
                }
            }
        }
        lines.push(current);
    }
    lines
}

fn notice_color(p: &Palette, kind: NoticeKind) -> Color {
    match kind {
        NoticeKind::Info => p.text_muted,
        NoticeKind::Warning => p.warning,
        NoticeKind::Error => p.error,
    }
}

fn transcript_lines(app: &App, frame: &mut Frame<'_>, rows: &[ChatRow], width: f32) -> Vec<Line> {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui);
    let mut lines = Vec::new();
    let push_wrapped =
        |lines: &mut Vec<Line>, frame: &mut Frame<'_>, text: &str, color: Color, gap: f32| {
            for (ix, text) in wrap(frame, font, text, width).into_iter().enumerate() {
                lines.push(Line {
                    text,
                    color,
                    small: false,
                    gap: if ix == 0 { gap } else { 0.0 },
                });
            }
        };
    for row in rows {
        match row {
            ChatRow::User(text) => {
                push_wrapped(&mut lines, frame, "You", p.accent, 12.0);
                push_wrapped(&mut lines, frame, text, p.text, 0.0);
            }
            ChatRow::Agent => push_wrapped(&mut lines, frame, "Agent", p.text_muted, 12.0),
            ChatRow::Text(text) => push_wrapped(&mut lines, frame, text.trim_end(), p.text, 2.0),
            ChatRow::Thinking => lines.push(Line {
                text: "Thinking…".to_owned(),
                color: p.text_dim,
                small: true,
                gap: 2.0,
            }),
            ChatRow::Tool {
                name,
                summary,
                status,
            } => {
                let color = match status {
                    ToolStatus::Pending | ToolStatus::Running => p.accent,
                    ToolStatus::Done => p.text_muted,
                    ToolStatus::Failed => p.error,
                };
                let summary = summary.lines().next().unwrap_or_default();
                let text = format!("{name}  {summary}  · {}", tool_status_label(*status));
                let shown = ellipsize(frame, &text, app.fonts.ui_small, width).into_owned();
                lines.push(Line {
                    text: shown,
                    color,
                    small: true,
                    gap: 2.0,
                });
            }
            ChatRow::Error(text) => push_wrapped(&mut lines, frame, text, p.error, 2.0),
            ChatRow::Notice(kind, text) => {
                push_wrapped(&mut lines, frame, text, notice_color(p, *kind), 6.0)
            }
        }
    }
    lines
}

fn draw_transcript(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.h <= 4.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let rows = app
        .tools
        .chat
        .chat
        .as_ref()
        .map(|chat| chat.read(transcript_rows))
        .unwrap_or_default();
    if rows.is_empty() {
        app.tools.chat.set_content_height(0.0, area.h);
        draw_note(
            app,
            frame,
            area,
            "Ask the agent about this project. Type @ to mention an open file or project.",
        );
        return;
    }
    let width = (area.w - PAD * 2.0 - 6.0).max(40.0);
    let lines = transcript_lines(app, frame, &rows, width);
    let line_h = (app.fonts.ui * 1.5).round().max(18.0);
    let content_h: f32 = lines.iter().map(|l| l.gap + line_h).sum::<f32>() + 12.0;
    app.tools.chat.set_content_height(content_h, area.h);
    let scroll = app.tools.chat.scroll;
    let mut y = area.y + 4.0 - scroll;
    for line in &lines {
        y += line.gap;
        let row = Rect::new(area.x + PAD, y, width, line_h);
        y += line_h;
        if row.bottom() <= area.y || row.y >= area.bottom() {
            continue;
        }
        if line.small {
            ui_text_small(frame, app, row.x, row, &line.text, line.color, area);
        } else {
            ui_text(frame, app, row.x, row, &line.text, line.color, area);
        }
    }
    draw_panel_scrollbar(frame, p, area, scroll, content_h);
    app.hits.tools.push((area, ToolHit::ChatTranscript));
}

fn draw_stop_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    bottom: f32,
    reason: &str,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font = Font::ui(app.fonts.ui_small);
    let width = (body.w - PAD * 2.0 - 16.0).max(40.0);
    let mut lines: Vec<String> = Vec::new();
    for line in reason.lines().filter(|l| !l.trim().is_empty()).take(3) {
        lines.extend(wrap(frame, font, line, width));
    }
    lines.truncate(4);
    let line_h = 18.0;
    let h = lines.len() as f32 * line_h + 22.0 + 16.0;
    let bar = Rect::new(body.x + 8.0, bottom - h, body.w - 16.0, h);
    frame.rect_clipped(bar, 4.0, p.error.alpha(0.12), body);
    let mut y = bar.y + 6.0;
    for line in &lines {
        let row = Rect::new(bar.x + 8.0, y, width, line_h);
        ui_text_small(frame, app, row.x, row, line, p.error, bar);
        y += line_h;
    }
    let w = frame.measure(font, "Restart").ceil() + 14.0;
    let rect = Rect::new(bar.x + 8.0, y + 2.0, w, 22.0);
    draw_action_button(
        app,
        frame,
        rect,
        bar,
        "Restart",
        false,
        ToolHit::ChatRestart,
    );
    bar.y - 6.0
}

fn draw_dialog_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    bottom: f32,
    dialog: &pi_chat_core::session::UiDialog,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font = Font::ui(app.fonts.ui_small);
    let width = (body.w - PAD * 2.0 - 16.0).max(40.0);
    let mut lines: Vec<(String, Color)> = Vec::new();
    for line in wrap(frame, font, &dialog.title, width) {
        lines.push((line, p.text));
    }
    if let DialogKind::Guard { tool, detail, .. } = &dialog.kind {
        let text = format!("{tool}: {detail}");
        for line in wrap(frame, font, &text, width).into_iter().take(4) {
            lines.push((line, p.text_muted));
        }
    }
    if let Some(message) = &dialog.message {
        for line in wrap(frame, font, message, width).into_iter().take(4) {
            lines.push((line, p.text_muted));
        }
    }
    if dialog.kind == DialogKind::Text {
        lines.push(("Type the answer and press Enter.".to_owned(), p.text_dim));
    }
    let buttons = dialog_buttons(dialog);
    // Lay the buttons out in rows that fit the bar.
    let mut button_rows: Vec<Vec<(usize, String, f32)>> = Vec::new();
    let mut row_w = 0.0;
    for (ix, (label, _)) in buttons.iter().enumerate() {
        let w = frame.measure(font, label).ceil() + 16.0;
        if button_rows.is_empty() || row_w + w > width {
            button_rows.push(Vec::new());
            row_w = 0.0;
        }
        row_w += w + 6.0;
        if let Some(row) = button_rows.last_mut() {
            row.push((ix, label.clone(), w));
        }
    }
    let line_h = 18.0;
    let h = lines.len() as f32 * line_h + button_rows.len() as f32 * 28.0 + 14.0;
    let bar = Rect::new(body.x + 8.0, bottom - h, body.w - 16.0, h);
    frame.rect_clipped(bar, 4.0, p.accent.alpha(0.45), body);
    frame.surface_clipped(bar.inset(1.0, 1.0), 3.0, p.popup_bg, body);
    let mut y = bar.y + 6.0;
    for (line, color) in &lines {
        let row = Rect::new(bar.x + 8.0, y, width, line_h);
        ui_text_small(frame, app, row.x, row, line, *color, bar);
        y += line_h;
    }
    for row in button_rows {
        let mut x = bar.x + 8.0;
        for (ix, label, w) in row {
            let rect = Rect::new(x, y + 3.0, w, 22.0);
            draw_action_button(
                app,
                frame,
                rect,
                bar,
                &label,
                false,
                ToolHit::ChatDialogButton(ix),
            );
            x += w + 6.0;
        }
        y += 28.0;
    }
    bar.y - 6.0
}

fn draw_popup(frame: &mut Frame<'_>, p: &Palette, rect: Rect, clip: Rect) {
    frame.rect_clipped(rect, 6.0, p.popup_border, clip);
    frame.surface_clipped(rect.inset(1.0, 1.0), 5.0, p.popup_bg, clip);
}

fn draw_mentions(app: &mut App, frame: &mut Frame<'_>, body: Rect, composer: Rect) {
    let Some(mention) = app.tools.chat.mention.clone() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let shown = mention.matches.len().clamp(1, MENTION_VISIBLE);
    let extra = usize::from(mention.indexing && !mention.matches.is_empty());
    let h = (shown + extra) as f32 * MENTION_ROW_H + 8.0;
    let top = (composer.y - 4.0 - h).max(body.y);
    let list = Rect::new(
        body.x + 8.0,
        top,
        body.w - 16.0,
        (composer.y - 4.0 - top).max(0.0),
    );
    app.tools.chat.mention_rect = Some(list);
    draw_popup(frame, p, list, body);
    let inner = list.inset(4.0, 4.0);
    let note = if mention.indexing {
        "Indexing files…"
    } else {
        "No file or folder matches."
    };
    if mention.matches.is_empty() {
        let row = Rect::new(inner.x + 6.0, inner.y, inner.w - 12.0, MENTION_ROW_H);
        ui_text_small(frame, app, row.x, row, note, p.text_dim, inner);
        return;
    }
    if mention.indexing {
        let y = inner.y + shown as f32 * MENTION_ROW_H;
        let row = Rect::new(inner.x + 6.0, y, inner.w - 12.0, MENTION_ROW_H);
        ui_text_small(frame, app, row.x, row, note, p.text_dim, inner);
    }
    let small = Font::ui(app.fonts.ui_small);
    for (slot, index) in (mention.first..mention.matches.len())
        .take(MENTION_VISIBLE)
        .enumerate()
    {
        let Some(item) = mention.items.get(mention.matches[index]) else {
            continue;
        };
        let row = Rect::new(
            inner.x,
            inner.y + slot as f32 * MENTION_ROW_H,
            inner.w,
            MENTION_ROW_H,
        );
        let hit = ToolHit::ChatMentionRow(index);
        let hovered = app.pointer.hover == Hover::Tool(hit);
        draw_row_highlight(frame, p, row, inner, index == mention.selected, hovered);
        let kind_w = frame.measure(small, item.kind.label());
        let name_room = (row.w * 0.45).max(40.0);
        let name = ellipsize(frame, &item.name, app.fonts.ui, name_room).into_owned();
        let end = ui_text(frame, app, row.x + 8.0, row, &name, p.text, inner);
        let path_x = end + 8.0;
        let path_room = row.right() - kind_w - 16.0 - path_x;
        if path_room > 20.0 {
            let path = ellipsize(frame, &item.path, app.fonts.ui_small, path_room).into_owned();
            ui_text_small(frame, app, path_x, row, &path, p.text_dim, inner);
        }
        ui_text_small(
            frame,
            app,
            row.right() - kind_w - 8.0,
            row,
            item.kind.label(),
            p.text_muted,
            inner,
        );
        app.hits.tools.push((row.intersect(inner), hit));
    }
    let content_h = mention.matches.len() as f32 * MENTION_ROW_H;
    let scroll = mention.first as f32 * MENTION_ROW_H;
    let rows_area = Rect::new(inner.x, inner.y, inner.w, shown as f32 * MENTION_ROW_H);
    draw_panel_scrollbar(frame, p, rows_area, scroll, content_h);
}

fn draw_model_picker(app: &mut App, frame: &mut Frame<'_>, body: Rect, button: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let rows = app.tools.chat.model_rows();
    let selected = app.tools.chat.model_selected;
    // Keep the selected row in view.
    let first = selected.saturating_sub(MODEL_VISIBLE - 1);
    let shown = rows.len().clamp(1, MODEL_VISIBLE);
    let query_h = 30.0;
    let w = (body.w - 16.0).clamp(160.0, 380.0);
    let h = query_h + shown as f32 * MODEL_ROW_H + 10.0;
    let x = button.x.min(body.right() - 8.0 - w).max(body.x + 8.0);
    let rect = Rect::new(x, (button.y - 4.0 - h).max(body.y), w, h);
    draw_popup(frame, p, rect, body);
    let inner = rect.inset(4.0, 4.0);

    let frect = Rect::new(inner.x + 2.0, inner.y + 2.0, inner.w - 4.0, query_h - 6.0);
    let focused = app.focus == Focus::Tool(ToolFocus::ChatModelQuery);
    draw_input_frame(frame, p, frect, inner, focused, false);
    let mut field = std::mem::take(&mut app.tools.chat.model_query);
    let caret = frame.within(frect.intersect(inner), |frame| {
        draw_bar_field(
            app,
            frame,
            frect.inset(6.0, 2.0),
            &mut field,
            "Filter models",
            focused,
        )
    });
    app.tools.chat.model_query = field;
    if let Some(c) = caret {
        app.ime.cursor = Some(c);
    }
    app.hits.tools.push((frect, ToolHit::ChatModelQuery));

    let list = Rect::new(
        inner.x,
        inner.y + query_h,
        inner.w,
        shown as f32 * MODEL_ROW_H,
    );
    if rows.is_empty() {
        let text = if app.tools.chat.chat.is_some() {
            "No model matches."
        } else {
            "Pi does not run yet."
        };
        let row = Rect::new(list.x + 6.0, list.y, list.w - 12.0, MODEL_ROW_H);
        ui_text_small(frame, app, row.x, row, text, p.text_dim, list);
        return;
    }
    for (slot, ix) in (first..rows.len()).take(MODEL_VISIBLE).enumerate() {
        let item = &rows[ix];
        let row = Rect::new(
            list.x,
            list.y + slot as f32 * MODEL_ROW_H,
            list.w,
            MODEL_ROW_H,
        );
        let hit = ToolHit::ChatModelRow(ix);
        let hovered = app.pointer.hover == Hover::Tool(hit);
        draw_row_highlight(frame, p, row, list, ix == selected, hovered);
        let label = ellipsize(frame, &item.label, app.fonts.ui, row.w - 40.0).into_owned();
        let color = if item.favorite { p.accent } else { p.text };
        ui_text(frame, app, row.x + 8.0, row, &label, color, list);
        if item.active {
            icons::check(
                frame,
                (row.right() - 14.0, row.y + MODEL_ROW_H * 0.5),
                10.0,
                p.accent,
                list,
            );
        }
        app.hits.tools.push((row, hit));
    }
    let content_h = rows.len() as f32 * MODEL_ROW_H;
    draw_panel_scrollbar(frame, p, list, first as f32 * MODEL_ROW_H, content_h);
}

fn access_icon(
    frame: &mut Frame<'_>,
    mode: AccessMode,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    match mode {
        AccessMode::Supervised => icons::bell(frame, center, color, clip),
        AccessMode::AutoAcceptEdits => icons::done(frame, center, color, clip),
        AccessMode::FullAccess => icons::sparkle(frame, center, color, clip),
    }
}

fn draw_access_picker(app: &mut App, frame: &mut Frame<'_>, body: Rect, button: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let w = (body.w - 16.0).clamp(120.0, 340.0);
    let h = AccessMode::ALL.len() as f32 * ACCESS_ROW_H + 8.0;
    let rect = Rect::new(button.x, (button.y - 4.0 - h).max(body.y), w, h);
    draw_popup(frame, p, rect, body);
    let inner = rect.inset(4.0, 4.0);
    let active = app.tools.chat.access_mode;
    for (ix, mode) in AccessMode::ALL.into_iter().enumerate() {
        let row = Rect::new(
            inner.x,
            inner.y + ix as f32 * ACCESS_ROW_H,
            inner.w,
            ACCESS_ROW_H,
        );
        let hit = ToolHit::ChatAccessRow(ix);
        let hovered = app.pointer.hover == Hover::Tool(hit);
        draw_row_highlight(frame, p, row, inner, false, hovered);
        let ink = if mode == active {
            p.accent
        } else {
            p.text_muted
        };
        access_icon(
            frame,
            mode,
            (row.x + 16.0, row.y + ACCESS_ROW_H * 0.5),
            ink,
            inner,
        );
        let top = Rect::new(row.x + 32.0, row.y + 4.0, row.w - 60.0, 18.0);
        let bottom = Rect::new(row.x + 32.0, row.y + 22.0, row.w - 60.0, 18.0);
        ui_text(frame, app, top.x, top, mode.label(), p.text, inner);
        let description =
            ellipsize(frame, mode.description(), app.fonts.ui_small, bottom.w).into_owned();
        ui_text_small(
            frame,
            app,
            bottom.x,
            bottom,
            &description,
            p.text_dim,
            inner,
        );
        if mode == active {
            icons::check(
                frame,
                (row.right() - 16.0, row.y + ACCESS_ROW_H * 0.5),
                10.0,
                p.accent,
                inner,
            );
        }
        app.hits.tools.push((row, hit));
    }
}
