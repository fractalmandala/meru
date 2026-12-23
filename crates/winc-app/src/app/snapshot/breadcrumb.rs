//! The breadcrumb bar under the tab header of the editor (sprint 003, Part D).

use std::sync::Arc;

use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::plugins::PluginCatalog;

/// A sample folder with `src/lib/Button.svelte`, `src/lib/Card.svelte`, and `src/App.svelte`.
fn svelte_folder(name: &str) -> PathBuf {
    let dir = sample_folder(name);
    std::fs::create_dir_all(dir.join("src/lib")).unwrap();
    let code = "<script>\n  let count = 0;\n</script>\n\n<button>{count}</button>\n";
    for file in [
        "src/lib/Button.svelte",
        "src/lib/Card.svelte",
        "src/App.svelte",
    ] {
        std::fs::write(dir.join(file), code).unwrap();
    }
    dir
}

/// The names of the segments in the status bar path.
fn crumb_names(app: &App) -> Vec<String> {
    app.crumbs().into_iter().map(|crumb| crumb.name).collect()
}

/// The rectangle of segment `index` in the breadcrumb bar.
fn segment(app: &App, index: usize) -> Rect {
    app.hits
        .editor_crumbs
        .iter()
        .find(|&&(_, i)| i == index)
        .unwrap_or_else(|| panic!("segment {index} is not in the breadcrumb bar"))
        .0
}

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

/// The names of the rows of the first level of the folder list, with their checked state.
fn folder_rows(app: &App) -> Vec<(String, bool)> {
    let popup = app.popup().expect("the folder list is open");
    popup.levels[0]
        .rows
        .iter()
        .filter_map(|row| match row {
            crate::app::input::context_menu::PopupRow::Entry { name, checked, .. } => {
                Some((name.clone(), *checked))
            }
            _ => None,
        })
        .collect()
}

/// B45, B47, B54, B57: the bar shows the segments of `crumbs()`, follows the active tab, and the
/// status bar path stays.
#[test]
fn breadcrumb_bar_segments() {
    let dir = svelte_folder("breadcrumb-segments");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/lib/Button.svelte"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().name.clone();

    assert!(app.shows_breadcrumbs());
    let bar = app.layout.breadcrumbs;
    assert_eq!(bar.h, BREADCRUMB_HEIGHT);
    assert_eq!(bar.bottom(), app.layout.editor.y);
    assert_eq!(app.layout.text.y, bar.bottom());
    assert_eq!(
        crumb_names(&app),
        [root.as_str(), "src", "lib", "Button.svelte"]
    );
    let indices: Vec<usize> = app.hits.editor_crumbs.iter().map(|&(_, i)| i).collect();
    assert_eq!(indices, [0, 1, 2, 3]);
    for &(rect, _) in &app.hits.editor_crumbs {
        assert!(rect.y >= bar.y && rect.bottom() <= bar.bottom());
    }
    // B57: the status bar path still has its segments.
    let status: Vec<usize> = app.hits.crumbs.iter().map(|&(_, i)| i).collect();
    assert_eq!(status, [0, 1, 2, 3]);

    // The content starts 24 pixels lower than in a tab without the bar.
    let with_bar = app.layout.text.y;
    app.new_file();
    paint(&mut app);
    assert!(!app.shows_breadcrumbs());
    assert_eq!(with_bar - app.layout.text.y, BREADCRUMB_HEIGHT);

    // B54: a change of tab changes the segments in the next frame.
    app.open_path(&dir.join("src/App.svelte"));
    paint(&mut app);
    assert_eq!(crumb_names(&app), [root.as_str(), "src", "App.svelte"]);
    assert_eq!(app.hits.editor_crumbs.len(), 3);

    // B54: a rename of the file through Meru changes the segments in the next frame.
    let ws_root = app.editor.workspace.as_ref().unwrap().root.clone();
    paint(&mut app);
    let row = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(row);
    app.focus = Focus::Tree;
    app.start_rename(&ws_root.join("src/App.svelte"));
    app.edit_field(|f| {
        f.select_all();
        f.insert("Main.svelte")
    });
    app.submit_prompt();
    assert!(ws_root.join("src/Main.svelte").is_file());
    paint(&mut app);
    assert_eq!(crumb_names(&app), [root.as_str(), "src", "Main.svelte"]);
    let bar = app.layout.breadcrumbs;
    assert_eq!(bar.h, BREADCRUMB_HEIGHT);
    assert_eq!(app.hits.editor_crumbs.len(), 3);

    app.open_path(&dir.join("src/lib/Button.svelte"));
    shoot_if_asked(&mut app, "breadcrumb-bar");
    let _ = std::fs::remove_dir_all(&dir);
}

