//! Native `cpui_render` view for the dockable Problems panel.

use cpui_render::{Font, Frame, Rect};
use winc_lsp::Severity;

use super::{
    draw_chip_button, draw_divider, draw_panel_scrollbar, draw_row_highlight,
};
use crate::app::tools::problems::{PROBLEMS_ROW_H, ProblemRow, ProblemScope, normalize_message};
use crate::app::tools::{ToolHit};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::{ellipsize, ui_text_small};

const HEADER_H: f32 = 28.0;
const PAD: f32 = 10.0;

/// Draw the Problems panel inside `area`.
pub(super) fn draw_problems(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if area.w <= 20.0 || area.h <= 20.0 {
        app.tools.problems.list_rect = Rect::default();
        return;
    }
    app.refresh_problems();

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    let (scope_errors, scope_warnings, scope_info, total_unfiltered) = {
        let snap = app.tools.problems.snapshot();
        (
            snap.scope_errors,
            snap.scope_warnings,
            snap.scope_info,
            snap.total_errors + snap.total_warnings + snap.total_info,
        )
    };
    let scope = app.tools.problems.scope;
    let show_errors = app.tools.problems.show_errors;
    let show_warnings = app.tools.problems.show_warnings;
    let show_info = app.tools.problems.show_info;

    // 1. Header bar (~28px): scope chips + severity toggle chips.
    let header = Rect::new(area.x, area.y, area.w, HEADER_H);
    let small_font = Font::ui(app.fonts.ui_small);
    let chip_h = 20.0;
    let chip_y = header.y + (header.h - chip_h) * 0.5;
    let chip_gap = 5.0;
    let mut x = header.x + PAD;

    let scope_chips = [
        ("All", scope == ProblemScope::All, ToolHit::ProblemsScopeAll),
        (
            "Current File",
            scope == ProblemScope::CurrentFile,
            ToolHit::ProblemsScopeCurrent,
        ),
    ];
    for (label, active, hit) in scope_chips {
        let w = frame.measure(small_font, label).ceil() + 12.0;
        let rect = Rect::new(x, chip_y, w, chip_h);
        draw_chip_button(app, frame, rect, header, label, active, hit);
        x = rect.right() + chip_gap;
    }

    // Divider between scope chips and severity toggles.
    let div_x = x + 1.0;
    if div_x < header.right() - PAD {
        frame.rect_clipped(
            Rect::new(div_x, header.y + 6.0, 1.0, header.h - 12.0),
            0.0,
            p.border,
            header,
        );
    }
    x = div_x + 7.0;

    let sev_chips = [
        (
            format!("Errors ({scope_errors})"),
            show_errors,
            ToolHit::ProblemsFilterErrors,
        ),
        (
            format!("Warnings ({scope_warnings})"),
            show_warnings,
            ToolHit::ProblemsFilterWarnings,
        ),
        (
            format!("Info ({scope_info})"),
            show_info,
            ToolHit::ProblemsFilterInfo,
        ),
    ];
    for (label, active, hit) in sev_chips {
        let w = frame.measure(small_font, &label).ceil() + 12.0;
        let rect = Rect::new(x, chip_y, w, chip_h);
        draw_chip_button(app, frame, rect, header, &label, active, hit);
        x = rect.right() + chip_gap;
    }

    draw_divider(frame, p, area, header.bottom() - 1.0, area);

    // 2. Virtualized scrollable list.
    let list_rect = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );
    app.tools.problems.list_rect = list_rect;

    if list_rect.h <= 0.0 {
        return;
    }

    let total_rows = app.tools.problems.row_count();
    let content_h = total_rows as f32 * PROBLEMS_ROW_H;
    let max_scroll = (content_h - list_rect.h).max(0.0);
    app.tools.problems.max_scroll = max_scroll;
    app.tools.problems.scroll = app.tools.problems.scroll.clamp(0.0, max_scroll);
    let scroll = app.tools.problems.scroll;
    let selected = app.tools.problems.selected;

    if total_rows == 0 {
        let msg = if total_unfiltered == 0 {
            "No problems have been detected in the workspace."
        } else {
            "No problems match the active filters."
        };
        let shown = ellipsize(
            frame,
            msg,
            app.fonts.ui_small,
            (list_rect.w - PAD * 2.0).max(40.0),
        );
        let tw = frame.measure(small_font, &shown);
        let tx = list_rect.x + ((list_rect.w - tw) * 0.5).max(PAD);
        let row = Rect::new(
            list_rect.x,
            list_rect.y + ((list_rect.h - PROBLEMS_ROW_H) * 0.5).max(8.0),
            list_rect.w,
            PROBLEMS_ROW_H,
        );
        ui_text_small(frame, app, tx, row, &shown, p.text_muted, list_rect);
        return;
    }

    let first = (scroll / PROBLEMS_ROW_H).floor().max(0.0) as usize;
    let last = (((scroll + list_rect.h) / PROBLEMS_ROW_H).ceil().max(0.0) as usize).min(total_rows);

    let snap = app.tools.problems.snapshot();
    for idx in first..last {
        let Some(entry) = snap.rows.get(idx) else {
            break;
        };
        let y = list_rect.y + idx as f32 * PROBLEMS_ROW_H - scroll;
        let row_rect = Rect::new(
            list_rect.x + 6.0,
            y + 1.0,
            (list_rect.w - 14.0).max(0.0),
            PROBLEMS_ROW_H - 2.0,
        );
        let active = selected == Some(idx);
        let hovered = app.pointer.hover == Hover::Tool(ToolHit::ProblemsRow(idx));
        draw_row_highlight(frame, p, row_rect, list_rect, active, hovered);
        let cy = row_rect.y + row_rect.h * 0.5;

        match entry {
            ProblemRow::FileHeader {
                display,
                count,
                severity,
                collapsed,
                ..
            } => {
                let dir = if *collapsed {
                    Direction::Right
                } else {
                    Direction::Down
                };
                icons::chevron(frame, (row_rect.x + 10.0, cy), 6.5, dir, p.text_muted, list_rect);

                let badge = format!("{count}");
                let badge_text_w = frame.measure(small_font, &badge);
                let badge_w = (badge_text_w + 10.0).max(18.0);
                let badge_rect = Rect::new(
                    row_rect.right() - 6.0 - badge_w,
                    row_rect.y + (row_rect.h - 16.0) * 0.5,
                    badge_w,
                    16.0,
                );
                let badge_ink = match severity {
                    Some(Severity::Error) => p.error,
                    Some(Severity::Warning) => p.warning,
                    Some(Severity::Information | Severity::Hint) | None => p.text_muted,
                };
                frame.rect_clipped(badge_rect, 8.0, p.group_bg, list_rect);
                let bx = badge_rect.x + (badge_rect.w - badge_text_w) * 0.5;
                ui_text_small(frame, app, bx, badge_rect, &badge, badge_ink, list_rect);

                let path_x = row_rect.x + 21.0;
                let max_w = (badge_rect.x - 8.0 - path_x).max(24.0);
                let shown = ellipsize(frame, display, app.fonts.ui_small, max_w);
                ui_text_small(frame, app, path_x, row_rect, &shown, p.text, list_rect);
            }
            ProblemRow::Item(problem) => {
                let icon_cx = row_rect.x + 24.0;
                match problem.severity {
                    None | Some(Severity::Error) => {
                        icons::error(frame, (icon_cx, cy), p.error, list_rect);
                    }
                    Some(Severity::Warning) => {
                        icons::warning(frame, (icon_cx, cy), p.warning, list_rect);
                    }
                    Some(Severity::Information | Severity::Hint) => {
                        icons::info(frame, (icon_cx, cy), p.accent, list_rect);
                    }
                }

                let loc = format!(
                    "Ln {}:{}",
                    problem.position.line + 1,
                    problem.position.character + 1
                );
                let loc_w = frame.measure(small_font, &loc);
                let loc_x = (row_rect.right() - 8.0 - loc_w).max(icon_cx + 24.0);
                ui_text_small(frame, app, loc_x, row_rect, &loc, p.text_dim, list_rect);

                let msg_x = icon_cx + 12.0;
                let max_w = (loc_x - 10.0 - msg_x).max(20.0);
                let single = normalize_message(&problem.message);
                let shown = ellipsize(frame, &single, app.fonts.ui_small, max_w);
                ui_text_small(frame, app, msg_x, row_rect, &shown, p.text, list_rect);
            }
        }
    }
    drop(snap);

    draw_panel_scrollbar(frame, p, list_rect, scroll, content_h);
}
