//! Live Themer 面板的绘制与交互测试：变量清单、实时改色、关闭还原、另存新主题和覆盖保存。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use winit::event::MouseButton;

use super::*;
use crate::app::editor::color_picker::hsv_to_rgb;
use crate::app::tools::{ToolHit, ToolKind};
use crate::theme::Themes;

/// 测试用的用户主题：浅色、`winc-day` 为基底、改了强调色。
const USER_THEME: &str = r##"{
    "name": "Paper Custom",
    "base": "winc-day",
    "colors": { "accent": "#3B5BDB" }
}"##;

/// 配置目录在临时目录中的测试界面：`config.json` 旁边有空的 `themes` 目录，外观固定为浅色。
fn themer_app(name: &str) -> (App, PathBuf) {
    let root = std::env::temp_dir().join(format!("winc-livethemer-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("themes")).unwrap();
    std::fs::write(root.join("config.json"), "{}").unwrap();
    let mut app = blank_app(false);
    app.set_theme_choice(winc_config::ThemeChoice::Light);
    app.store.config_path = Some(root.join("config.json"));
    (app, root)
}

/// 把 `root/themes` 里的主题读进界面，解析问题直接算失败。
fn load_user_themes(app: &mut App, root: &Path) {
    let (themes, problems) = Themes::load(Some(&root.join("themes")));
    assert!(problems.is_empty(), "{problems:#?}");
    app.reload_themes(Arc::new(themes));
}

/// 选用 `root/themes/paper-custom.json`，返回选中前的强调色。
fn select_user_theme(app: &mut App, root: &Path) -> Color {
    std::fs::write(root.join("themes/paper-custom.json"), USER_THEME).unwrap();
    load_user_themes(app, root);
    let index = app.themes.index_of(false, "paper-custom").unwrap();
    let accent = app.themes.list(false)[index].palette.accent;
    app.set_named_theme(false, index);
    accent
}

/// 打开 Live Themer 面板并画一帧：收起面板卡片的外观过渡，像素断言才不受影响。
fn open_livethemer(app: &mut App) {
    app.show_tool_tab(ToolKind::LiveThemer);
    let dock = app.aux_tab_dock(AuxTab::LiveThemer);
    app.terminal.dock_mut(dock).theme_fade = None;
    paint(app);
}

fn center_of(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// 窗口中 `(x, y)`（逻辑像素）处的像素（0xAARRGGBB）。
fn pixel_at(app: &App, x: f32, y: f32) -> u32 {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let (px, py) = ((x * SCALE) as usize, (y * SCALE) as usize);
    image.pixels[py * image.width as usize + px]
}

/// 不透明颜色在画面中的像素值。
fn rgb888(color: Color) -> u32 {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    0xff00_0000 | (byte(color.r) << 16) | (byte(color.g) << 8) | byte(color.b)
}

/// `rows` 中某个键的行号。
fn row_of_key(app: &App, key: &str) -> usize {
    app.tools
        .livethemer
        .rows
        .iter()
        .position(|row| row.key == key)
        .expect("行都在清单里")
}

/// 面板里 `hit` 的矩形。
fn hit_rect(app: &App, hit: ToolHit) -> Rect {
    app.hits
        .tools
        .iter()
        .find(|(_, found)| *found == hit)
        .map(|(rect, _)| *rect)
        .unwrap_or_else(|| panic!("{hit:?} 先绘制一帧"))
}

/// 在取色器的色域里从 `from` 拖到 `to`，返回取色器当前的 HSVA。
fn drag_sv(app: &mut App, from: (f32, f32), to: (f32, f32)) -> (f32, f32, f32, f32) {
    app.on_mouse_move(from.0, from.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to.0, to.1);
    app.on_mouse_up(MouseButton::Left);
    let picker = app.overlays.color_picker.as_ref().unwrap();
    (picker.h, picker.s, picker.v, picker.alpha)
}

/// 取色器色域中比例位置 `(s, 1 - v)` 的窗口坐标。
fn sv_point(app: &App, s: f32, v: f32) -> (f32, f32) {
    let picker = app.overlays.color_picker.as_ref().unwrap();
    let parts = picker.parts(app.layout.window.w, app.layout.window.h);
    (
        parts.sv_box.x + s * parts.sv_box.w,
        parts.sv_box.y + (1.0 - v) * parts.sv_box.h,
    )
}

/// 面板列出活动主题（用户主题）的全部 JSON 颜色变量，色块画的是该主题的颜色。
#[test]
fn panel_lists_the_active_themes_token_variables() {
    let (mut app, root) = themer_app("list");
    let accent = select_user_theme(&mut app, &root);
    open_livethemer(&mut app);

    // 56 个变量：11 基本色 + 2 行号 + 5 Git + 3 差异 + 19 语法 + 16 ANSI。
    let state = &app.tools.livethemer;
    assert_eq!(state.rows.len(), 56);
    assert!(!state.live);
    assert!(state.working.is_none());
    for key in [
        "frame",
        "accent",
        "warning",
        "normal",
        "untracked",
        "deleted",
        "keyword",
        "brightWhite",
    ] {
        assert!(state.rows.iter().any(|row| row.key == key), "{key}");
    }
    // 推算出的配色字段不在清单里。
    assert!(!state.rows.iter().any(|row| row.key == "hover" || row.key == "border"));

    // 活动主题是用户主题，强调色一行画出了文件里的颜色。
    assert_eq!(app.themes.list(false)[app.theme_slot(false)].id, "paper-custom");
    let index = row_of_key(&app, "accent");
    let swatch = state.swatch_rects[index];
    assert!(swatch.w > 0.0, "强调色一行在首屏内");
    assert_eq!(accent, Color::hex(0x3B5BDB));
    assert_eq!(pixel_at(&app, swatch.x + swatch.w / 2.0, swatch.y + swatch.h / 2.0), rgb888(accent));

    shoot_if_asked(&mut app, "livethemer-list");
    // 实时未开：色块不可点，保存也不可用。
    assert!(!app
        .hits
        .tools
        .iter()
        .any(|(_, hit)| matches!(hit, ToolHit::LiveThemerVar(_))));
    assert!(!app
        .hits
        .tools
        .iter()
        .any(|(_, hit)| *hit == ToolHit::LiveThemerSave));
    std::fs::remove_dir_all(&root).unwrap();
}

/// 开实时、在取色器里拖动：整套界面配色即时变化，色块画出新颜色，多次拖动累积。
#[test]
fn live_drag_rebuilds_the_palette_and_the_drawn_swatch() {
    let (mut app, root) = themer_app("drag");
    let original = select_user_theme(&mut app, &root);
    open_livethemer(&mut app);

    // 打开实时：拿到活动主题的基本颜色，配色尚未变化。
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerToggle));
    click(&mut app, at);
    assert!(app.tools.livethemer.live);
    let working = app.tools.livethemer.working;
    assert_eq!(working, Some(app.themes.list(false)[app.theme_slot(false)].tokens()));
    assert_eq!(app.palette.accent, original);
    paint(&mut app);

    // 点强调色一行，弹出的就是编辑区色块用的那个取色器。
    let accent = row_of_key(&app, "accent");
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerVar(accent)));
    click(&mut app, at);
    let picker = app.overlays.color_picker.clone().unwrap();
    assert_eq!(
        picker.target,
        crate::app::editor::color_picker::PickerTarget::ThemeVar(
            app.tools.livethemer.rows[accent].id
        )
    );

    // 在色域里拖到确定的饱和度、明度：`app.palette.accent` 即时变成拖出的颜色。
    let from = sv_point(&app, 0.15, 0.8);
    let to = sv_point(&app, 0.9, 0.45);
    let (h, s, v, _) = drag_sv(&mut app, from, to);
    let [r, g, b] = hsv_to_rgb(h, s, v);
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    let dragged = Color::hex((byte(r) << 16) | (byte(g) << 8) | byte(b));
    assert_eq!(app.palette.accent, dragged);
    let tokens = app.tools.livethemer.working.unwrap();
    let accent_var = app.tools.livethemer.rows[accent].id;
    assert_eq!(accent_var.get(&tokens), dragged, "拖动写进工作副本");

    shoot_if_asked(&mut app, "livethemer-picker-drag");
    // The picker covers the color grid. Close it, then change another variable.
    app.close_color_picker(false);
    paint(&mut app);
    let error = row_of_key(&app, "error");
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerVar(error)));
    click(&mut app, at);
    let from = sv_point(&app, 0.1, 0.9);
    let to = sv_point(&app, 0.5, 0.7);
    let (h, s, v, _) = drag_sv(&mut app, from, to);
    let [r, g, b] = hsv_to_rgb(h, s, v);
    let error_color = Color::hex((byte(r) << 16) | (byte(g) << 8) | byte(b));
    assert_eq!(app.palette.error, error_color);
    assert_eq!(app.palette.accent, dragged, "强调色的改动仍在");
    app.close_color_picker(false);

    // 色块画出新颜色。
    let dock = app.aux_tab_dock(AuxTab::LiveThemer);
    app.terminal.dock_mut(dock).theme_fade = None;
    paint(&mut app);
    let swatch = app.tools.livethemer.swatch_rects[accent];
    assert!(swatch.w > 0.0);
    assert_eq!(pixel_at(&app, swatch.x + swatch.w / 2.0, swatch.y + swatch.h / 2.0), rgb888(dragged));
    shoot_if_asked(&mut app, "livethemer-recolored");
    std::fs::remove_dir_all(&root).unwrap();
}

