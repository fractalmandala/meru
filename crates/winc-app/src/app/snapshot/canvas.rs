//! The canvas window's commands in the code windows (sprint 005): `Canvas: Open` asks for the
//! project's canvas (B7, B12, B13), and the canvas's keys run in the code window of the same
//! project (B11). The window itself needs a display and `WebKit`: see the live check.

use super::*;
use crate::app::canvas::Route;
use crate::keymap::Action;
use crate::winc::{Request, Winc};

/// Two code windows on two projects; the second is in front.
fn two_projects(name: &str) -> (Winc, crate::winc::WindowKey, crate::winc::WindowKey) {
    let first = search_folder(&format!("{name}-first"));
    let second = search_folder(&format!("{name}-second"));
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with(&first.join("src/main.rs"), false));
    let b = winc.add_detached(app_with(&second.join("src/main.rs"), false));
    winc.set_active(b);
    winc.settle_for_test();
    (winc, a, b)
}

fn roots(winc: &mut Winc, keys: &[crate::winc::WindowKey]) -> Vec<PathBuf> {
    (keys.iter())
        .map(|&key| winc.app(key).editor.root().unwrap().to_path_buf())
        .collect()
}

#[test]
fn canvas_open_asks_for_the_canvas_of_the_window_project() {
    let (mut winc, a, b) = two_projects("canvas-open");
    let [first, second] = roots(&mut winc, &[a, b]).try_into().unwrap();
    assert_eq!(
        winc.app(a).action_available(Action::CanvasOpen),
        cfg!(target_os = "macos")
    );

    assert!(winc.app(b).run_action(Action::CanvasOpen));
    let (requests, _) = winc.settle_for_test();
    assert_eq!(requests, vec![Request::OpenCanvas(Some(second.clone()))]);
    // Another project's window asks for that project's canvas (B13).
    assert!(winc.app(a).run_action(Action::CanvasOpen));
    let (requests, _) = winc.settle_for_test();
    assert_eq!(requests, vec![Request::OpenCanvas(Some(first.clone()))]);

    // On the start page there is no project: the canvas shows the list of canvases (B15).
    let blank = winc.add_detached(blank_app(false));
    assert!(winc.app(blank).run_action(Action::CanvasOpen));
    let (requests, _) = winc.settle_for_test();
    assert_eq!(requests, vec![Request::OpenCanvas(None)]);
    for dir in [first, second] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn canvas_keys_run_in_the_code_window_of_the_same_project() {
    let (mut winc, a, b) = two_projects("canvas-keys");
    let [first, second] = roots(&mut winc, &[a, b]).try_into().unwrap();
    // The canvas shows the first project while the second project's window was used last.
    winc.set_canvas_project_for_test(Some(first.clone()));
    assert_eq!(winc.canvas_code_window(), Some(a));
    assert!(!winc.app(a).overlays.picker.open);

    // ⌘P in the canvas: Quick Open in the first project's window, which comes forward (B11).
    winc.canvas_route(Route::InCode(vec![Action::QuickOpen]));
    assert!(winc.app(a).overlays.picker.open);
    assert!(!winc.app(b).overlays.picker.open);
    let (requests, _) = winc.settle_for_test();
    assert!(requests.is_empty(), "{requests:?}");
    winc.app(a).close_picker();

    // ⇧⌘P: the Command Palette, in the same window.
    winc.canvas_route(Route::InCode(vec![Action::ShowCommands]));
    assert!(winc.app(a).overlays.picker.open && winc.app(a).picker_lists_commands());
    winc.app(a).close_picker();

    // Without a project, the code window used last.
    winc.set_active(b);
    winc.set_canvas_project_for_test(None);
    assert_eq!(winc.canvas_code_window(), Some(b));
    for dir in [first, second] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// B16: the canvas follows Meru's mode. The page gets `setMode` once it says `ready`, and again
/// only when the mode changes. With `WINC_SNAPSHOT_DIR` set, Meru's own pages of the canvas window
/// are written there as HTML in both looks, for a look in `WebKit`.
#[test]
fn canvas_follows_the_mode_and_its_pages_use_meru_colors() {
    use crate::app::canvas::{Canvas, CanvasEvent, Page, page_html};

    let dark = blank_app(true).canvas_look();
    let light = blank_app(false).canvas_look();
    assert!(dark.dark && !light.dark);
    assert_ne!(dark.bg, light.bg);

    let mut canvas = Canvas::new(None);
    canvas.set_look(dark);
    // Before the page is ready nothing is sent: `window.__meru` does not exist yet.
    assert_eq!(canvas.mode_sent_for_test(), None);
    canvas.set_server_origin_for_test("http://127.0.0.1:52011");
    let ready = || {
        CanvasEvent::Message(
            r#"{"type":"ready"}"#.to_owned(),
            crate::app::canvas::MessageFrom {
                main_frame: true,
                origin: "http://127.0.0.1:52011".to_owned(),
            },
        )
    };
    assert_eq!(canvas.event(ready()), None);
    assert_eq!(canvas.mode_sent_for_test(), Some(true));
    canvas.set_look(light);
    assert_eq!(canvas.mode_sent_for_test(), Some(false));
    canvas.set_look(dark);
    assert_eq!(canvas.mode_sent_for_test(), Some(true));

    let pages = [
        ("starting", Page::Starting),
        (
            "failed",
            Page::Failed(
                "The canvas web app is not built in /Users/me/apps/doop. Run `bun run build` in \
                 that folder, then try again."
                    .to_owned(),
                (1..=60).map(|n| format!("[doop] log line {n}")).collect(),
            ),
        ),
        (
            "stopped",
            Page::Stopped(vec![
                "doop server listening on 127.0.0.1:52011".to_owned(),
                "[meru] the canvas server exited (signal: 9 (SIGKILL))".to_owned(),
            ]),
        ),
    ];
    let dir = std::env::var_os("WINC_SNAPSHOT_DIR").map(PathBuf::from);
    for (name, page) in &pages {
        for (mode, look) in [("dark", &dark), ("light", &light)] {
            let html = page_html(page, look, "0123456789abcdef");
            assert!(html.contains(if look.dark {
                "color-scheme:dark"
            } else {
                "color-scheme:light"
            }));
            if let Some(dir) = &dir {
                let path = dir.join(format!("canvas-page-{name}-{mode}.html"));
                #[allow(clippy::disallowed_methods, reason = "a test writes its pages locally")]
                std::fs::create_dir_all(dir)
                    .and_then(|()| std::fs::write(&path, html))
                    .unwrap();
                eprintln!("{}", path.display());
            }
        }
    }
}

/// `editor.quitOnLastWindowClose` (fix round 1): closing the last code window does not quit
/// Meru while the canvas window is open; Meru quits when the last window of either kind closes.
#[test]
fn the_last_window_of_either_kind_quits() {
    let dir = search_folder("canvas-last-window");
    let file = dir.join("src/main.rs");

    // The canvas window is open: closing the code window only hides it.
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(app_with(&file, false));
    winc.app(a).config.quit_on_last_window_close = Some(true);
    winc.set_canvas_open_for_test(true);
    winc.settle_for_test();
    winc.app(a).request_close_window();
    let (_, exit) = winc.settle_for_test();
    assert!(!exit, "Meru quit with the canvas window open");
    assert!(winc.app(a).window.hidden && !winc.app(a).closing.quit_requested);
    // Then the canvas window closes too: that was the last window, Meru quits.
    winc.close_canvas_for_test();
    let (_, exit) = winc.settle_for_test();
    assert!(exit, "Meru did not quit with its last window");

    // The other way round: the canvas window closes first, the code window stays.
    let mut winc = Winc::new(None, None);
    let b = winc.add_detached(app_with(&file, false));
    winc.app(b).config.quit_on_last_window_close = Some(true);
    winc.set_canvas_open_for_test(true);
    winc.settle_for_test();
    winc.close_canvas_for_test();
    let (_, exit) = winc.settle_for_test();
    assert!(!exit && !winc.app(b).closing.quit_requested);
    // ... and then the code window is the last window: Meru quits.
    winc.app(b).request_close_window();
    let (_, exit) = winc.settle_for_test();
    assert!(exit, "the last code window did not quit Meru");

    // Without the setting, closing both quits nothing (macOS keeps Meru in the Dock).
    if cfg!(target_os = "macos") {
        let mut winc = Winc::new(None, None);
        let c = winc.add_detached(app_with(&file, false));
        winc.app(c).config.quit_on_last_window_close = Some(false);
        winc.set_canvas_open_for_test(true);
        winc.settle_for_test();
        winc.app(c).request_close_window();
        winc.close_canvas_for_test();
        let (_, exit) = winc.settle_for_test();
        assert!(!exit && !winc.app(c).closing.quit_requested);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sprint 007 (B6–B11): the native Canvas window drawn off screen at two zooms
/// in both modes. The card's blue must be present and grow with zoom; with
/// `WINC_SNAPSHOT_DIR` set the frames are written there as PNGs.
#[test]
fn native_canvas_snapshots_at_two_zooms_in_both_modes() {
    use crate::app::canvas_ui::{CanvasUi, sample_document};

    let dir = std::env::var_os("WINC_SNAPSHOT_DIR").map(PathBuf::from);
    let mut blue_by_zoom: std::collections::BTreeMap<String, usize> = Default::default();
    for (label, dark, zoom) in [
        ("dark-z05", true, 0.5),
        ("dark-z15", true, 1.5),
        ("light-z05", false, 0.5),
        ("light-z15", false, 1.5),
    ] {
        let look = blank_app(dark).canvas_look();
        assert_eq!(look.dark, dark);
        let mut ui = CanvasUi::new();
        ui.load_document(sample_document());
        ui.camera.zoom = zoom;
        ui.select(Some("card".to_owned()));
        let mut renderer =
            cpui_render::Renderer::offscreen(1000.0, 640.0, 1.0, look.bg).expect("renderer");
        renderer.draw(|frame| crate::view::canvas::draw(&mut ui, &look, frame, (1000.0, 640.0)));
        // The inspector recorded the field rects for the selected card (B9).
        assert!(
            ui.field_rects
                .iter()
                .any(|(f, _)| *f == crate::app::canvas_ui::InspectorField::W),
            "{label}: W field drawn"
        );
        let snapshot = renderer.snapshot().expect("snapshot");
        // Snapshot pixels are 0xAARRGGBB; the sample card is #3574f0.
        let blue = snapshot
            .pixels
            .iter()
            .filter(|&&px| px == 0xff35_74f0)
            .count();
        assert!(blue > 0, "{label}: the card is painted ({blue} blue px)");
        blue_by_zoom.insert(label.to_owned(), blue);
        if let Some(dir) = &dir {
            std::fs::create_dir_all(dir).unwrap();
            let path = dir.join(format!("native-canvas-{label}.png"));
            super::write_png(&path, snapshot).unwrap();
            eprintln!("{}", path.display());
        }
    }
    for mode in ["dark", "light"] {
        let small = blue_by_zoom[&format!("{mode}-z05")];
        let big = blue_by_zoom[&format!("{mode}-z15")];
        assert!(
            big > small * 2,
            "{mode}: zoom grows the card ({small} -> {big})"
        );
    }
}

/// Sprint 007 (B1–B4, B20): the native load creates and links one design per
/// project in a temp database; a second load reuses it; a bogus link errors
/// instead of silently creating a second design.
#[test]
fn native_canvas_creates_links_and_reuses_one_design_per_project() {
    use crate::app::canvas::Canvas;
    use std::collections::BTreeMap;

    let dir = tempfile::tempdir().expect("temp db");
    let project = dir.path().join("demo");
    std::fs::create_dir_all(&project).unwrap();
    let db = dir.path().join("canvas").join("canvas.db");

    let mut canvas = Canvas::new(None);
    let link =
        canvas.load_native_for_test(Some(project.clone()), Some(db.clone()), BTreeMap::new());
    let (linked_project, design_id) = link.expect("first open creates and links");
    assert_eq!(linked_project, project);
    assert!(!design_id.is_empty());
    assert_eq!(
        canvas.native_ui_for_test().design_id.as_deref(),
        Some(design_id.as_str())
    );

    // Second open with the persisted link: same design, no new link.
    let mut links = BTreeMap::new();
    links.insert(project.clone(), design_id.clone());
    let mut again = Canvas::new(None);
    assert_eq!(
        again.load_native_for_test(Some(project.clone()), Some(db.clone()), links),
        None,
        "second open reuses the linked design"
    );
    assert_eq!(
        again.native_ui_for_test().design_id.as_deref(),
        Some(design_id.as_str())
    );

    // A link to a missing design is an error state, not a new design (B20).
    let mut bogus = BTreeMap::new();
    bogus.insert(project.clone(), "design-gone".to_owned());
    let mut broken = Canvas::new(None);
    assert_eq!(
        broken.load_native_for_test(Some(project.clone()), Some(db.clone()), bogus),
        None
    );
    let ui = broken.native_ui_for_test();
    assert!(
        ui.error.is_some(),
        "missing design shows its error: {:?}",
        ui.error
    );
    assert!(ui.retry_rect.is_none() || ui.document.is_none());
}

/// Seeds the sample design nodes into `design` through the real service, the
/// way the window's first edit would (parents before children).
fn seed_sample_design(service: &meru_canvas_db::service::CanvasService, design: &str) {
    use meru_canvas_model::Node;
    use meru_canvas_model::Transaction;
    use meru_canvas_model::ops::Operation;

    let doc = crate::app::canvas_ui::sample_document();
    fn depth(doc: &meru_canvas_model::Document, node: &Node) -> usize {
        let mut d = 0;
        let mut cur = node.parent_id().map(str::to_owned);
        while let Some(id) = cur {
            d += 1;
            cur = doc
                .nodes
                .get(&id)
                .and_then(|n| n.parent_id().map(str::to_owned));
        }
        d
    }
    let mut nodes: Vec<Node> = doc.nodes.values().cloned().collect();
    nodes.sort_by_key(|n| depth(&doc, n));
    let ops = nodes
        .into_iter()
        .map(|node| Operation::NodeInsert { node })
        .collect();
    service
        .apply(design, &Transaction::new("Seed sample", ops))
        .expect("seed");
}

/// A real design for `project` in a temp database, linked the way the Canvas
/// window links it. No mocks: the real service, the real link map.
fn sample_design_for(
    dir: &std::path::Path,
    project: &Path,
) -> (PathBuf, std::collections::BTreeMap<PathBuf, String>) {
    use meru_canvas_db::service::CanvasService;

    let db = dir.join("canvas").join("canvas.db");
    let service = CanvasService::open(&db).expect("service");
    let mut links = std::collections::BTreeMap::new();
    let summary = service
        .open_or_create_for_project(project, &mut links)
        .expect("design");
    seed_sample_design(&service, &summary.id);
    (db, links)
}

/// Sprint 007 (B15, B16): the Export Svelte button is drawn and hit-tested
/// like the other inspector fields. A press on it reports the selected frame
/// (its node id and inspector name); a press elsewhere does not; without a
/// selection the button is not there at all.
#[test]
fn export_svelte_button_press_reports_the_selected_frame() {
    use crate::app::canvas_ui::{CanvasUi, sample_document};

    let look = blank_app(false).canvas_look();
    let mut ui = CanvasUi::new();
    ui.load_document(sample_document());
    ui.select(Some("card".to_owned()));
    let mut renderer =
        cpui_render::Renderer::offscreen(1000.0, 640.0, 1.0, look.bg).expect("renderer");
    renderer.draw(|frame| crate::view::canvas::draw(&mut ui, &look, frame, (1000.0, 640.0)));
    let button = ui.export_rect.expect("the button is drawn for a selection");
    let (bx, by) = (button.x + button.w / 2.0, button.y + button.h / 2.0);
    ui.press(bx, by);
    let press = ui.take_export().expect("the press waits for the window");
    assert_eq!(press.root.as_deref(), Some("card"));
    assert_eq!(press.frame_name, "Card");
    assert!(ui.take_export().is_none(), "one press is taken once");

    // A press on the canvas surface selects, it does not export.
    ui.press(60.0, 80.0);
    assert!(ui.take_export().is_none());

    // Without a selection the button is not drawn and cannot be pressed.
    ui.select(None);
    renderer.draw(|frame| crate::view::canvas::draw(&mut ui, &look, frame, (1000.0, 640.0)));
    assert!(ui.export_rect.is_none(), "no button without a selection");
    ui.press(bx, by);
    assert!(ui.take_export().is_none());
}

/// Sprint 007 (B15, B16): `canvas_export_open` writes the frame as a Svelte
/// file whose header reads "exported from Meru Canvas", and the file is then
/// the window's open tab. A project without a design is an error that says to
/// open the Canvas first, and writes nothing.
#[test]
fn canvas_export_open_writes_svelte_and_opens_it_as_a_tab() {
    let dir = tempfile::tempdir().expect("temp");
    let project = dir.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_with(&project.join("src/main.rs"), false);
    let root = app.editor.root().expect("project open").to_path_buf();
    let (db, links) = sample_design_for(dir.path(), &root);
    app.state.canvas_design_by_project = links;
    app.canvas_db_override = Some(db.clone());

    let out = root.join("src").join("Card.svelte");
    let written = app
        .canvas_export_open(Some("card".to_owned()), out.clone())
        .expect("export");
    assert_eq!(written, out);
    let source = std::fs::read_to_string(&out).expect("the file was written");
    assert!(
        source.contains("exported from Meru Canvas"),
        "the header reads exported from Meru Canvas:\n{source}"
    );
    assert!(
        app.editor
            .active()
            .is_some_and(|doc| doc.path.as_deref() == Some(out.as_path())),
        "the exported file is the open tab: {:?}",
        app.editor.active().and_then(|d| d.path.clone())
    );

    // A project without a linked design is refused, with the reason, and
    // writes nothing (B15: never create here).
    let other = dir.path().join("other");
    std::fs::create_dir_all(other.join("src")).unwrap();
    std::fs::write(other.join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut app = app_with(&other.join("src/main.rs"), false);
    let root = app.editor.root().expect("project open").to_path_buf();
    app.canvas_db_override = Some(db);
    let out = root.join("src").join("Card.svelte");
    let err = app
        .canvas_export_open(Some("card".to_owned()), out.clone())
        .expect_err("a project without a design is refused");
    assert!(err.contains("Canvas"), "the error tells the user: {err}");
    assert!(!out.exists(), "nothing was written");
}

/// Sprint 007 (B15, B16): the press travels from the Canvas window to the
/// project's code window: `<project>/src/<Frame>.svelte` is written through
/// the real service and opens as that window's tab, and its window comes to
/// the front. A frame name with spaces keeps its characters.
#[test]
fn an_export_press_runs_in_the_project_code_window() {
    let dir = tempfile::tempdir().expect("temp");
    let project = dir.path().join("app");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
    let mut winc = crate::winc::Winc::new(None, None);
    let key = winc.add_detached(app_with(&project.join("src/main.rs"), false));
    winc.settle_for_test();
    let root = winc
        .app(key)
        .editor
        .root()
        .expect("project open")
        .to_path_buf();
    let (db, links) = sample_design_for(dir.path(), &root);
    winc.app(key).state.canvas_design_by_project = links;
    winc.app(key).canvas_db_override = Some(db);
    winc.set_canvas_project_for_test(Some(root.clone()));

    winc.canvas_export_pressed_for_test(Some("card".to_owned()), "Hero Card!");
    winc.canvas_export();
    let out = root.join("src").join("HeroCard.svelte");
    let source = std::fs::read_to_string(&out).expect("the frame was exported");
    assert!(source.contains("exported from Meru Canvas"));
    assert!(
        winc.app(key)
            .editor
            .active()
            .is_some_and(|doc| doc.path.as_deref() == Some(out.as_path())),
        "the exported file is the open tab of the project's window"
    );

    // Without a selected frame the whole design exports to CanvasExport.svelte.
    winc.canvas_export_pressed_for_test(None, "");
    winc.canvas_export();
    let whole = root.join("src").join("CanvasExport.svelte");
    let source = std::fs::read_to_string(&whole).expect("the design was exported");
    assert!(source.contains("exported from Meru Canvas"));
    assert!(
        winc.app(key)
            .editor
            .active()
            .is_some_and(|doc| doc.path.as_deref() == Some(whole.as_path()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}
