//! 编辑区标签栏下方的路径栏：与状态栏的路径相同的各段，点击时打开目录菜单或大纲。

use super::*;
use crate::view::status::draw_crumb_row;

/// 绘制前台窗格的路径栏，记录各段的可点击区域；不显示路径栏时清空。
pub(in crate::view) fn draw_breadcrumbs(app: &mut App, frame: &mut Frame<'_>) {
    let bar = app.layout.breadcrumbs;
    if bar.h <= 0.0 || bar.w <= 0.0 {
        app.hits.editor_crumbs.clear();
        return;
    }
    frame.rect(bar, app.palette.editor_bg);
    let crumbs = app.crumbs();
    let x = bar.x + 14.0;
    let max = (bar.right() - 14.0 - x).max(0.0);
    let clip = Rect::new(bar.x, bar.y, (bar.w - 8.0).max(0.0), bar.h);
    let (_, _, hits) = draw_crumb_row(
        app,
        frame,
        &crumbs,
        (x, bar, clip),
        max,
        Hover::EditorCrumb,
        MenuButton::EditorCrumb,
    );
    app.hits.editor_crumbs = hits;
}
