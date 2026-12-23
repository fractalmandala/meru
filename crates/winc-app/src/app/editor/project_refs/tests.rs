//! 项目文件与组件引用导航的离屏绘制与端到端行为测试。

use std::path::Path;

use winc_lsp::{Location, Position, PositionEncoding, Range, Response};
use winit::keyboard::ModifiersState;

use super::*;
use crate::app::lsp::navigation::Goal;
use crate::app::snapshot::{app_with, click, command_modifiers, paint};
use crate::theme::TEXT_PAD;

/// 返回当前文档第 `line` 行第 `col` 个字符中点的窗口坐标。
fn editor_text_point(app: &App, line: usize, col: usize) -> (f32, f32) {
    let t = app.layout.text;
    let doc = app.editor.active().unwrap();
    let axis = app.metrics.text_x(t.x + TEXT_PAD - doc.scroll_x);
    let at = |c| axis.x(doc.col_to_x(line, c, app.editor.active_tab_width()));
    (
        (at(col) + at(col + 1)) / 2.0,
        t.y + ((line as f64 - doc.scroll_line) as f32 + 0.5) * app.fonts.line_height,
    )
}

/// 模拟按住 `⌘`（其他平台为 `Ctrl`）悬停到指定行列，返回是否触发了下划线链接。
fn cmd_hover_at(app: &mut App, line: usize, col: usize) -> (f32, f32) {
    paint(app);
    let point = editor_text_point(app, line, col);
    app.pointer.mouse = point;
    app.pointer.modifiers = command_modifiers();
    app.update_text_link();
    paint(app);
    point
}

/// 模拟按住 `⌘` 单击指定行列，然后释放修饰键并重绘。
fn cmd_click_at(app: &mut App, line: usize, col: usize) {
    let point = cmd_hover_at(app, line, col);
    app.pointer.last_click = None;
    click(app, point);
    app.pointer.modifiers = ModifiersState::empty();
    app.update_text_link();
    paint(app);
}

/// 创建文件并确保父目录存在。
fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

/// 从文档文本中找出 `needle` 第一次出现的 `(line, col)`，并在 `needle` 内偏移 `offset`。
fn find_pos(app: &App, needle: &str, offset: usize) -> (usize, usize) {
    let doc = app.editor.active().unwrap();
    let full = doc.text_range(0, usize::MAX).unwrap();
    let byte_at = full.find(needle).unwrap_or_else(|| {
        panic!("needle {needle:?} not found in:\n{full}");
    });
    let char_at = full[..byte_at].chars().count() + offset;
    doc.text().pos_to_line_col(char_at)
}

#[test]
fn cmd_click_svelte_component_tag_opens_component_file_in_new_tab() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());

    let titlebar = root.join("src/lib/components/TitlebarApp.svelte");
    let accordion_index = root.join("src/lib/components/accordion/index.ts");
    let accordion_item = root.join("src/lib/components/accordion/AccordionItem.svelte");
    let page_with_import = root.join("src/routes/+page.svelte");
    let page_without_import = root.join("src/routes/no-import/+page.svelte");
    let page_case = root.join("src/routes/case/+page.svelte");
    let page_compound = root.join("src/routes/compound/+page.svelte");

    write_file(&titlebar, "<script>export let title = 'App';</script>\n<div>{title}</div>\n");
    write_file(
        &accordion_index,
        "export { default as Item } from './AccordionItem.svelte';\n",
    );
    write_file(&accordion_item, "<div class=\"item\"><slot /></div>\n");
    write_file(
        &page_with_import,
        "<script>\n  import TitlebarApp from '$lib/components/TitlebarApp.svelte';\n</script>\n<TitlebarApp/>\n",
    );
    write_file(&page_without_import, "<main>\n  <TitlebarApp/>\n</main>\n");
    write_file(&page_case, "<main>\n  <Titlebarapp/>\n</main>\n");
    write_file(
        &page_compound,
        "<script>\n  import * as Accordion from '$lib/components/accordion';\n</script>\n<Accordion.Item />\n",
    );

    // 1. 有导入的 `<TitlebarApp/>`：悬停加下划线，单击在新标签打开 `TitlebarApp.svelte`。
    let mut app = app_with(&root, false);
    app.open_path(&page_with_import);
    paint(&mut app);
    let (line, col) = find_pos(&app, "<TitlebarApp/>", 2);
    let _pt = cmd_hover_at(&mut app, line, col);
    assert!(
        app.pointer.link.is_some(),
        "expected Cmd+Hover underline over <TitlebarApp/>"
    );
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "TitlebarApp.svelte");
    assert!(app.jumps.name_hint.is_none());

    // 2. 无导入的 `<TitlebarApp/>`：通过项目文件名回退打开 `TitlebarApp.svelte`。
    let mut app = app_with(&root, false);
    app.open_path(&page_without_import);
    paint(&mut app);
    let (line, col) = find_pos(&app, "<TitlebarApp/>", 2);
    cmd_hover_at(&mut app, line, col);
    assert!(app.pointer.link.is_some());
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "TitlebarApp.svelte");

    // 3. 大小写不敏感 `<Titlebarapp/>`：仍打开 `TitlebarApp.svelte`。
    let mut app = app_with(&root, false);
    app.open_path(&page_case);
    paint(&mut app);
    let (line, col) = find_pos(&app, "<Titlebarapp/>", 2);
    cmd_hover_at(&mut app, line, col);
    assert!(app.pointer.link.is_some());
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "TitlebarApp.svelte");

    // 4. 复合组件 `<Accordion.Item />`：跟随 barrel 1 级重导出打开 `AccordionItem.svelte`。
    let mut app = app_with(&root, false);
    app.open_path(&page_compound);
    paint(&mut app);
    let (line, col) = find_pos(&app, "<Accordion.Item", 12);
    cmd_hover_at(&mut app, line, col);
    assert!(
        app.pointer.link.is_some(),
        "expected Cmd+Hover underline over Item in <Accordion.Item>"
    );
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "AccordionItem.svelte");
}