/// B46: no bar for no tab, an untitled document, a terminal tab, and Design mode.
#[test]
fn breadcrumb_bar_hidden() {
    let dir = svelte_folder("breadcrumb-hidden");
    let hidden = |app: &mut App, case: &str| {
        paint(app);
        assert!(!app.shows_breadcrumbs(), "{case}");
        assert_eq!(app.layout.breadcrumbs.h, 0.0, "{case}");
        assert!(app.hits.editor_crumbs.is_empty(), "{case}");
    };

    // No tab: the folder is open, but no file.
    let mut app = app_with(&dir, false);
    assert!(app.editor.active().is_none());
    hidden(&mut app, "no tab");

    // An untitled document.
    app.new_file();
    hidden(&mut app, "untitled");

    // A file tab shows the bar.
    app.open_path(&dir.join("src/App.svelte"));
    paint(&mut app);
    assert!(app.shows_breadcrumbs());
    assert!(!app.hits.editor_crumbs.is_empty());

    // A terminal tab in the editor.
    app.config.terminal_enabled = Some(true);
    app.terminal.primary.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    let tab = crate::app::terminal::TermTab::new(1, app.terminal_size());
    app.terminal.tabs.push(tab);
    app.focus = Focus::Terminal;
    app.move_terminal_to_editor();
    assert!(app.editor.active().is_some_and(|doc| doc.terminal));
    hidden(&mut app, "terminal");

    // Design mode, with a file tab.
    app.open_path(&dir.join("src/App.svelte"));
    paint(&mut app);
    assert!(app.shows_breadcrumbs());
    app.set_app_mode(crate::app::design::AppMode::Design);
    hidden(&mut app, "design");
    app.set_app_mode(crate::app::design::AppMode::Code);
    paint(&mut app);
    assert!(app.shows_breadcrumbs());
    let _ = std::fs::remove_dir_all(&dir);
}

/// B48: a deep path in a narrow window folds the folders near the start into "…" and keeps the
/// file name.
#[test]
fn breadcrumb_bar_fits() {
    let dir = sample_folder("breadcrumb-fits");
    let deep = dir.join("packages/interface/components/navigation/sidebar/items");
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("NavigationSidebarItem.svelte");
    std::fs::write(&file, "<a href=\"/\">home</a>\n").unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&file);
    app.frame.renderer = Some(offscreen(&app, (560.0, 520.0), SCALE));
    paint(&mut app);

    let count = app.crumbs().len();
    assert_eq!(count, 8);
    let bar = app.layout.breadcrumbs;
    assert!(bar.h > 0.0);
    let shown: Vec<usize> = app.hits.editor_crumbs.iter().map(|&(_, i)| i).collect();
    // The file name stays, and some folders are folded.
    assert_eq!(shown.last(), Some(&(count - 1)));
    assert!(shown.len() < count, "shown: {shown:?}");
    for &(rect, _) in &app.hits.editor_crumbs {
        assert!(rect.right() <= bar.right(), "{rect:?} is outside {bar:?}");
    }
    shoot_if_asked(&mut app, "breadcrumb-bar-fits");
    let _ = std::fs::remove_dir_all(&dir);
}