/// 关掉实时：一切改动作废，配色精确回到主题原本的颜色。
#[test]
fn toggling_live_off_restores_the_original_palette() {
    let (mut app, root) = themer_app("revert");
    let original = select_user_theme(&mut app, &root);
    let entry_palette = Arc::clone(&app.themes.list(false)[app.theme_slot(false)].palette);
    open_livethemer(&mut app);

    let at = center_of(hit_rect(&app, ToolHit::LiveThemerToggle));
    click(&mut app, at);
    let accent = row_of_key(&app, "accent");
    paint(&mut app);
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerVar(accent)));
    click(&mut app, at);
    let from = sv_point(&app, 0.2, 0.8);
    let to = sv_point(&app, 0.95, 0.4);
    let (h, s, v, _) = drag_sv(&mut app, from, to);
    let [r, g, b] = hsv_to_rgb(h, s, v);
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    assert_eq!(
        app.palette.accent,
        Color::hex((byte(r) << 16) | (byte(g) << 8) | byte(b))
    );
    assert_ne!(app.palette.accent, original);

    // 打开取色器的情况下关掉实时：取色器收起，改动全部退回。
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerToggle));
    click(&mut app, at);
    assert!(!app.tools.livethemer.live);
    assert!(app.tools.livethemer.working.is_none());
    assert!(app.overlays.color_picker.is_none());
    assert_eq!(*app.palette, *entry_palette, "整套配色逐字段还原");
    assert_eq!(app.palette.accent, original);

    // 色块回到不可点。
    paint(&mut app);
    assert!(!app
        .hits
        .tools
        .iter()
        .any(|(_, hit)| matches!(hit, ToolHit::LiveThemerVar(_))));
    shoot_if_asked(&mut app, "livethemer-reverted");
    std::fs::remove_dir_all(&root).unwrap();
}