#[test]
fn cmd_click_quoted_and_unquoted_project_file_references_across_languages() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());

    write_file(
        &root.join("tsconfig.json"),
        "{\n  // comment allowed in JSONC\n  \"compilerOptions\": {\n    \"paths\": {\n      \"$custom/*\": [\"./src/lib/*\"],\n    },\n  }\n}\n",
    );
    let button_props = root.join("src/internal/button-props.ts");
    let tokens = root.join("src/lib/styles/_tokens.sass");
    let titlebar = root.join("src/lib/components/TitlebarApp.svelte");
    let rs_main = root.join("crates/demo/src/lib.rs");
    let rs_sub = root.join("crates/demo/src/sub.rs");
    let ts_caller = root.join("src/routes/caller.ts");
    let md_doc = root.join("docs/guide.md");

    write_file(&button_props, "export const props = {};\n");
    write_file(&tokens, "$fg: #fff\n");
    write_file(
        &titlebar,
        "line 1\nline 2\n    target here\nline 4\n",
    );
    write_file(
        &ts_caller,
        "import { props } from '../internal/button-props.js';\n\
         import '$custom/styles/tokens';\n\
         // see src/lib/components/TitlebarApp.svelte:3:5\n\
         // unsafe ../../etc/passwd\n\
         const ratio = a / b;\n\
         const ok = app.loading;\n",
    );
    write_file(&rs_main, "mod sub;\n");
    write_file(&rs_sub, "pub fn answer() -> i32 { 42 }\n");
    write_file(&md_doc, "See src/lib/components/TitlebarApp.svelte:3:5\n");

    // 1. ESM `.js` -> `.ts`。
    let mut app = app_with(&root, false);
    app.open_path(&ts_caller);
    paint(&mut app);
    let (line, col) = find_pos(&app, "../internal/button-props.js", 5);
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.active().unwrap().name(), "button-props.ts");

    // 2. `tsconfig.json` `paths` + 无扩展名 + Sass partial `_tokens.sass`。
    let mut app = app_with(&root, false);
    app.open_path(&ts_caller);
    paint(&mut app);
    let (line, col) = find_pos(&app, "$custom/styles/tokens", 4);
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.active().unwrap().name(), "_tokens.sass");

    // 3. 注释中的无引号 `:line:col` 文件引用（0 起始跳转至第 2 行第 4 列）。
    let mut app = app_with(&root, false);
    app.open_path(&ts_caller);
    paint(&mut app);
    let (line, col) = find_pos(&app, "src/lib/components/TitlebarApp.svelte:3:5", 8);
    cmd_hover_at(&mut app, line, col);
    assert!(
        app.pointer.link.as_ref().is_some_and(|l| l.target.is_some()),
        "expected comment file reference link"
    );
    cmd_click_at(&mut app, line, col);
    let active = app.editor.active().unwrap();
    assert_eq!(active.name(), "TitlebarApp.svelte");
    assert_eq!(active.text().pos_to_line_col(active.selection.head), (2, 4));

    // 4. Markdown 文档中的无引号 `:line:col` 文件引用。
    let mut app = app_with(&root, false);
    app.open_path(&md_doc);
    paint(&mut app);
    let (line, col) = find_pos(&app, "src/lib/components/TitlebarApp.svelte:3:5", 6);
    cmd_click_at(&mut app, line, col);
    let active = app.editor.active().unwrap();
    assert_eq!(active.name(), "TitlebarApp.svelte");
    assert_eq!(active.text().pos_to_line_col(active.selection.head), (2, 4));

    // 5. Rust `mod sub;` -> `sub.rs`。
    let mut app = app_with(&root, false);
    app.open_path(&rs_main);
    paint(&mut app);
    let (line, col) = find_pos(&app, "mod sub;", 5);
    cmd_click_at(&mut app, line, col);
    assert_eq!(app.editor.active().unwrap().name(), "sub.rs");

    // 6. 负面安全检查：代码中的 `app.loading` 与 `a / b` 不被 `unquoted_file_at` 劫持；
    //    注释中的 `../../etc/passwd` 被工作区限制拒绝。
    let mut app = app_with(&root, false);
    app.open_path(&ts_caller);
    paint(&mut app);
    let (line, col) = find_pos(&app, "app.loading", 2);
    let pos = app.editor.active().unwrap().text().line_col_to_pos(line, col);
    assert!(app.text_link_at(pos).is_none());

    let (line, col) = find_pos(&app, "a / b", 2);
    let pos = app.editor.active().unwrap().text().line_col_to_pos(line, col);
    assert!(app.text_link_at(pos).is_none());

    let (line, col) = find_pos(&app, "../../etc/passwd", 4);
    let pos = app.editor.active().unwrap().text().line_col_to_pos(line, col);
    assert!(app.text_link_at(pos).is_none());
}