/// B49 to B53: the folder list of a folder segment, the outline menu of the file segment, and
/// Command+click.
#[test]
fn breadcrumb_folder_list() {
    let dir = svelte_folder("breadcrumb-folder-list");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/lib/Button.svelte"));
    paint(&mut app);
    let carets = |app: &App| app.editor.active().unwrap().selections().0.len();
    let before = carets(&app);

    // B49: the pointer on a segment shows the button background.
    let lib = segment(&app, 2);
    app.on_mouse_move(center(lib).0, center(lib).1);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::EditorCrumb(2));

    // B50: a click on `lib` opens the in-window folder list under the bar, with the file checked.
    click(&mut app, center(lib));
    paint(&mut app);
    assert_eq!(
        app.overlays.menu_button,
        Some(MenuButton::EditorCrumb(2)),
        "the segment shows as pressed"
    );
    assert_eq!(
        folder_rows(&app),
        [
            ("Button.svelte".to_owned(), true),
            ("Card.svelte".to_owned(), false)
        ]
    );
    let bar = app.layout.breadcrumbs;
    let popup = app.popup().unwrap();
    assert_eq!(popup.text_x, Some(lib.x));
    assert_eq!(popup.line, Some((bar.y, bar.bottom())));
    let list = popup.levels[0].rect;
    assert!(list.y >= bar.bottom() - 1.0, "{list:?} is under {bar:?}");
    shoot_if_asked(&mut app, "breadcrumb-folder-list");

    // B53: Escape closes the list.
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));
    assert!(app.popup().is_none());
    assert_eq!(app.overlays.menu_button, None);

    // B50: a click on another file in the list opens it in the front pane.
    let at = center(segment(&app, 2));
    click(&mut app, at);
    paint(&mut app);
    let popup = app.popup().unwrap();
    let card = popup.levels[0]
        .rows
        .iter()
        .position(|row| {
            matches!(row, crate::app::input::context_menu::PopupRow::Entry { name, .. }
                if name == "Card.svelte")
        })
        .unwrap();
    let at = center(popup.levels[0].row_rects[card]);
    click(&mut app, at);
    paint(&mut app);
    assert!(app.popup().is_none());
    assert_eq!(app.editor.active().unwrap().name(), "Card.svelte");
    assert_eq!(
        crumb_names(&app).last().map(String::as_str),
        Some("Card.svelte")
    );

    // B53: a change of the active tab closes the list.
    let at = center(segment(&app, 1));
    click(&mut app, at);
    paint(&mut app);
    assert!(app.popup().is_some());
    app.open_path(&dir.join("src/lib/Button.svelte"));
    paint(&mut app);
    assert!(app.popup().is_none());
    assert_eq!(app.overlays.menu_button, None);

    // B52: Command+click opens the same list and adds no caret.
    app.pointer.modifiers = command_modifiers();
    let at = center(segment(&app, 0));
    click(&mut app, at);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.overlays.menu_button, Some(MenuButton::EditorCrumb(0)));
    let names: Vec<String> = folder_rows(&app).into_iter().map(|(n, _)| n).collect();
    assert!(names.contains(&"src".to_owned()), "{names:?}");
    assert_eq!(carets(&app), before);
    assert_eq!(app.editor.active().unwrap().name(), "Button.svelte");
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Escape)));

    // B51: a click on the file segment opens the outline menu.
    let at = center(segment(&app, 3));
    click(&mut app, at);
    let menu = app.overlays.context_menu.as_ref().unwrap();
    assert_eq!(menu.target, MenuTarget::FileOutline);
    assert_eq!(carets(&app), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// B55: the plugin toolbar is under the breadcrumb bar, and the find bar and Quick Open start
/// under both bars.
#[test]
fn breadcrumb_with_plugin_toolbar() {
    let dir = svelte_folder("breadcrumb-plugin-toolbar");
    let plugins = dir.join("plugins");
    let folder = plugins.join("a");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("plugin.json"),
        r#"{"id":"a.tools","name":"A","version":"1.0.0","winc":">=0.2.0",
            "contributes":{"buttons":[
                {"command":"selectAll","where":"toolbar","title":"A1","icon":"winc:run"}
            ]}}"#,
    )
    .unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/App.svelte"));
    app.config.plugins_enabled = Some(true);
    app.config.plugins_active.insert("a.tools".into(), true);
    app.state.approve_plugin("a.tools", "1.0.0", &[]);
    app.receive_plugins(Some(Arc::new(PluginCatalog::load(plugins, &[], || true))));
    paint(&mut app);

    let (bar, toolbar) = (app.layout.breadcrumbs, app.layout.plugin_toolbar);
    assert_eq!(bar.h, BREADCRUMB_HEIGHT);
    assert!(toolbar.h > 0.0);
    assert_eq!(toolbar.y, bar.bottom());
    assert_eq!(app.layout.text.y, toolbar.bottom());

    assert!(app.run_action(crate::keymap::Action::Find));
    paint(&mut app);
    assert!(app.layout.search.h > 0.0);
    assert!(app.layout.search.y >= toolbar.bottom());
    assert!(app.popup().is_none());
    app.bars.find.open = false;

    assert!(app.run_action(crate::keymap::Action::QuickOpen));
    paint(&mut app);
    assert!(app.overlays.picker.open);
    assert!(
        app.layout.picker.y >= toolbar.bottom(),
        "{:?} is under {toolbar:?}",
        app.layout.picker
    );
    shoot_if_asked(&mut app, "breadcrumb-with-plugin-toolbar");
    let _ = std::fs::remove_dir_all(&dir);
}

/// B56: after a split, only the front pane has the bar.
#[test]
fn breadcrumb_split_panes() {
    use winc_editor::panes::Axis;
    let dir = svelte_folder("breadcrumb-split");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/App.svelte"));
    app.split_editor(Axis::Row);
    paint(&mut app);
    assert_eq!(app.panes.rects.len(), 2);
    let front = app.editor.panes.focused;
    let bar = app.layout.breadcrumbs;
    assert_eq!(bar.h, BREADCRUMB_HEIGHT);
    for pane in &app.panes.rects {
        let inside = pane.whole.contains(bar.x + 1.0, bar.y + 1.0);
        assert_eq!(inside, pane.id == front, "pane {:?}", pane.id);
        if pane.id == front {
            assert_eq!(bar.y, pane.editor.y);
            assert_eq!(app.layout.text.y, bar.bottom());
        } else {
            for &(rect, _) in &app.hits.editor_crumbs {
                assert!(!pane.whole.contains(rect.x + 1.0, rect.y + 1.0));
            }
        }
    }
    shoot_if_asked(&mut app, "breadcrumb-split-panes");
    let _ = std::fs::remove_dir_all(&dir);
}
