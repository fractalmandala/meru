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
