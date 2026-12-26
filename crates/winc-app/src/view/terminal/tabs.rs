//! 横向终端标签栏的排版与绘制。

use super::*;
use crate::app::AuxTab;
use crate::app::terminal::strip::{TAB_SQUEEZED, fit_named_tabs, tabs_narrowed};

pub(super) fn draw_header_tabs(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    y: f32,
) -> (f32, Vec<(Rect, HeaderHit)>) {
    let (area, mut hits) = draw_search_tab(app, frame, area, y);
    let aux_shown = app.aux_tab_shown_in_group(app.terminal.group_at);
    if !aux_shown && app.terminal_tab_list().is_some() {
        return (area.x, hits);
    }
    let (x, more) = draw_horizontal(app, frame, area, y);
    hits.extend(more);
    (x, hits)
}

/// 面板里有辅助标签时，在最左边依次绘制：大纲，「搜索」标签列出查找结果，其余以放进来的
/// 条目种类为名（如「书签」）；返回终端标签可用的区域和可点的部位。
fn draw_search_tab(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    y: f32,
) -> (Rect, Vec<(Rect, HeaderHit)>) {
    // 辅助标签放在辅助标签所在面板的第一栏。
    if !app.aux_tab_group(app.terminal.group_at) {
        return (area, Vec::new());
    }
    let dock = app.terminal.group_dock(app.terminal.group_at);
    let tabs = app.aux_tabs_in(dock);
    let p = &*app.palette;
    let shown = app.shown_aux_tab_in(dock);
    // 面板里有终端标签时，辅助标签合起来最多占标签栏的四成；只有辅助标签时占满可用宽度。
    let budget = if app.terminal.dock_has_tabs(dock) {
        area.w * 0.4
    } else {
        area.w
    };
    // Fixed tool tabs show their icon and name. When the names do not fit, only the shown tool
    // keeps its name and the others show their icon; when even that does not fit, every tool tab
    // shows only its icon. The tooltip of an icon-only tab gives the name. Other tabs share what
    // is left.
    let ui = Font::ui(app.fonts.ui);
    let full = |frame: &mut Frame<'_>, tab: AuxTab| {
        let label = aux_label(app, tab);
        if App::is_fixed_aux_tab(tab) {
            fixed_tab_width(Some(frame.measure(ui, &label)))
        } else {
            tab_width(frame.measure(ui, &label), TAB_PAD_X)
        }
    };
    let wanted: Vec<f32> = tabs.iter().map(|&tab| full(frame, tab)).collect();
    let gaps = TAB_GAP * (tabs.len().saturating_sub(1)) as f32;
    let others = tabs
        .iter()
        .filter(|&&tab| !App::is_fixed_aux_tab(tab))
        .count();
    // Room that the fixed tabs take when `named` says which of them show a name.
    let fixed_room = |named: &dyn Fn(AuxTab) -> bool| -> f32 {
        (tabs.iter().zip(&wanted))
            .filter(|(tab, _)| App::is_fixed_aux_tab(**tab))
            .map(|(&tab, &w)| if named(tab) { w } else { fixed_tab_width(None) })
            .sum()
    };
    let others_room = |at_least: f32| others as f32 * at_least;
    let all_fit = wanted.iter().sum::<f32>() + gaps <= budget;
    let shown_fits =
        fixed_room(&|tab| shown == Some(tab)) + others_room(TAB_SQUEEZED) + gaps <= budget;
    let named = |tab: AuxTab| all_fit || (shown_fits && shown == Some(tab));
    let room = fixed_room(&named);
    let most = if others == 0 {
        f32::INFINITY
    } else {
        ((budget - gaps - room) / others as f32).max(TAB_SQUEEZED)
    };
    let mut hits = Vec::new();
    let mut x = area.x;
    for (tab, want) in tabs.into_iter().zip(wanted) {
        let fixed = App::is_fixed_aux_tab(tab);
        let label = aux_label(app, tab);
        let icon_only = fixed && !named(tab);
        let w = match (fixed, icon_only) {
            (true, true) => fixed_tab_width(None),
            (true, false) => want,
            (false, _) => want.min(most),
        };
        let rect = Rect::new(x, y, w, TAB_H);
        let clip = rect.intersect(area);
        let active = shown == Some(tab);
        let hovered = matches!(
            app.pointer.hover,
            Hover::TerminalHeader(HeaderHit::AuxTab(t) | HeaderHit::AuxClose(t)) if t == tab
        );
        let color = if active { p.text } else { p.text_muted };
        if fixed {
            workspace::top_bar::draw_tab_fill(frame, p, rect, active, hovered, clip);
            let center = (rect.x + TAB_PAD_X + FIXED_ICON / 2.0, rect.y + TAB_H / 2.0);
            let icon_color = if active { p.accent } else { color };
            draw_tool_icon(frame, tab, center, icon_color, clip);
            if !icon_only {
                let text_x = rect.x + TAB_PAD_X + FIXED_ICON + FIXED_ICON_GAP;
                let text = Rect::new(
                    text_x,
                    rect.y,
                    (rect.right() - TAB_PAD_X - text_x).max(0.0),
                    TAB_H,
                );
                let label = truncate_end(frame, &label, app.fonts.ui, text.w);
                ui_text(
                    frame,
                    app,
                    text.x,
                    text,
                    &label,
                    color,
                    text.intersect(clip),
                );
            }
            hits.push((clip, HeaderHit::AuxTab(tab)));
            x = rect.right() + TAB_GAP;
            continue;
        }
        draw_tab(
            app,
            frame,
            rect,
            clip,
            (&label, TAB_PAD_X),
            (active, hovered),
            color,
        );
        let close = workspace::top_bar::tab_close(rect);
        let pinned = app.is_aux_tab_pinned(tab);
        if pinned {
            let on = app.pointer.hover == Hover::TerminalHeader(HeaderHit::AuxClose(tab));
            let center = (close.x + close.w / 2.0, close.y + close.h / 2.0);
            let pin_color = if on { p.accent } else { p.text_muted };
            if on {
                frame.rect_clipped(close, 4.0, p.hover, clip);
            }
            icons::pin(frame, center, pin_color, clip);
        } else if active || hovered {
            let on = app.pointer.hover == Hover::TerminalHeader(HeaderHit::AuxClose(tab));
            workspace::top_bar::draw_tab_close(frame, p, close, on, clip);
        }
        hits.push((close.intersect(clip), HeaderHit::AuxClose(tab)));
        hits.push((clip, HeaderHit::AuxTab(tab)));
        x = rect.right() + TAB_GAP;
    }
    (
        Rect::new(x, area.y, (area.right() - x).max(0.0), area.h),
        hits,
    )
}