#[test]
fn cmd_click_on_import_identifier_with_self_pointing_lsp_opens_target_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());

    let target = root.join("src/TitlebarApp.svelte");
    let source = root.join("src/App.svelte");
    write_file(&target, "<h1>Titlebar</h1>\n");
    write_file(
        &source,
        "<script>\n  import TitlebarApp from './TitlebarApp.svelte';\n</script>\n<TitlebarApp/>\n",
    );

    let mut app = app_with(&root, false);
    app.open_path(&source);
    paint(&mut app);

    let (line, col) = find_pos(&app, "import TitlebarApp", 9);
    let doc = app.editor.active().unwrap();
    let pos = doc.text().line_col_to_pos(line, col);
    app.select(pos, pos);

    let uri = winc_lsp::file_uri(&source).unwrap();
    let range = Range {
        start: Position {
            line,
            character: col.saturating_sub(2),
        },
        end: Position {
            line,
            character: col + 9,
        },
    };
    let key = crate::app::lsp::ServerKey {
        root: root.clone(),
        program: "server".into(),
        args: Vec::new(),
        options: None,
        user_options: None,
        env: Vec::new(),
        overrides: Vec::new(),
        plugin_env: false,
        project: None,
    };
    app.lsp_navigation_result(
        key,
        Goal::Definition,
        "TitlebarApp".into(),
        0,
        PositionEncoding::Utf16,
        Ok(Response::Definition(vec![Location {
            uri,
            range,
            selection: range,
            origin: None,
        }])),
    );
    paint(&mut app);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "TitlebarApp.svelte");
    assert!(app.overlays.picker.places.is_none());
}

#[test]
fn local_shadowing_beats_import_and_dynamic_import_binds_only_target_ident() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());

    let item_file = root.join("src/Item.ts");
    let panel_file = root.join("src/ButtonPanel.svelte");
    let caller = root.join("src/caller.ts");

    write_file(&item_file, "export interface Item { id: string }\n");
    write_file(&panel_file, "<div>Panel</div>\n");
    write_file(
        &caller,
        "import { Item } from './Item.ts';\n\
         const lazyPanel = () => import('./ButtonPanel.svelte');\n\
         const Button = 1;\n\
         const Panel = Button;\n\
         function render(Item: string) { return Item; }\n",
    );

    // 1. Cmd+Click on shadowed `Item` inside `return Item;` jumps to local `Item: string` in same file.
    let mut app = app_with(&root, false);
    app.open_path(&caller);
    paint(&mut app);
    let (ret_line, ret_col) = find_pos(&app, "return Item;", 8);
    let (param_line, param_col) = find_pos(&app, "Item: string", 0);
    cmd_click_at(&mut app, ret_line, ret_col);
    assert_eq!(app.editor.documents.len(), 1);
    let active = app.editor.active().unwrap();
    assert_eq!(active.name(), "caller.ts");
    assert_eq!(
        active.text().pos_to_line_col(active.selection.from()),
        (param_line, param_col)
    );

    // 2. Unrelated `Button` / `Panel` does NOT hijack to `ButtonPanel.svelte`.
    let (use_line, use_col) = find_pos(&app, "Panel = Button;", 9);
    let (def_line, def_col) = find_pos(&app, "const Button = 1;", 6);
    cmd_click_at(&mut app, use_line, use_col);
    assert_eq!(app.editor.documents.len(), 1);
    let active = app.editor.active().unwrap();
    assert_eq!(active.name(), "caller.ts");
    assert_eq!(
        active.text().pos_to_line_col(active.selection.from()),
        (def_line, def_col)
    );

    // 3. `lazyPanel` opens `ButtonPanel.svelte`.
    let (lazy_line, lazy_col) = find_pos(&app, "lazyPanel", 2);
    cmd_click_at(&mut app, lazy_line, lazy_col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "ButtonPanel.svelte");

    // 4. `Item` on the `import { Item }` line opens `Item.ts`.
    let mut app = app_with(&root, false);
    app.open_path(&caller);
    paint(&mut app);
    let (imp_line, imp_col) = find_pos(&app, "import { Item }", 10);
    cmd_click_at(&mut app, imp_line, imp_col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "Item.ts");
}

