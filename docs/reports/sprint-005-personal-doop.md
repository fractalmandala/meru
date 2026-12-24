---
title: Meru Canvas, implementation report (Meru side)
type: report
sprint: "005"
backlog: X-01
status: in-progress
created: 2026-12-24
updated: 2026-12-24
---

# Meru Canvas, implementation report (Meru side)

This report covers Parts A to E (B1 to B19) in Meru. Part F (B20 to B30) is in the personal Doop repository (`apps/doop`, 10 commits up to `9b6e018`).

## What changed

- New crate `crates/meru-canvas`: finds the Doop folder and a Node of 26.15.1 or newer, starts `node server/index.ts` in its own process group on a free port of `127.0.0.1` with a new secret, waits for `GET /api/locale-config`, keeps the last 200 log lines, reports an exit that Meru did not ask for, and stops the process group on drop. `DoopClient` makes and finds canvases (`/meru/canvases`) and builds the sign-in address. `examples/serve.rs` starts the server with the same code, for headless checks.
- `winc-config`: the setting `canvas.doopPath`, and in `state.json` the fields `canvasWindow`, `canvasOpen`, and `canvasByProject`.
- `winc-app`:
  - `src/app/canvas.rs`: the canvas window (a `winit` window with one `WKWebView` that fills it, handler `meruCanvas`), Meru's own pages (starting, failed with Try Again, stopped with Restart), the page messages, the key routes, the theme, and the window frame.
  - `src/winc/canvas.rs`: the canvas in the application layer: open, events, menu commands and keys in the code window of the same project, the state file, restore at start, and stop with Meru.
  - `src/macos/webview.rs`: the web view host takes the handler name as a parameter (`with_handler`), and has `fill`, `load_html`, `focus`, and `style_canvas_window`.
  - `src/macos/command_menus.rs`: the Edit keys in the canvas window go to the web view; `perform_menu_key` and `send_standard_action` for keys and Edit menu items from the canvas.
  - The action `CanvasOpen` (⇧⌘D in the VS Code preset, View menu, Command Palette), in English, Simplified Chinese, and Traditional Chinese.

## Behaviors

| Behavior | Where | Check |
| --- | --- | --- |
| B1, B2 | `app/canvas.rs` `open` and `start_server`: the server starts on the first open only | live check |
| B3 | `meru-canvas/src/lib.rs` `free_port`, Doop binds `127.0.0.1` | `starts_answers_on_loopback_only_and_keeps_project_canvases` |
| B4 | `DoopServer::stop` and `Drop`; `winc/canvas.rs` `sync_canvas` and `record_canvas_exit`; `MERU_PARENT_PID` | `drop_stops_the_whole_process_group`, `server_stops_when_its_parent_is_gone` |
| B5 | `page_html` with `Page::Starting` and `Page::Failed`; `StartError` with the log | `wrong_doop_folders_give_clear_errors`, `a_server_that_exits_while_starting_gives_its_log`, WebKit check of the pages |
| B6 | `CanvasEvent::Exited` shows `Page::Stopped` with Restart | `a_killed_server_is_reported_with_its_log` |
| B7 | `CanvasOpen` in `keymap/presets.rs`, View menu, palette | keymap test, `canvas_open_asks_for_the_canvas_of_the_window_project` |
| B8 | `AppKit` lists the window in the Window menu; `Route::NextWindow` and `Route::Close`; quit stops the server | `canvas_keys_route_to_meru`, live check |
| B9 | `remember_canvas_window`, `restore_canvas`, `record_canvas_exit` | state round-trip test, live check |
| B10, B11 | `route_stroke`, `canvas_route`, `canvas_menu_command` | `canvas_keys_route_to_meru`, `canvas_keys_run_in_the_code_window_of_the_same_project` |
| B12, B14 | `ensure_canvas`, `canvasByProject` | real server test, `project_canvases_are_remembered_once`, WebKit check (same id after a restart) |
| B13 | `App::canvas_project` | `canvas_open_asks_for_the_canvas_of_the_window_project` |
| B15 | no project: the sign-in address with `next=/` | `canvas_open_asks_…` (request `OpenCanvas(None)`) |
| B16 | `set_look` and `sync_mode` run `window.__meru.setMode` | `canvas_follows_the_mode_and_its_pages_use_meru_colors`, WebKit check |
| B17 | `window_title`, transparent title bar in Meru's frame color | `titles_name_the_project`, live check |
| B18 | data folder `doop` next to `state.json` | real server test (data in the given folder) |
| B19 | nothing is written to the project folder | code review |

## Changes to the spec

See "Changes during implementation" in the spec: the Mode toggle moves to ⌥⇧⌘D, B16 and B17 are checked in headless WebKit and in the live check, and Edit menu items picked with the pointer go to the web view.

## Open points

- Only the live check can show the real window: the Window menu entry, ⌘\` in both directions, focus, the title bar color, the frame after a restart, and that no key is lost or doubled.
- In Design mode, the code window's `WKWebView` takes the keys, so ⇧⌘D does not open the canvas there. The View menu and the Command Palette do.
- With `editor.quitOnLastWindowClose` on, closing the last code window quits Meru also when the canvas window is open.
- Doop shows "ask the agent for a design" in the empty layers list. That text belongs to Part F.