/// 另存新主题：写出一个可解析的主题文件，当前外观改用它，实时继续、以它为新起点。
#[test]
fn save_as_new_writes_a_theme_file_and_switches_to_it() {
    let (mut app, root) = themer_app("save-new");
    select_user_theme(&mut app, &root);
    open_livethemer(&mut app);

    let at = center_of(hit_rect(&app, ToolHit::LiveThemerToggle));
    click(&mut app, at);
    let accent = row_of_key(&app, "accent");
    paint(&mut app);
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerVar(accent)));
    click(&mut app, at);
    let from = sv_point(&app, 0.15, 0.8);
    let to = sv_point(&app, 0.7, 0.55);
    let (h, s, v, _) = drag_sv(&mut app, from, to);
    let [r, g, b] = hsv_to_rgb(h, s, v);
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    let edited = Color::hex((byte(r) << 16) | (byte(g) << 8) | byte(b));
    assert_eq!(app.palette.accent, edited);
    app.close_color_picker(false);

    // 名字加按钮：按用户点的方式保存。
    app.tools.livethemer.name_field.set_text("Live Paper");
    paint(&mut app);
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerNewSave));
    click(&mut app, at);

    // 文件写出且可解析，就是改过的强调色。
    let file = root.join("themes/live-paper.json");
    assert!(file.is_file());
    let (themes, problems) = Themes::load(Some(&root.join("themes")));
    assert!(problems.is_empty(), "{problems:#?}");
    let entry = themes.list(false).iter().find(|t| t.id == "live-paper").unwrap();
    assert_eq!(entry.name(), "Live Paper");
    assert_eq!(entry.palette.accent, edited);

    // 当前外观改用新主题，实时还开着，以保存值为新起点。
    assert_eq!(app.config.light_theme.as_deref(), Some("live-paper"));
    assert_eq!(app.palette.accent, edited);
    assert!(app.tools.livethemer.live);
    assert_eq!(app.tools.livethemer.base_id, "live-paper");
    assert_eq!(
        app.tools.livethemer.working,
        Some(app.themes.list(false)[app.theme_slot(false)].tokens())
    );

    // 空名字存不成。
    app.tools.livethemer.name_field.set_text("");
    paint(&mut app);
    assert!(!app
        .hits
        .tools
        .iter()
        .any(|(_, hit)| *hit == ToolHit::LiveThemerNewSave));
    std::fs::remove_dir_all(&root).unwrap();
}