#[cfg(unix)]
#[test]
fn confined_project_specifier_rejects_escaping_symlink() {
    let ws_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let root =
        winc_config::files::canonicalize(ws_dir.path()).unwrap_or_else(|_| ws_dir.path().into());
    let outside_root = winc_config::files::canonicalize(outside_dir.path())
        .unwrap_or_else(|_| outside_dir.path().into());

    let secret = outside_root.join("secret.ts");
    write_file(&secret, "export const secret = 42;\n");

    let link_in_ws = root.join("src/escape.ts");
    std::fs::create_dir_all(link_in_ws.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&secret, &link_in_ws).unwrap();

    let caller = root.join("src/caller.ts");
    write_file(&caller, "// see src/escape.ts\n");

    let mut app = app_with(&root, false);
    app.open_path(&caller);
    paint(&mut app);

    assert!(
        app.resolve_project_specifier_confined(&caller, "src/escape.ts")
            .is_none(),
        "expected confined specifier resolution to reject workspace-escaping symlink"
    );
    let (line, col) = find_pos(&app, "src/escape.ts", 4);
    let pos = app.editor.active().unwrap().text().line_col_to_pos(line, col);
    assert!(app.text_link_at(pos).is_none());
}

#[test]
fn svelte_script_generics_and_comments_do_not_trigger_markup_tag_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let root = winc_config::files::canonicalize(dir.path()).unwrap_or_else(|_| dir.path().into());

    let titlebar = root.join("src/lib/TitlebarApp.svelte");
    let page = root.join("src/routes/+page.svelte");

    write_file(&titlebar, "<div>Titlebar</div>\n");
    write_file(
        &page,
        "<script lang=\"ts\">\n  type X = Array<TitlebarApp>;\n  const ok = a < TitlebarApp;\n</script>\n<!-- <TitlebarApp/> -->\n<div><TitlebarApp/></div>\n",
    );

    let mut app = app_with(&root, false);
    app.open_path(&page);
    paint(&mut app);

    // 1. `<TitlebarApp` inside `<script lang="ts">` is NOT detected as a markup tag.
    for needle in ["Array<TitlebarApp>", "a < TitlebarApp"] {
        let offset = needle.find("TitlebarApp").unwrap() + 2;
        let (line, col) = find_pos(&app, needle, offset);
        let pos = app.editor.active().unwrap().text().line_col_to_pos(line, col);
        app.select(pos, pos);
        assert!(
            app.markup_component_at_caret().is_none(),
            "expected no markup tag inside <script> for {needle}"
        );
    }

    // 2. `<TitlebarApp/>` inside `<!-- <TitlebarApp/> -->` is NOT detected as a markup tag and does not underline.
    let (cmt_line, cmt_col) = find_pos(&app, "<!-- <TitlebarApp/> -->", 8);
    let cmt_pos = app
        .editor
        .active()
        .unwrap()
        .text()
        .line_col_to_pos(cmt_line, cmt_col);
    app.select(cmt_pos, cmt_pos);
    assert!(app.markup_component_at_caret().is_none());
    cmd_hover_at(&mut app, cmt_line, cmt_col);
    assert!(
        app.pointer.link.is_none(),
        "expected no Cmd+Hover underline inside HTML comment"
    );

    // 3. `<div><TitlebarApp/></div>` in template context underlines and Cmd+Click opens `TitlebarApp.svelte`.
    let (tag_line, tag_col) = find_pos(&app, "<div><TitlebarApp/></div>", 8);
    cmd_hover_at(&mut app, tag_line, tag_col);
    assert!(
        app.pointer.link.is_some(),
        "expected Cmd+Hover underline on <div><TitlebarApp/></div>"
    );
    cmd_click_at(&mut app, tag_line, tag_col);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.editor.active().unwrap().name(), "TitlebarApp.svelte");
}