/// Width of the icon area of a fixed tool tab (logical pixels).
const FIXED_ICON: f32 = 14.0;
/// Gap between the icon and the name of a fixed tool tab (logical pixels).
const FIXED_ICON_GAP: f32 = 6.0;

/// Width of a fixed tool tab with a name `text` wide, or of an icon-only tab (`None`).
pub(crate) fn fixed_tab_width(text: Option<f32>) -> f32 {
    let icon = TAB_PAD_X + FIXED_ICON + TAB_PAD_X;
    text.map_or(icon, |w| icon + FIXED_ICON_GAP + w.ceil())
}

/// Whether a fixed tool tab `w` wide shows only its icon.
pub(crate) fn fixed_tab_icon_only(w: f32) -> bool {
    w < fixed_tab_width(Some(1.0))
}

/// The icon of a fixed tool tab: the same icons the status bar used for the tools.
fn draw_tool_icon(
    frame: &mut Frame<'_>,
    tab: AuxTab,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    match tab {
        AuxTab::OklchLab => icons::oklch_tool(frame, center, color, clip),
        AuxTab::Hungnotes => icons::hungnotes_tool(frame, center, color, clip),
        AuxTab::Fractalstyler => icons::fractalstyler_tool(frame, center, color, clip),
        AuxTab::Problems => icons::problems_tool(frame, center, color, clip),
        AuxTab::Roam => icons::browser_tool(frame, center, color, clip),
        AuxTab::LiveThemer => icons::livethemer_tool(frame, center, color, clip),
        AuxTab::Browser => icons::browser_tool(frame, center, color, clip),
        AuxTab::Outline | AuxTab::Result(_) => {}
    }
}

/// 辅助标签上的名字。
pub(crate) fn aux_label(app: &App, tab: AuxTab) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    match tab {
        AuxTab::Outline => Cow::Borrowed(winc_i18n::t!("workspace-outline-title")),
        AuxTab::Result(None) => Cow::Borrowed(winc_i18n::t!("workspace-search-dock-tab")),
        AuxTab::Result(Some(kind)) => Cow::Borrowed(kind.title()),
        AuxTab::OklchLab => Cow::Borrowed("OKLCH Lab"),
        AuxTab::Hungnotes => Cow::Borrowed("Hungnotes"),
        AuxTab::Fractalstyler => Cow::Borrowed("Fractalstyler"),
        AuxTab::Roam => Cow::Borrowed(winc_i18n::t!("workspace-roam-title")),
        AuxTab::LiveThemer => Cow::Borrowed(winc_i18n::t!("workspace-livethemer-title")),
        AuxTab::Browser => Cow::Borrowed(winc_i18n::t!("workspace-browser-title")),
        AuxTab::Problems => {
            let count = app.problems_total_count();
            if count > 0 {
                Cow::Owned(format!("Problems ({count})"))
            } else {
                Cow::Borrowed("Problems")
            }
        }
    }
}