/// 覆盖保存：用户主题的文件就地更新；内置主题没有文件，按钮不出现、直接按也不写。
#[test]
fn save_existing_updates_user_files_and_refuses_built_in_themes() {
    let (mut app, root) = themer_app("save-existing");
    select_user_theme(&mut app, &root);
    open_livethemer(&mut app);

    let at = center_of(hit_rect(&app, ToolHit::LiveThemerToggle));
    click(&mut app, at);
    let accent = row_of_key(&app, "accent");
    paint(&mut app);
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerVar(accent)));
    click(&mut app, at);
    let from = sv_point(&app, 0.15, 0.8);
    let to = sv_point(&app, 0.6, 0.5);
    let (h, s, v, _) = drag_sv(&mut app, from, to);
    let [r, g, b] = hsv_to_rgb(h, s, v);
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    let edited = Color::hex((byte(r) << 16) | (byte(g) << 8) | byte(b));
    app.close_color_picker(false);

    // 用户主题：文件被覆盖为改过的颜色，重新加载后即所选。
    let at = center_of(hit_rect(&app, ToolHit::LiveThemerSave));
    click(&mut app, at);
    let (themes, problems) = Themes::load(Some(&root.join("themes")));
    assert!(problems.is_empty(), "{problems:#?}");
    let entry = themes.list(false).iter().find(|t| t.id == "paper-custom").unwrap();
    assert_eq!(entry.palette.accent, edited, "主题文件已更新");
    assert_eq!(app.palette.accent, edited);
    assert!(app.tools.livethemer.live, "保存后实时仍开着");
    assert_eq!(
        app.tools.livethemer.working,
        Some(app.themes.list(false)[app.theme_slot(false)].tokens()),
        "以保存值为新起点"
    );

    // 内置主题：按钮不出现，直接调用也不写文件。
    let (mut builtin, root2) = themer_app("save-builtin");
    open_livethemer(&mut builtin);
    let at = center_of(hit_rect(&builtin, ToolHit::LiveThemerToggle));
    click(&mut builtin, at);
    paint(&mut builtin);
    assert_eq!(builtin.themes.list(false)[builtin.theme_slot(false)].id, "winc-day");
    assert!(!builtin
        .hits
        .tools
        .iter()
        .any(|(_, hit)| *hit == ToolHit::LiveThemerSave));
    builtin.press_tool_hit(ToolHit::LiveThemerSave, 0.0, 0.0, 1);
    assert!(root2.join("themes").read_dir().unwrap().next().is_none());

    std::fs::remove_dir_all(&root).unwrap();
    std::fs::remove_dir_all(&root2).unwrap();
}
