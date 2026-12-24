---
title: Meru Canvas, implementation report (Meru side)
type: report
sprint: "005"
backlog: X-01
status: done
created: 2026-12-24
updated: 2026-12-24
---

# Meru Canvas, implementation report (Meru side)

This report covers Parts A to E (B1 to B19) in Meru. Part F (B20 to B30) is in the personal Doop repository (`apps/doop`, 10 commits up to `9b6e018`).

## What changed

- New crate `crates/meru-canvas`: finds the Doop folder and a Node of 26.15.1 or newer, starts `node server/index.ts` in its own process group on a free port of `127.0.0.1` with a new secret in a private file (`MERU_DOOP_SECRET_FILE`), waits for `GET /api/locale-config`, keeps the last 200 log lines, reports an exit that Meru did not ask for, and stops the process group on drop. `DoopClient` makes and finds canvases (`/meru/canvases`) and builds the sign-in address. `examples/serve.rs` starts the server with the same code, for headless checks.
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
| B4 | `DoopServer::stop` and `Drop` (signals to the process group, so the server's Chrome stops too); `winc/canvas.rs` `sync_canvas` and `record_canvas_exit`; `MERU_PARENT_PID` | `drop_stops_the_whole_process_group` (with a real frame screenshot, so Chrome runs in the group), `server_stops_when_its_parent_is_gone` |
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
| B20 (Meru's part) | `meru-canvas/src/lib.rs` `write_secret_file` and `DoopServer::spawn`: the secret goes over in a `0600` file that the server deletes at boot | `the_secret_goes_over_in_a_file_and_nowhere_else`, `secret_files_are_private_and_new` |
| B25 (Meru's part) | The canvas window loads only addresses on `127.0.0.1` and Meru's own pages, which have no base address and load nothing. `accepts` takes page messages only from the main frame. | `only_the_expected_frame_may_post`, `refused_messages_do_nothing`, the WebKit check of the frames |

## Changes to the spec

See "Changes during implementation" in the spec: the Mode toggle moves to ⌥⇧⌘D, B16 and B17 are checked in headless WebKit and in the live check, and Edit menu items picked with the pointer go to the web view.

## Fix round 1

An independent verifier found four defects. These are the fixes.

1. Any frame could send keys to Meru. The frames of a canvas are HTML that anybody can write, and each frame could post `{type:'key'}` to `meruCanvas`. Meru then ran the key, for example ⌘Q. Now `DesignWebView::with_handler` gives the callback the frame that sent the message (`ScriptFrame`: `frameInfo.isMainFrame` and `frameInfo.securityOrigin`). The function `accepts` in `app/canvas.rs` decides. Only the main frame counts. The canvas page must have the origin of the running server and can send only `ready`, `title`, and `key`. Meru's own pages have an empty origin and can send only `retry` and `restart`, with the nonce of the page that Meru shows now. The `meruSurface` handler of the Design view works as before. WebKit has no way to give a handler to the main frame only. A handler in a separate content world would hide it from Doop's own page script too, so Meru checks each message instead.
2. The secret was in the environment of the server. Another process of the same user could read it with `ps eww`. Now Meru writes the secret into a new file with mode `0600` and gives only its path (`MERU_DOOP_SECRET_FILE`). The server reads the file and deletes it (Doop commit `0e54608`). If the file is still there when the server answers, Meru deletes it and writes a line in the log. Meru also deletes it when the start fails. Meru removes `MERU_DOOP_SECRET` from the environment of the server, in case Meru itself has one.
3. The process group test did not test Chrome. The server starts Chrome only for a screenshot, so the old test stopped a group without Chrome. Now the test makes a canvas and a frame, takes the frame screenshot (`GET /api/frames/<id>/screenshot.png` with the secret as the bearer), and makes sure that Chrome runs in the group of the server. After the stop, the test makes sure that no process of the group and no Chrome process remains.
4. With `editor.quitOnLastWindowClose` on, closing the last code window quit Meru also when the canvas window was open. Now the shared state of the windows knows whether the canvas window is open (`Shared::canvas_open`). Closing the last code window then only hides it. When the canvas window closes and no code window is on screen, Meru quits if the setting is on.

### Red-green checks

| Test | Without the fix | With the fix |
| --- | --- | --- |
| `drop_stops_the_whole_process_group` | The signals to the group removed: fails, "processes of the server's group are still there" (Chrome and 5 helpers) | passes, stop in about 0.1 s |
| `the_secret_goes_over_in_a_file_and_nowhere_else` | `MERU_DOOP_SECRET` in the environment again: fails, "the secret is in `ps eww`" | passes |
| `refused_messages_do_nothing` | The check in `Canvas::event` turned off: fails at the first key from a frame that Meru must refuse | passes |
| `only_the_expected_frame_may_post` | (tests `accepts` itself) | passes |
| `the_last_window_of_either_kind_quits` | `Shared::canvas_open` not used in `close_window_confirmed`: fails, "Meru quit with the canvas window open". The quit in `canvas_closed` removed: fails, "Meru did not quit with its last window" | passes |

Fresh results after the fixes: `meru-canvas` 7 unit tests and 8 server tests pass, `winc-config` 73 pass, `winc-app --lib` 665 pass (14 ignored). `cargo clippy --all-targets -- -D warnings` passes for `meru-canvas` and `winc-app`. The count of `Diff in` lines of `rustfmt --check` is 0 for each changed file.

A headless WebKit probe (a `WKWebView` without a window, `workspace/doop-verify/frameprobe`) showed the values that `accepts` gets. The main page on `127.0.0.1` gives `isMainFrame` true and its origin. A same-origin frame and a `srcdoc` frame give `isMainFrame` false with the origin of the server. A sandboxed frame gives false with an empty origin. A page loaded with `loadHTMLString` and no base address gives true with an empty origin. So the main frame check is necessary: a `srcdoc` frame has the origin of the server.

## Open points

- Only the live check can show the real window: the Window menu entry, ⌘\` in both directions, focus, the title bar color, the frame after a restart, and that no key is lost or doubled.
- In Design mode, the code window's `WKWebView` takes the keys, so ⇧⌘D does not open the canvas there. The View menu and the Command Palette do.
- Doop shows "ask the agent for a design" in the empty layers list. That text belongs to Part F.

## Verification record (round 2)

Date: 2026-12-24. The orchestrator ran the round 2 checks fresh. The verify agent of the first try stopped before it finished. The checks include the key change of commit `0b42f34` (⌘Y and the Canvas segment of the top bar pill).

| Check | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p meru-canvas` | 15 passed. 8 of them start the real Doop server. |
| `nice -n 10 cargo test -j 2 -p winc-config` | 73 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 665 passed, 14 ignored. |
| `nice -n 10 cargo clippy -j 2 -p winc-app -p meru-canvas -p winc-config --all-targets -- -D warnings` | Passed. |
| Doop `bun run typecheck` | No type errors in 1,518 files. |
| Doop `bun run lint` | Passed. |
| Doop `bun run build` | Passed. |
| Doop `npx vitest run tests/meru.server.test.ts tests/meruOffline.server.test.ts` | 2 files, 22 tests passed. |

The full Doop suite (about 5,950 tests) did not run in this round. In round 1, each full run failed 3 to 12 browser tests by timeout under load. Each one passed alone, and the upstream code shows the same failures.

Result: pass.

## Live check

The user ran the live check with the build in `/tmp/meru-live` and reported that it passed (2026-12-24).

## Change after the live check

The user asked for a key of the Command key and one other key, and for a control that does not need the keyboard. Commit `0b42f34`:

- "Canvas: Open" uses ⌘Y.
- The top bar pill is `Code | Design | Canvas`. A click on "Canvas" opens the canvas window.
- The Mode menu has a "Canvas" item with ⌘Y.
- "Toggle Code / Design" uses ⇧⌘D again.

In Design mode, the web view of the code window takes the keys, so ⌘Y can fail there. The Canvas segment works in both modes.

## User guide

1. Open a project folder in Meru.
2. Click "Canvas" in the `Code | Design | Canvas` pill at the right of the tab bar. You can also press ⌘Y, or select Mode > Canvas.
3. The canvas window shows "Starting the canvas…", then the canvas of the project. Each project has its own canvas.
4. Draw frames, add text and pages, and export a PNG from the menu of a frame.
5. Press ⌘` to go between the code window and the canvas window. Press ⌘W to close the canvas window. The canvas keeps your work.
6. The canvas follows the light or dark mode of Meru.
7. When you quit Meru, the canvas server stops. If the canvas window was open, it opens again at the next start.