fn draw_horizontal(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    y: f32,
) -> (f32, Vec<(Rect, HeaderHit)>) {
    let p = &*app.palette;
    let (left, room) = (area.x, area.w);
    // 按名字量出每个标签要的宽度，缓冲区在标签栏里复用，不逐帧分配。量字用的字体和绘制名字的
    // 相同，单位都是逻辑像素。
    app.terminal.strip.wanted.clear();
    for tab in &app.terminal.tabs {
        // 正在改名字的标签跟着输入的字变宽。
        let label = match &app.terminal.rename {
            Some((id, field)) if *id == tab.id => field.text(),
            _ => tab.label(),
        };
        let text = frame.measure(Font::ui(app.fonts.ui), label);
        app.terminal.strip.wanted.push(tab_width(text, TAB_TEXT_X));
    }
    let strip = &mut app.terminal.strip;
    fit_named_tabs(&strip.wanted, room, &mut strip.sizes);
    let widths = &app.terminal.strip.sizes;
    // 最窄时仍放不下：标签栏可以横向滚动，切换标签或增减标签时滚到正在看的标签；超出的部分裁剪，
    // 「+」始终显示。还没有标签（刚打开、shell 尚未启动）时不滚动。
    let span = |n: usize| {
        let n = n.min(widths.len());
        widths[..n].iter().sum::<f32>() + TAB_GAP * n.saturating_sub(1) as f32
    };
    let total = span(widths.len());
    let max_scroll = (total - room).max(0.0);
    let active = app.terminal.active;
    let current = app
        .terminal
        .tabs
        .get(active)
        .map(|tab| (tab.id, widths.len(), room));
    let mut scroll = app.terminal.strip.scroll;
    if app.terminal.strip.revealed != current {
        app.terminal.strip.revealed = current;
        let start = (span(active + 1) - widths.get(active).copied().unwrap_or(0.0)).max(0.0);
        scroll = scroll.min(start).max(span(active + 1) - room);
    }
    let scroll = scroll.clamp(0.0, max_scroll);
    app.terminal.strip.scroll = scroll;
    app.terminal.strip.max_scroll = max_scroll;
    app.terminal.strip.start = left - scroll;
    let dragged = app.dragged_terminal_tab();
    let mut rename = app.terminal.rename.take();
    let mut caret = None;
    let strip = &app.terminal.strip;
    let mut hits = Vec::new();
    let mut x = left - scroll;
    let mut lifted = None;
    // 每个位置先绘制在该处关闭的标签（内容淡出后宽度收起），再绘制该处的标签：新建的标签从零宽
    // 展开，内容随后淡入；拖动中的标签最后绘制，位于其他标签之上。
    for slot in 0..=widths.len() {
        for ghost in strip.closing.iter().filter(|g| g.at == slot) {
            let t = ghost.clock.progress();
            let rect = Rect::new(x, y, ghost.size, TAB_H);
            let clip = rect.intersect(area);
            frame.with_opacity(ghost.fade.fade_out(), |frame| {
                let color = if ghost.active { p.text } else { p.text_muted };
                let state = (ghost.active, false);
                draw_tab(
                    app,
                    frame,
                    rect,
                    clip,
                    (&ghost.label, TAB_TEXT_X),
                    state,
                    color,
                );
            });
            x += (ghost.size + TAB_GAP) * (1.0 - t);
        }
        let Some(&w) = widths.get(slot) else {
            break;
        };
        let tab = &app.terminal.tabs[slot];
        let grow = strip.grow(tab.id);
        match dragged {
            Some((id, at)) if id == tab.id => lifted = Some((slot, at)),
            _ => {
                let rect = Rect::new(x + strip.slide(tab.id), y, w, TAB_H);
                let clip = Rect::new(rect.x, y, w * grow, TAB_H).intersect(area);
                frame.with_opacity(reveal(grow), |frame| {
                    let field = rename.as_mut();
                    caret = caret.or(draw_terminal_tab(
                        app, frame, slot, rect, clip, &mut hits, field,
                    ));
                });
            }
        }
        x += (w + TAB_GAP) * grow;
    }
    if let Some((slot, at)) = lifted {
        let rect = Rect::new(at, y, widths[slot], TAB_H);
        let field = rename.as_mut();
        caret = caret.or(draw_terminal_tab(
            app, frame, slot, rect, area, &mut hits, field,
        ));
    }
    app.terminal.rename = rename;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    // 放不下时被裁掉的一端渐隐，强度随离两端的距离变化，与编辑区标签栏相同。
    let edge = workspace::top_bar::TAB_FADE;
    for (hidden, x, opaque_left) in [
        (scroll, area.x, true),
        (max_scroll - scroll, area.right() - edge, false),
    ] {
        if hidden > 0.0 {
            let rect = Rect::new(x, y, edge, TAB_H);
            frame.with_opacity((hidden / edge).min(1.0), |frame| {
                super::fade(app, frame, rect, p.editor_bg, opaque_left);
            });
        }
    }

    // 标签已经收窄时「+」固定在最右端：新建标签时其他标签立即收窄、新标签从零宽展开，按当前宽度
    // 计算会使「+」先左移，再随动画右移。
    let end = area.right() + TAB_GAP;
    let new_x = if tabs_narrowed(&app.terminal.strip.wanted, widths) {
        end
    } else {
        x.min(end)
    };
    (new_x, hits)
}
