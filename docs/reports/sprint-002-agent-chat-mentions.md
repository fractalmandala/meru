---
title: Agent chat with @ mentions
type: report
sprint: "002"
backlog: C-01
status: verified
created: 2026-12-23
updated: 2026-12-23
---

# Agent chat with @ mentions

This report records the implementation of the spec at `docs/specs/sprint-002-agent-chat-mentions/spec.md`.

## Plan

1. Copy `pi_chat_core` into `crates/pi_chat_core`, and add it to the workspace and to `winc-app`.
2. Add the state and the logic in `crates/winc-app/src/app/tools/chat.rs`.
3. Add the wiring for one more tool: `ToolKind::Chat`, `AuxTab::Chat`, the status-bar button, the action, and the Fluent key.
4. Add the view in `crates/winc-app/src/view/tools/chat.rs`.
5. Add the mention logic and the mention list.
6. Add the unit tests, the snapshot tests, and the real pi test R1.
7. Run the checks for `winc-app`, `meru-design`, `winc-i18n`, and `pi_chat_core`.

## Log

Work started at commit `0a568a1`. The spec pins its line numbers to commit `00563ec`. The code that the spec names did not change between the two commits.

The agent copied `src/` and `extensions/` of `pi_chat_core` from the pi-chat module. The agent did not copy the `examples/` folder, because Meru does not use the terminal example. No file in the pi-chat module folder changed. The source used a wider line length than Meru, so the agent formatted the copy with `rustfmt --edition 2024`. The crate `Cargo.toml` takes `edition` and `publish` from the workspace and keeps `license = "MIT"`. It does not use the workspace lints, because those lints require documentation on every public item.

The `preserve_order` feature of `serde_json` is now on in the `winc-app` build. The Design tests and the `meru-design` tests pass with it, so the Design code did not need a change.

A test cannot set `MERU_PI_CHAT_SETTINGS`. In Rust 2024, `std::env::set_var` is `unsafe`, and the workspace denies unsafe code. The agent made three changes for this:

1. The pure function `chat_settings_path_with` holds the rule, and `chat_settings_path()` calls it with the real environment.
2. `ChatState` has the fields `settings_path` and `state_dir`. Only tests set them. They replace the configuration file and the state folder.
3. Step 5 and step 7 of R1 use `ChatState::settings_path` with a temporary file.

The behavior for the user does not change.

The spec says that the drop of `ChatState` stops pi when the window closes (B28). On macOS, a closed window is hidden, and its `App` stays. So `close_window_now` in `app/lifecycle/closing.rs` now calls `ChatState::reset`. The new snapshot test `chat_window_close_stops_pi` fails without this line and passes with it. When Meru quits, pi stops too: the agent made sure that `pi --mode rpc` exits about one second after its standard input closes.

A test window has no event proxy, so `ensure_chat` never starts pi in a test (B45). The new function `App::chat_start(folder, notify)` holds the start. R1 calls it with its own `Notify`. The snapshot tests that need a chat object call it with the pi binary `no-such-pi-meru-test`. The real start code runs, finds no binary, and stops with its error. No process starts.

The composer uses `draw_code_area`. That function colors Markdown headings, so the agent added `CodeHighlight::Plain` for the composer.

Some tests that the spec calls unit tests need a window. They are snapshot tests in `app/snapshot/chat.rs`: `chat_composer_keys` and `chat_access_mode_picker`. The new snapshot test `chat_mention_keys` checks Tab and Enter (B36), Up and Down (B35), the close cases (B38), and the first Enter with no match (B39). The second Enter of B39 needs a ready pi, so R1 step 3 checks it.

A test cannot open a "text" dialog (B24) without a fake, because no bundled extension asks a text question. The rule is in `App::chat_send`. R1 step 5 now also cancels a real guard question with Escape (B25).

The spec does not say where the access mode picker is. The picker button is in a footer row under the composer. The picker opens above the button.

For a project folder outside the chat folder, the reference is `@` and the absolute path, with no `/` at the end. This follows B37 as written.

The spec changed in these places, with the reasons above:

- Technical item 2, and the new items 7a and 7b.
- The testing rows for B8, B13, B21 to B25, B28, B30, B35, B36, B38, and B39.
- R1 steps 5 and 7.

## After Implementation

### Files changed

| File | Change |
| --- | --- |
| `crates/pi_chat_core/` (new) | The crate from the pi-chat module: `Cargo.toml`, `src/`, and `extensions/`. |
| `Cargo.toml` | `pi_chat_core` in `[workspace.dependencies]`. |
| `Cargo.lock` | The new crate, and the `preserve_order` dependencies of `serde_json`. |
| `NOTICE` | Where `pi_chat_core` came from, and its MIT license. |
| `crates/winc-app/Cargo.toml` | The dependency on `pi_chat_core`. |
| `crates/winc-app/src/app/tools/chat.rs` (new) | `ChatState`, `ChatEvent`, `ChatPlace`, the mention functions, `transcript_rows`, `dialog_buttons`, the `App` methods, and 8 unit tests. |
| `crates/winc-app/src/view/tools/chat.rs` (new) | The panel: header, transcript, stop bar, dialog bar, composer, footer, mention list, and access mode picker. |
| `crates/winc-app/src/app/snapshot/chat.rs` (new) | 11 window tests and the real pi test `chat_real_pi`. |
| `crates/winc-app/src/app/snapshot/mod.rs` | Registers `mod chat`. |
| `crates/winc-app/src/app/tools/mod.rs` | `ToolKind::Chat`, `ToolFocus::ChatComposer`, the chat `ToolHit` variants, `chat_dock` and `chat`, and the chat arms. |
| `crates/winc-app/src/view/tools/mod.rs` | Draws the chat, and adds `CodeHighlight::Plain`. |
| `crates/winc-app/src/app.rs` | `UserEvent::Chat`. |
| `crates/winc-app/src/app/lifecycle/events.rs` | Routes `UserEvent::Chat` to `handle_chat_event`. |
| `crates/winc-app/src/app/lifecycle/closing.rs` | `close_window_now` stops pi. |
| `crates/winc-app/src/app/workspace/aux_tabs.rs`, `aux_tabs/session.rs`, `app/terminal/docks.rs` | `AuxTab::Chat`. |
| `crates/winc-app/src/app/status/status_bar.rs`, `app/hover.rs`, `view/status.rs`, `view/workspace/panel.rs`, `view/terminal/tabs.rs`, `icons.rs` | The Agent button in the status bar, its tooltip, the tab title "Agent", and the icon `chat_tool`. |
| `crates/winc-app/src/keymap/action.rs`, `action/list.rs`, `action/title.rs`, `action/english.rs`, `action/group.rs`, `app/input/actions.rs` | The action `ToggleChat`, with no default key. |
| `crates/winc-i18n/locales/*/commands.ftl` | The key `cmd-toggle-chat` in three languages. |
| `docs/specs/sprint-002-agent-chat-mentions/spec.md` | The changes in the log. |
| `docs/design-program/SPRINTS.md` | The link to this report. |
| `docs/reports/sprint-002-agent-chat-mentions.md` | This report. |

### Changes and the behavior items that they address

1. The crate `pi_chat_core` is now Meru code. Items: B6, B8, B14, B18, B34.
2. `ToolKind::Chat` and its wiring make the "Agent" tab a dock tool. It opens from the status bar, the action "Toggle Agent Chat", and the tab strip. Its default dock is right, and it has no default key. Items: B1, B2, B43.
3. `show_tool_tab` gives the focus to the composer, and `init_tool_state` calls `ensure_chat`. Items: B2, B4.
4. The chat state is in `ToolsState`, so a change between Code mode and Design mode does not change it. Item: B3.
5. `chat_place` and `ensure_chat` start pi only for a shown panel with a local open folder and an event proxy. They read the login-shell environment on a background thread. Items: B4, B5, B6, B9, B10, B45.
6. `chat_tick` (from `tools_tick`) stops pi and clears the chat when the open folder changes, and starts a new pi when the panel shows. It also closes the mention list when the composer loses the focus. Items: B9, B27, B38.
7. `chat_start` reads `pi-chat.json` (or `MERU_PI_CHAT_SETTINGS`) and uses the state folder `<config dir>/pi-chat`. Item: B8.
8. The access mode picker shows three rows with an icon, a name, a description, and a check mark. `chat_set_access_mode` writes `access_mode` and keeps the other fields, and applies the mode to the running pi without a restart. Item: B8a.
9. The header shows the status, and New, Stop, or Restart. The stop bar shows the first lines of the reason and Restart. Restart opens the saved session again. Items: B7, B11, B15, B16.
10. `on_key_chat` holds the composer keys: Enter, Shift+Enter, Alt+Enter, Tab, Up, Down, Page Up, Page Down, and Escape, in the order of the spec. Items: B12, B13, B14, B15, B24, B25, B35, B36, B38, B39.
11. `chat_send` sends the text as typed, empties the composer, and answers a text dialog. Items: B7, B12, B24, B25.
12. `transcript_rows` and the view show user messages, agent answers, thinking lines, tool rows, errors, and notices. The transcript follows the last line and scrolls with the mouse wheel. Items: B17, B18, B19, B20.
13. The dialog bar shows the title, the message, the guard detail, and one button for each answer. Items: B21, B22, B23, B25.
14. Closing the tab keeps `ChatState`. Closing the window stops pi. Each `App` has its own `ChatState`. Items: B26, B28, B29.
15. `handle_chat_event` puts the text from pi in the composer. Item: B30.
16. `mention_start`, `mention_items`, `filter_mentions`, and `insert_mention` hold the mention rules. `chat_mention_sources` reads the tabs of the front pane first, then the tabs of the other panes, and removes repeats. `chat_composer_changed` opens the list when the user types `@`, and `chat_sync_mention` filters or closes it. The list shows 8 rows above the composer and scrolls. Items: B31 to B42.

### Checks

| Check | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | 19 passed, 1 ignored (`chat_real_pi`). |
| `MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture` | 1 passed. All seven steps passed with the real pi and a real model. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | 9 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 619 passed, 14 ignored. |
| `nice -n 10 cargo test -j 2 -p meru-design` | 10 passed. |
| `nice -n 10 cargo test -j 2 -p winc-i18n` | 2 passed. |
| `nice -n 10 cargo test -j 2 -p pi_chat_core` | 22 passed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass, no warnings. |
| `nice -n 10 cargo clippy -j 2 -p pi_chat_core --all-targets -- -D warnings` | Pass, no warnings. |
| `rustfmt --edition 2024 --check` on each changed Rust file | No count is larger than at `HEAD`. The agent measured `HEAD` in a temporary Git worktree and removed it after. The counts are: `app.rs` 82 and 82, `app/tools/mod.rs` 21 and 21, `view/tools/mod.rs` 23 and 23, `app/snapshot/mod.rs` 2 and 2, `view/workspace/panel.rs` 3 and 3, and `view/terminal/tabs.rs` 1 and 1. The other changed files have 0. The new files and `crates/pi_chat_core/src/lib.rs` have 0. |

The `engine/` folder did not change, so the engine checks did not run.

### Expected outcome

The user opens the Agent tab from the status bar, the command palette, or the tab strip. In a local folder, the header shows "Starting pi…" and then "Ready". The user types a message, and the answer streams into the transcript with its tool rows. `@` opens a list of the projects and the open files, and Enter or Tab puts a reference such as `@src/lib/Button.svelte` into the message. The access mode picker changes the mode for the next tool call. Closing the window or changing the folder stops pi.

### Evaluation

The work delivers every behavior item from B1 to B45. The real pi test R1 passed all seven steps with `anthropic/claude-opus-5-5`. Pi read a mentioned file. The test denied one real guard question and cancelled one more. Stop ended a `sleep 30` call, and a steer message arrived during a turn. No pi process stayed after the drop.

These gaps remain:

- No test opens a "text" dialog (B24), because no real extension asks one. The rule is in `App::chat_send`.
- Two-window behavior (B29) follows from one `ChatState` for each `App`. No test opens two windows.
- The live check L1 is not done. The orchestrator does it after the verify step.

## User guide

The Agent tab is a chat panel in the side panel of Meru. It runs the pi coding agent in the open folder of the window. This guide covers the first run and revision 1 of the sprint. Before you start, make sure that these two conditions are true:

- The `pi` program is installed, and a login shell can find it.
- Pi has a model and a key in its own configuration (`~/.pi/agent`).

### Open the Agent tab

1. Open a local folder in Meru. If the window has no folder, the tab shows "Open a folder to chat with the agent." A folder on a remote host does not work.
2. Open the tab in one of three ways:
   - Click the Agent button (the speech-bubble icon) in the status bar. The tool buttons are on the right side of the bar, and the Agent button is the rightmost of them.
   - Open the command palette and run "Toggle Agent Chat". This action has no default key. You can bind a key in the shortcut settings.
   - Click the "Agent" tab in the panel tab strip, if the tab is already in a dock.
3. Wait until the header changes from "Starting pi…" to "Ready". You can type while pi starts, but Enter does not send yet.

The tab opens in the right dock. You can move it to the bottom dock, pin it, or close it, in the same way as the other tools. A pinned Agent tab opens again after a restart of Meru. The chat stays when you change between Code mode and Design mode. If you close the tab, pi continues to run, and the chat stays. If you change the open folder, Meru stops pi, clears the chat, and starts a new pi in the new folder. If you close the window, Meru stops pi.

### Send a message

1. Click the message box at the bottom of the tab. When the tab opens, the message box gets the focus.
2. Type the message. Press Shift+Enter for a new line.
3. Press Enter to send. The answer streams into the transcript above the message box. A tool call shows as one line with its name, the command or the path, and its status.
4. If the agent works, Enter sends a "steer" message by default. Alt+Enter sends a "follow-up" message. The `enter_while_running` field of `pi-chat.json` changes the default.
5. To stop the agent, click Stop in the header, or press Escape in the message box.
6. To start a new session, click New in the header when the status is "Ready".

If pi stops, the header shows "Stopped", and a bar shows the reason. Click Restart to start pi again. Restart opens the saved session again.

### Mention a file or a project

1. In the message box, type `@` at the start of the text, or after a space or a new line. A list opens above the message box. The list shows the open files first, then the projects.
2. Type part of a name or a path, for example `btn` for `Button.svelte` or `packa` for `package.json`. The list searches all the files of the project, as Quick Open does, and also the folders. The file does not have to be open. The list shows only the rows that match. While Meru builds the file index, the list shows the open files and the projects, and the row "Indexing files…".
3. Press Up or Down to select a row.
4. Press Enter or Tab, or click the row. Meru puts the reference into the message, for example `@src/lib/Button.svelte`, and one space after it. A folder reference ends with `/`, for example `@src/lib/`. A file outside the open folder gets its absolute path.
5. Complete the message and press Enter to send it.

To close the list and keep the text, press Escape or type a space. If no row matches, the list shows "No file or folder matches." Then the first Enter closes the list, and the next Enter sends the message.

A reference is only text. The agent reads the file from disk. If the file has changes that you want the agent to see, save it first.

### Answer a question from the agent

Some tools ask before they run. A bar shows above the message box with the question and one button for each answer. For an access question, the buttons are "Allow once", "Always allow this tool", and "Deny". Click a button to answer. Press Escape in the message box to cancel the question.

### Change the access mode

1. Click the access mode button in the footer under the message box. The button shows the active mode, for example "Full access ▾".
2. Select one of the three modes:
   - "Supervised": the agent asks before commands and file changes.
   - "Auto-accept edits": the agent changes files without a question, and asks before other actions.
   - "Full access": the agent runs commands and changes files without a question. This is the default.

The new mode applies from the next tool call. Pi does not restart. Meru saves the mode in the `access_mode` field of `pi-chat.json` in the Meru configuration folder. To use a different file, set the environment variable `MERU_PI_CHAT_SETTINGS` to its path.

### Change the model

1. Click the model button in the footer, to the right of the access mode button. The button shows the model of the session, for example "claude-opus-5-5 ▾".
2. Type in the field at the top of the list to filter the models, for example `anthropic opus`. The favorite models of `pi-chat.json` come first. A check mark shows the active model.
3. Click a row, or select it with Up or Down and press Enter. Press Escape to close the list.

Pi uses the new model at once, without a restart. Meru saves `provider` and `model` in `pi-chat.json`, and the next start of pi uses that model. New keeps the model. If the model cannot answer, the transcript shows the error. Then select another model.

## Fix (round 1)

The verifier found one failure: B32 had no working test. In Meru, a file in two panes is one document, and each pane has a tab for it. The old `chat_mention_sources` read `editor.documents`, where that document shows one time. So the repeat filter did nothing, and the old test built its expected list with the same repeat rule.

The agent made these changes:

1. `App::chat_mention_sources` now reads the tabs of the front pane (`editor.tabs()`) and then the tabs of each other pane (`editor.panes.others`). This is the order of B32. A file in two panes now comes two times in the walk, and the repeat filter removes the second one.
2. The test `chat_mention_sources` makes sure that `short.rs` has a tab in the front pane and in the other pane, and that there is one untitled document. It compares the rows with a fixed list: the root, the attached folder, `short.rs`, and `a.txt`.
3. The spec now gives the pane walk in technical item 2 and the new test in the row for B32, B33, and B40.

Red-green check: without the line `if !files.contains(path)`, the test fails, because the rows have `short.rs` two times. With the line, the test passes.

The checks after the fix:

| Check | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | 19 passed, 1 ignored. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | 9 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 619 passed, 14 ignored. |
| Real pi test R1 with `anthropic/claude-opus-5-5` | 1 passed, all seven steps. Step 3 uses the mention list. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass. |
| `rustfmt --edition 2024 --check` | `app/tools/chat.rs` 0, `app/snapshot/chat.rs` 0, and `app.rs` 82, the same as at `HEAD`. |

## Verification record (round 1)

Date: 2026-12-23. Base commit: `0a568a1`, with the sprint changes not committed. A new verify agent ran every check again in this round. It did not use the results of the earlier agents.

### Result

Round 1 fails. One spec item has no working test: the test `chat_mention_sources` does not open the same file two times. So no test proves that the mention list shows each open file one time (B32). All other items have fresh passing evidence.

### Scope

The verify agent read `git status --short` and `git diff`. The changes are in the areas that the spec names: the new crate `crates/pi_chat_core`, three new chat files and wiring edits in `crates/winc-app`, the Fluent key in `crates/winc-i18n`, `Cargo.toml`, `Cargo.lock`, `NOTICE`, the spec, `SPRINTS.md`, and the two sprint reports. `engine/`, `crates/meru-design`, `src/app/design.rs`, and `src/view/design/` did not change. No file in the pi-chat module folder is newer than commit `0a568a1`. The Rust files in `crates/pi_chat_core/src` are the same as the module files after `rustfmt` with one line width. The files in `extensions/` are the same (`diff -r`).

### Commands

Each Rust command ran with `~/.cargo/bin` in the `PATH`.

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | Exit 0. 19 passed, 1 ignored (`chat_real_pi`). |
| `MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture` | Exit 0. 1 passed in 25.9 s. The output shows steps 1 to 7. `pgrep -fl "pi --mode rpc"` found no process before and after the test. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | Exit 0. 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | Exit 0. 9 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | Exit 0. 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | Exit 0. 619 passed, 14 ignored. |
| `nice -n 10 cargo test -j 2 -p meru-design` | Exit 0. 10 passed. |
| `nice -n 10 cargo test -j 2 -p winc-i18n` | Exit 0. 2 passed. |
| `nice -n 10 cargo test -j 2 -p pi_chat_core` | Exit 0. 22 passed. |
| `node --test` in `crates/pi_chat_core/extensions/guard`, `title`, and `workflow` | 21, 22, and 17 passed. 0 failed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Exit 0. No warnings. |
| `nice -n 10 cargo clippy -j 2 -p pi_chat_core --all-targets -- -D warnings` | Exit 0. No warnings. |
| `nice -n 10 cargo clippy -j 2 -p winc-i18n --all-targets -- -D warnings` | Exit 0. No warnings. |
| `cd engine && npx tsc -p tsconfig.json --noEmit && npm run build && npm run test:e2e` | Exit 0. 6 of 6 and 7 of 7 steps passed. The engine did not change. The agent ran it because the test report asked for one more run. |

### Format counts

The agent made the worktree `/tmp/meru-fmt-base` at `0a568a1` with `git worktree add`, ran `rustfmt --edition 2024 --check` on the same paths there, and removed the worktree with `git worktree remove`. The agent counted the lines that start with `Diff in`.

| File | `0a568a1` | Now |
| --- | --- | --- |
| `crates/winc-app/src/app.rs` | 82 | 82 |
| `crates/winc-app/src/app/tools/mod.rs` | 21 | 21 |
| `crates/winc-app/src/view/tools/mod.rs` | 23 | 23 |
| `crates/winc-app/src/view/workspace/panel.rs` | 3 | 3 |
| `crates/winc-app/src/app/snapshot/mod.rs` | 2 | 2 |
| `crates/winc-app/src/view/terminal/tabs.rs` | 1 | 1 |
| The other 15 changed `.rs` files | 0 | 0 |
| Total | 132 | 132 |

The 14 new `.rs` files have 0 `Diff in` lines, and `rustfmt` gave exit 0 for each. These are the 11 files in `crates/pi_chat_core/src` and the three new chat files in `crates/winc-app`.

### Red-green checks

For each new test, the agent removed or changed only the code that the test covers. The agent kept the test, ran it, put back the code, and ran it again. The script `/tmp/v1bak/redgreen.py` did these steps. It made a copy of each file before the change and made sure that the file was the same after the restore. The command for each run was `nice -n 10 cargo test -j 2 -p winc-app --lib <test>`.

| Test | Change to the code | Without the code | With the code |
| --- | --- | --- | --- |
| `chat_place_for_roots` | Remove the `Remote` arm of `chat_place`. | Fail (exit 101) | Pass |
| `chat_settings_path_uses_env_override` | Use `config.json` and not `pi-chat.json`. | Fail | Pass |
| `chat_mention_references` | Remove the double quotes for a path with a space. | Fail | Pass |
| `chat_mention_start` | Accept an `@` after any character. | Fail | Pass |
| `chat_mention_filter_and_selection` | Up does not wrap. | Fail | Pass |
| `chat_dialog_answers` | No gives `Confirmed(true)`. | Fail | Pass |
| `chat_scroll_follows_bottom` | The transcript does not follow the last line. | Fail | Pass |
| `chat_mention_insert` | No space after the reference. | Fail | Pass |
| `chat_tool_toggles_from_action_status_and_tab` | Remove the `StatusItem::Chat` click. | Fail | Pass |
| `chat_tool_focus_move_and_pin` | Remove `"chat"` from `ToolKind::from_id`. | Fail | Pass |
| `chat_does_not_start_without_proxy` | Set `env_pending` before the proxy check. | Fail | Pass |
| `chat_stops_on_folder_change` | Remove `reset` from `ensure_chat`. | Fail | Pass |
| `chat_close_keeps_state` | `close_tool_tab` resets the chat. | Fail | Pass |
| `chat_window_close_stops_pi` | Remove `self.tools.chat.reset()` from `closing.rs`. | Fail | Pass |
| `chat_empty_states` | No message for a window with no folder. | Fail | Pass |
| `chat_mention_sources` | Remove the attached folders. | Fail | Pass |
| `chat_mention_sources` | Remove the repeat filter `if !files.contains(path)` (line 673 of `app/tools/chat.rs`). | Pass (no fail) | Pass |
| `chat_mention_keys` | Tab does not insert. | Fail | Pass |
| `chat_composer_keys` | Remove the Shift+Enter arm. | Fail | Pass |
| `chat_access_mode_picker` | `save_access_mode` does not keep the other fields. | Fail | Pass |

The repeat filter change did not fail. The agent printed the documents of the test window: `short.rs`, `a.txt`, and one untitled document. `split_editor` shows `short.rs` in two panes, but the window has only one document for it. Also, the test makes its expected file list from `app.editor.documents` with the same repeat rule. So the test cannot find a repeated file.

After the red-green checks, `git diff | md5` gave `d8cf055c21b3e9c53445571bab8422a3`, and `git status --short | md5` gave `5a816fad0a1ba1e16e50002d9494e19e`. Both are the same as before the checks.

### Checklist

| Item | Evidence | Result |
| --- | --- | --- |
| B1 | `chat_tool_toggles_from_action_status_and_tab` passed, and it has a red. `aux_tabs.rs` line 76 puts the tab in the right dock. | Pass |
| B2 | `chat_tool_focus_move_and_pin` passed: focus, move, pin, and restore of pinned tools. | Pass |
| B3 | `chat_tool_focus_move_and_pin` passed: Design mode keeps the tab and the composer text. | Pass |
| B4 | `chat_does_not_start_without_proxy` passed. `ensure_chat` (line 489) runs only from `init_tool_state` and `chat_tick`. R1 step 1 passed. | Pass |
| B5 | `chat_stops_on_folder_change` passed: the chat folder is the root. `chat_start` uses that folder as `cwd`. | Pass |
| B6 | `ensure_chat` reads the environment with `spawn_blocking` (line 511). R1 step 1 passed. | Pass |
| B7 | `chat_composer_keys` passed: Enter keeps the text without a ready pi. R1 step 1 passed: "Starting pi…" then "Ready". | Pass |
| B8 | `chat_settings_path_uses_env_override` passed, and it has a red. | Pass |
| B8a | `chat_access_mode_picker` passed, and it has a red. R1 step 5 passed: Supervised with the same pi process ID. | Pass |
| B9 | `chat_empty_states` passed, and it has a red. `chat_tick` calls `ensure_chat` when the panel shows. | Pass |
| B10 | `chat_place_for_roots` passed, and it has a red. | Pass |
| B11 | R1 step 7 passed: the stop reason and Restart. `chat_restart` (line 603) opens the saved session again. | Pass |
| B12 | R1 steps 2 and 3 passed. `can_send` in `pi_chat_core/src/session.rs` line 215 allows Ready or Working and no dialog. | Pass |
| B13 | `chat_composer_keys` passed, and it has a red. The composer is five lines high (`view/tools/chat.rs` line 140). | Pass |
| B14 | R1 step 4 passed: a steer message during a turn. Alt+Enter gives `SendBehavior::Alternate` (`app/tools/chat.rs` line 791). | Pass |
| B15 | R1 step 4 passed: Escape stopped `sleep 30` in less than 10 seconds. | Pass |
| B16 | R1 step 4 passed: New gave an empty transcript. | Pass |
| B17 | R1 step 2 passed: user, agent, `bash` tool row (done), and text. Thinking, error, and notice rows are in `view/tools/chat.rs` lines 284, 309, and 310. | Pass |
| B18 | R1 step 2 passed: the tool row showed running, then done. | Pass |
| B19 | `chat_scroll_follows_bottom` passed, and it has a red. The mouse wheel arm is in `app/tools/mod.rs` line 739. | Pass |
| B20 | `chat_empty_states` passed. The hint text is in `draw_transcript`. | Pass |
| B21, B22 | `chat_dialog_answers` passed, and it has a red. | Pass |
| B23 | R1 step 5 passed: a real guard question with three buttons, and Deny. | Pass |
| B24 | `chat_send` answers a text dialog (`app/tools/chat.rs` line 568). The bar shows "Type the answer and press Enter." (`view/tools/chat.rs` line 432). | Pass |
| B25 | R1 step 5 passed: Escape cancelled a real guard question. | Pass |
| B26 | `chat_close_keeps_state` passed, and it has a red. | Pass |
| B27 | `chat_stops_on_folder_change` passed, and it has a red. | Pass |
| B28 | `chat_window_close_stops_pi` passed, and it has a red. R1 step 6 passed. | Pass |
| B29 | Each `App` has its own `ToolsState` and `ChatState`. The spec accepts this. | Pass |
| B30 | `chat_composer_keys` passed. | Pass |
| B31 | `chat_mention_start` passed, and it has a red. | Pass |
| B32 | `chat_mention_sources` passed, and it has a red for the attached folders. No test opens a file two times, and the repeat filter change did not fail the test. | Fail |
| B33 | `chat_mention_sources` passed: names and kinds. The path in dim text is in `draw_mentions`. | Pass |
| B34 | `chat_mention_filter_and_selection` passed: `btn`, case, the empty query, and the limit of 50. | Pass |
| B35 | `chat_mention_filter_and_selection` and `chat_mention_keys` passed, and both have a red. | Pass |
| B36 | `chat_mention_insert` and `chat_mention_keys` passed, and both have a red. A row click calls `chat_insert_mention` (line 868). | Pass |
| B37 | `chat_mention_references` passed, and it has a red. | Pass |
| B38 | `chat_mention_keys` and `chat_mention_start` passed. `chat_tick` (line 825) closes the list when the composer loses the focus. | Pass |
| B39 | `chat_mention_keys` passed: the first Enter. R1 step 3 passed: the second Enter sent. | Pass |
| B40 | `chat_mention_sources` passed: `Cargo.toml` shows the next time the list opens. | Pass |
| B41 | `chat_mention_insert` passed. R1 step 3 passed: the sent text equals the composer text, and pi read the word from `notes.md`. | Pass |
| B42 | `chat_empty_states` passed: the list is above the composer and inside the panel. | Pass |
| B43 | `--lib tools` (14) and `--lib problems` (9) passed. | Pass |
| B44 | `--lib design` (35) and `meru-design` (10) passed. | Pass |
| B45 | `chat_does_not_start_without_proxy` passed, and it has a red. | Pass |

### Documents

`docs/reports/sprint-002-agent-chat-mentions.md` and `docs/test-reports/sprint-002-agent-chat-mentions.md` exist. Both have the frontmatter of `AGENTS.md`. The agent searched the text outside code blocks for em-dashes, bold text, semicolons, contractions, and the words "should", "may", "might", "could", and "would". It found none.

### Failures

1. The test `chat_mention_sources` does not show a file in two documents, so no test proves that the mention list shows each open file one time (B32). The spec says that this test has "one repeated in two panes". The fix is to make two documents for one path in the test. The test must then compare the rows with a fixed list of names, not with a list made with the same repeat rule.

### Notes

- The live check L1 did not run in this round. The orchestrator does it after the verify step.
- The `target` folder was 11 GB at the start of this round. Size rule 3 applies, so the verify agent deleted `target/debug/incremental` and `target/release/incremental` at the end of the round. After that, the folder was 8.3 GB.

## Verification record (round 2)

Date: 2026-12-23. Base commit: `0a568a1`, with the sprint changes not committed. A new verify agent ran every check again in this round. It did not use the results of the earlier agents. Each Rust command ran with `~/.cargo/bin` in the `PATH`.

### Result

Round 2 passes. Each behavior item from B1 to B45 has fresh evidence. The failure of round 1 (B32) is fixed: the red-green check for the repeat filter now fails without the fix and passes with it. The live check L1 did not run in this round. The orchestrator does L1 after the verify step.

### Scope

The verify agent read `git status --short` and `git diff`. The changes are in the areas that the spec names:

- The new crate `crates/pi_chat_core`.
- The three new chat files and the wiring edits in `crates/winc-app`.
- The key `cmd-toggle-chat` in `crates/winc-i18n`.
- `Cargo.toml`, `Cargo.lock`, `NOTICE`, the spec, `SPRINTS.md`, and the two sprint reports.

The wiring edits add match arms, list entries, and one line in `closing.rs`, as technical items 5 to 10 say. `engine/`, `crates/meru-design`, `src/app/design.rs`, and `src/view/design/` did not change. No file in the pi-chat module folder is newer than commit `0a568a1`. Each file in `crates/pi_chat_core/src` is the same as the module file after `rustfmt --edition 2024`. The folder `extensions/` is the same as in the module (`diff -r`).

### Commands

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | Exit 0. 19 passed, 1 ignored (`chat_real_pi`). |
| `MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture` | Exit 0. 1 passed in 26.9 s. The output shows steps 1 to 7. `pgrep -fl "pi --mode rpc"` found no process before and after the test. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | Exit 0. 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | Exit 0. 9 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | Exit 0. 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | Exit 0. 619 passed, 14 ignored. |
| `nice -n 10 cargo test -j 2 -p meru-design` | Exit 0. 10 passed. |
| `nice -n 10 cargo test -j 2 -p winc-i18n` | Exit 0. 2 passed. |
| `nice -n 10 cargo test -j 2 -p pi_chat_core` | Exit 0. 22 passed. |
| `node --test` in `crates/pi_chat_core/extensions/guard`, `title`, and `workflow` | Exit 0. 21, 22, and 17 passed. 0 failed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Exit 0. No warnings. The agent touched `src/lib.rs` first, so that Clippy checked the crate again. |
| `nice -n 10 cargo clippy -j 2 -p pi_chat_core --all-targets -- -D warnings` | Exit 0. No warnings. The crate was checked again after a touch of `src/lib.rs`. |
| `nice -n 10 cargo clippy -j 2 -p winc-i18n --all-targets -- -D warnings` | Exit 0. No warnings. |

The `engine/` folder did not change, so the engine checks are not a check for this sprint.

### Format counts

The agent made the worktree `/tmp/meru-fmt-base` at `0a568a1` with `git worktree add`. It ran `rustfmt --edition 2024 --check` on the same paths there, and then removed the worktree with `git worktree remove`. The agent counted the lines that start with `Diff in`.

| File | `0a568a1` | Now |
| --- | --- | --- |
| `crates/winc-app/src/app.rs` | 82 | 82 |
| `crates/winc-app/src/app/tools/mod.rs` | 21 | 21 |
| `crates/winc-app/src/view/tools/mod.rs` | 23 | 23 |
| `crates/winc-app/src/view/workspace/panel.rs` | 3 | 3 |
| `crates/winc-app/src/app/snapshot/mod.rs` | 2 | 2 |
| `crates/winc-app/src/view/terminal/tabs.rs` | 1 | 1 |
| The other 15 changed `.rs` files | 0 | 0 |
| Total | 132 | 132 |

The 14 new `.rs` files have 0 `Diff in` lines. These are the 11 files in `crates/pi_chat_core/src` and the three new chat files in `crates/winc-app`.

### Red-green checks

For each new test, the agent changed only the code that the test covers and kept the test. Then it ran the test, put back the code, and ran the test again. The script `/tmp/v2rg/rg.py` did these steps. It made sure that each file was the same as before after the restore. The command for each run was `nice -n 10 cargo test -j 2 -p winc-app --lib <test>`.

| Test | Change to the code | Without the code | With the code |
| --- | --- | --- | --- |
| `chat_place_for_roots` | Remove the `Remote` arm of `chat_place`. | Fail (exit 101) | Pass |
| `chat_settings_path_uses_env_override` | Use `config.json` and not `pi-chat.json`. | Fail | Pass |
| `chat_mention_references` | Remove the double quotes for a path with a space. | Fail | Pass |
| `chat_mention_start` | Accept an `@` after any character. | Fail | Pass |
| `chat_mention_filter_and_selection` | Up stops at the first row and does not wrap. | Fail | Pass |
| `chat_dialog_answers` | No gives `Confirmed(true)`. | Fail | Pass |
| `chat_scroll_follows_bottom` | The transcript does not follow the last line. | Fail | Pass |
| `chat_mention_insert` | No space after the reference. | Fail | Pass |
| `chat_tool_toggles_from_action_status_and_tab` | Remove the `StatusItem::Chat` click in `status_bar.rs`. | Fail | Pass |
| `chat_tool_focus_move_and_pin` | Remove `"chat"` from `ToolKind::from_id`. | Fail | Pass |
| `chat_does_not_start_without_proxy` | Set `env_pending` before the proxy check. | Fail | Pass |
| `chat_stops_on_folder_change` | Remove `reset` from `ensure_chat`. | Fail | Pass |
| `chat_close_keeps_state` | `close_tool_tab` resets the chat. | Fail | Pass |
| `chat_window_close_stops_pi` | Remove `self.tools.chat.reset()` from `closing.rs`. | Fail | Pass |
| `chat_empty_states` | No message for a window with no folder. | Fail | Pass |
| `chat_mention_sources` | Remove the repeat filter `if !files.contains(path)`. | Fail: the rows have `short.rs` two times. | Pass |
| `chat_mention_keys` | Tab does not insert. | Fail | Pass |
| `chat_composer_keys` | Shift+Enter does not put a new line. | Fail | Pass |
| `chat_composer_keys` | `SetComposerText` does not change the text. | Fail | Pass |
| `chat_access_mode_picker` | `save_access_mode` does not keep the other fields. | Fail | Pass |

After the red-green checks, `git diff | md5` gave `4a3ed93484d0364f1b9a5fa0e93b7c81`, the same as before the checks. `git status --short | md5` gave `5a816fad0a1ba1e16e50002d9494e19e`, also the same. The md5 sums of the untracked sprint files did not change.

### Checklist

| Item | Evidence | Result |
| --- | --- | --- |
| B1 | `chat_tool_toggles_from_action_status_and_tab` passed, and it has a red. `aux_tabs.rs` line 76 and the default `right: true` (`app/tools/mod.rs` line 129) put the tab in the right dock. | Pass |
| B2 | `chat_tool_focus_move_and_pin` passed, and it has a red: focus, move, pin, and restore of pinned tools. | Pass |
| B3 | `chat_tool_focus_move_and_pin` passed: Design mode keeps the tab and the composer text. | Pass |
| B4 | `chat_does_not_start_without_proxy` passed, and it has a red. `ensure_chat` runs only from `init_tool_state` and `chat_tick` (line 830). R1 step 1 passed. | Pass |
| B5 | `chat_stops_on_folder_change` passed: the chat folder is the root. `chat_start` uses that folder as `cwd`. | Pass |
| B6 | `ensure_chat` reads the environment with `spawn_blocking` (`app/tools/chat.rs` line 511). R1 step 1 passed. | Pass |
| B7 | `chat_composer_keys` passed: Enter keeps the text without a ready pi. R1 step 1 passed: "Starting pi…" and then "Ready". | Pass |
| B8 | `chat_settings_path_uses_env_override` passed, and it has a red. | Pass |
| B8a | `chat_access_mode_picker` passed, and it has a red. R1 step 5 passed: Supervised with the same pi process ID. | Pass |
| B9 | `chat_empty_states` passed, and it has a red. `chat_tick` calls `ensure_chat` when the panel shows. | Pass |
| B10 | `chat_place_for_roots` passed, and it has a red. The message is in `view/tools/chat.rs` line 95. | Pass |
| B11 | R1 step 7 passed: the stop reason and Restart. `chat_restart` (line 603) opens the saved session again. | Pass |
| B12 | R1 steps 2 and 3 passed. `can_send` in `pi_chat_core/src/session.rs` line 215 allows Ready or Working with no dialog. | Pass |
| B13 | `chat_composer_keys` passed, and it has a red. The composer is five lines high (`view/tools/chat.rs` line 140). | Pass |
| B14 | R1 step 4 passed: a steer message during a turn. Alt+Enter gives `SendBehavior::Alternate` (line 796). The default is `EnterBehavior::Steer` (`pi_chat_core/src/settings.rs` line 52). | Pass |
| B15 | R1 step 4 passed: Escape stopped `sleep 30` in less than 10 seconds. | Pass |
| B16 | R1 step 4 passed: New gave an empty transcript. | Pass |
| B17 | R1 step 2 passed: user, agent, the `bash` tool row (done), and text. The thinking, error, and notice rows are in `view/tools/chat.rs` lines 284, 309, and 256. | Pass |
| B18 | R1 step 2 passed: the tool row showed running, then done. | Pass |
| B19 | `chat_scroll_follows_bottom` passed, and it has a red. The mouse wheel arm is in `app/tools/mod.rs`, `ToolKind::Chat` of the scroll function. | Pass |
| B20 | `chat_empty_states` passed. The hint text is in `view/tools/chat.rs` line 337. | Pass |
| B21, B22 | `chat_dialog_answers` passed, and it has a red. | Pass |
| B23 | R1 step 5 passed: a real guard question with three buttons, and Deny. | Pass |
| B24 | `chat_send` answers a text dialog (`app/tools/chat.rs` line 568). The bar shows "Type the answer and press Enter." (`view/tools/chat.rs` line 432). The spec accepts this evidence. | Pass |
| B25 | R1 step 5 passed: Escape cancelled a real guard question. | Pass |
| B26 | `chat_close_keeps_state` passed, and it has a red. | Pass |
| B27 | `chat_stops_on_folder_change` passed, and it has a red. | Pass |
| B28 | `chat_window_close_stops_pi` passed, and it has a red. R1 step 6 passed. | Pass |
| B29 | Each `App` has its own `ToolsState` and `ChatState`. The spec accepts this. | Pass |
| B30 | `chat_composer_keys` passed, and it has a red for `SetComposerText`. | Pass |
| B31 | `chat_mention_start` passed, and it has a red. | Pass |
| B32 | `chat_mention_sources` passed, and it has a red. `short.rs` has a tab in two panes, and the rows show it one time, after the projects. | Pass |
| B33 | `chat_mention_sources` passed: names and kinds. The path in dim text is in `view/tools/chat.rs` line 541. | Pass |
| B34 | `chat_mention_filter_and_selection` passed: `btn`, case, the empty query, and the limit of 50. | Pass |
| B35 | `chat_mention_filter_and_selection` and `chat_mention_keys` passed, and both have a red. | Pass |
| B36 | `chat_mention_insert` and `chat_mention_keys` passed, and both have a red. A row click calls `chat_insert_mention` (line 873). | Pass |
| B37 | `chat_mention_references` passed, and it has a red. | Pass |
| B38 | `chat_mention_keys` and `chat_mention_start` passed. `chat_tick` (line 830) closes the list when the composer loses the focus. | Pass |
| B39 | `chat_mention_keys` passed: the first Enter. R1 step 3 passed: the second Enter sent. | Pass |
| B40 | `chat_mention_sources` passed: `Cargo.toml` shows the next time the list opens. | Pass |
| B41 | `chat_mention_insert` passed. R1 step 3 passed: the sent text equals the composer text, and pi read the word from `notes.md`. | Pass |
| B42 | `chat_empty_states` passed: the list is above the composer and inside the panel. | Pass |
| B43 | `--lib tools` (14) and `--lib problems` (9) passed. | Pass |
| B44 | `--lib design` (35) and `meru-design` (10) passed. | Pass |
| B45 | `chat_does_not_start_without_proxy` passed, and it has a red. | Pass |

### Documents

`docs/reports/sprint-002-agent-chat-mentions.md` and `docs/test-reports/sprint-002-agent-chat-mentions.md` exist. Both have the frontmatter of `AGENTS.md`. The agent searched the text outside code blocks and code spans for em-dashes, bold text, semicolons, contractions, "has been", ", making", and the words "should", "may", "might", "could", and "would". The only hit is a sentence that names these words as search terms.

### Failures

None.

### Notes

- The live check L1 did not run in this round. The orchestrator does it after the verify step.
- The `target` folder was 12.04 GiB after the checks. Size rule 3 applies, so the verify agent deleted `target/debug/incremental` and `target/release/incremental`. After that, the folder was 9.87 GiB.

## Close

Date: 2026-12-23. The close agent deleted `target/debug/incremental` and `target/release/incremental`. After that, `du -sh target` gave 9.9G. This is less than 10 GB, so the agent did not run `cargo clean`. The sprint status is `verified`, because the live check L1 did not run yet. The orchestrator does L1 and then sets the status to `done`.

## Revision 1

Date: 2026-12-23. The live check L1 of the first run failed, and the user changed the spec (spec revision 1). Work started at commit `cdc1304`. The `target` folder was 985M at the start.

The revision changes these behavior items:

- B8b (new): a model picker in the footer of the chat panel.
- B32, B33, B34, B39, B40: the mention list searches all the files of the project with the file index of Quick Open. It also lists folders.

### Plan

1. Mentions: open the list from the file index of Quick Open (`overlays.picker.index`). Add the Folder rows. Show "Indexing files…" while the index builds, and update the rows when it is ready.
2. Model picker: a button in the footer, a list of the models of pi with a query field, `set_model` on a click, and `provider` and `model` saved in `pi-chat.json`.
3. Tests: `chat_mention_finds_project_files` and `chat_model_picker`. Update `chat_mention_sources`, `chat_mention_keys`, and R1 (step 1b and step 3).
4. Run the checks for `winc-app`, `meru-design`, `pi_chat_core`, and `winc-i18n`.

### Log (revision 1)

The implementation agent of this run found the code changes of an earlier run of this step in the worktree. The housekeeping record named only `SPRINTS.md`, but `git status` also showed five changed files in `crates/winc-app`. The agent read those changes, compared them with the spec, and kept them. Then it did the work below.

1. Mentions. `App::chat_refresh_mention` makes the rows for each query from the file index of Quick Open (`overlays.picker.index`). It calls `prepare_index` first, so the index builds if it is not there. For a query that is not empty, the pure function `index_mentions` gives the rows in this order:
   - The matching open files (`FileIndex::search_among`).
   - The open files outside the workspace.
   - The other files and the folders (`FileIndex::search_with_opened`).
   - The projects.

   The pure function `index_folders` gives the folders that hold at least one file of the index. Meru passes these folders to `search_with_opened` as extra paths, so that the Quick Open score also ranks the folders. `UserEvent::Indexed` now also calls `App::chat_index_changed`, which makes the rows again and keeps the query (B40).
2. Model picker. A button in the footer opens a list with a query field at the top (`ToolFocus::ChatModelQuery`). The pure function `model_rows` gives the rows. `App::chat_set_model` saves `provider` and `model` with `save_model`, which keeps the other fields, and calls `PiChat::set_model`.
3. The agent ran `rustfmt --edition 2024` on `app/snapshot/chat.rs` and `app/tools/chat.rs`. These two files are new in this sprint, and the earlier run left 6 and 4 `Diff in` lines in them.
4. The real pi test R1 failed at step 4: "timed out: the new session keeps the test model". The earlier code sent `set_model` right after `new_session`. The agent ran `pi --mode rpc` by hand with these two commands and saw the cause. Pi answers `set_model` before `new_session` is complete. Then the new session goes back to the default model of pi. So `chat_new` now keeps the model of the old session in `ChatState::pending_model`. When pi reports the new session (`ChatUpdate::SessionChanged` with a new session ID), `chat_session_changed` sends `set_model`. After this fix, R1 passed all steps.
5. Spec change for B34. The spec said that `search_with_opened` ranks open files above other files with the same score. The Quick Open search does not do this: for the same score, the shorter path comes first. So the chat list puts the matching open files in a group of their own, before the other files. L1 step 5 needs this: the query `App` must give the open `ui/src/App.svelte` as the first row. The agent changed B34 to say this.
6. Other spec changes: the row for `chat_mention_sources` now gives the order of B34 (open files, then projects). Technical items 2 and 5 now name the model picker state, `index_folders`, `index_mentions`, `chat_index_changed`, and `ToolFocus::ChatModelQuery`. The follow-up list no longer has the model picker.
7. The test `external_definition_uses_only_its_source_until_the_project_is_started` in `app/snapshot/lsp.rs` failed one time in a full `--lib` run, at a time-out of a test language server. It passed three times alone and in the next full run. The chat code does not touch it.

## After Implementation (revision 1)

### Files changed

| File | Change |
| --- | --- |
| `crates/winc-app/src/app/tools/chat.rs` | Mention rows from the file index, Folder rows, the model picker state and logic, `save_model`, the model after New. |
| `crates/winc-app/src/app/tools/mod.rs` | `ToolFocus::ChatModelQuery`, `ToolHit::ChatModel`, `ChatModelRow`, `ChatModelQuery`, and their match arms. |
| `crates/winc-app/src/view/tools/chat.rs` | The model button and the model picker. The "Indexing files…" row and the text "No file or folder matches." |
| `crates/winc-app/src/app/lifecycle/events.rs` | `UserEvent::Indexed` also calls `chat_index_changed`. |
| `crates/winc-app/src/app/snapshot/chat.rs` | New tests `chat_mention_finds_project_files` and `chat_model_picker`. Changes to `chat_mention_sources` and R1 (step 1b, step 3 with no open tab, and the model after New). |
| `docs/specs/sprint-002-agent-chat-mentions/spec.md` | B34 and the test and technical text, as the log says. |
| `docs/reports/sprint-002-agent-chat-mentions.md` | This section, the log, and the user guide. |
| `docs/design-program/SPRINTS.md` | Status and target size (from housekeeping). |

### Changes and the behavior items that they address

| Change | Items | Expected outcome |
| --- | --- | --- |
| `index_mentions` and `chat_refresh_mention` with the Quick Open index | B32, B34 | `@packa` finds `package.json` with no open tab. Ignored files (`.gitignore`) are not in the list. |
| `index_folders` and `MentionKind::Folder` | B32, B33, B37 | `@lib` gives the Folder row `src/lib/`, and the reference ends with `/`. |
| Open files first, then projects, for an empty query | B34 | The open files show at the top when the list opens. |
| The matching open files as a first group | B34 | An open file is the first row when it matches the query. |
| "Indexing files…" and `chat_index_changed` | B40 | While the index builds, the open files and the projects show. The rows update when the index is ready, and the query stays. |
| "No file or folder matches." | B39 | The new text shows when no row matches. |
| Model button, picker, query field, keys | B8b | The user selects a model from the list of pi, filters it, and sees a check mark on the active model. |
| `chat_set_model` and `save_model` | B8b | Pi uses the model at once, and `pi-chat.json` keeps it for the next start, with the other fields. |
| `pending_model` and `chat_session_changed` | B8b, B16 | New keeps the selected model. |

### Checks

Each Rust command ran with `~/.cargo/bin` in the `PATH`.

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | 21 passed, 1 ignored (`chat_real_pi`). |
| `MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture` | 1 passed in 24.4 s, steps 1, 1b, and 2 to 7. Before the fix of log item 4, it failed at step 4. `pgrep -fl "pi --mode rpc"` found no process after the test. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | 9 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 621 passed, 14 ignored. One earlier run had the LSP time-out of log item 7. |
| `nice -n 10 cargo test -j 2 -p meru-design` | 10 passed. |
| `nice -n 10 cargo test -j 2 -p pi_chat_core` | 22 passed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass, no warnings. |
| `rustfmt --edition 2024 --check` | `app/tools/mod.rs` 21 `Diff in` lines, the same as at `HEAD` (worktree at `6ed40d9`). The other four changed Rust files have 0. |

`crates/winc-i18n` and `crates/pi_chat_core` did not change in this revision.

### Evaluation

The revision delivers B8b and the new B32 to B34, B39, and B40. Each item has a test with real files and the real `FileIndex`, and R1 proves B8b with the real pi and a real model. B34 changed in one point, as log item 5 says. The live check L1 did not run in this step. The orchestrator does it after the verify step. Two risks stay. The chat list and Quick Open share one `FileIndex`, so a chat query replaces the extra paths that the last Quick Open search kept. Each Quick Open search sets them again, so the effect is only on the cache. A very large project has many folders, and Meru checks each folder at each change of the query.

## Verification record (round 1)

Date: 2026-12-23. This record is for round 1 after spec revision 1. Base commit: `cdc1304`. `HEAD` is `6ed40d9`, which adds only backlog documents. The changes of revision 1 are not committed. A new verify agent ran every check again in this round. It did not use the results of the earlier agents.

### Result

Round 1 of revision 1 passes. Each behavior item has fresh evidence, and each new test failed without its fix and passed with it.

### Scope

The verify agent read `git status --short` and `git diff`. The code changes are in five files of `crates/winc-app`: `app/tools/chat.rs`, `app/tools/mod.rs`, `app/snapshot/chat.rs`, `view/tools/chat.rs`, and one arm in `app/lifecycle/events.rs`. The other changes are the spec, `SPRINTS.md`, and the two sprint reports. All code changes are agent chat code, so they are in the program scope. `engine/`, `crates/meru-design`, `crates/pi_chat_core`, `src/app/design.rs`, and `src/view/design/` did not change.

The code changes match the items of revision 1:

- B8b: `model_rows`, `save_model`, `chat_set_model`, `chat_toggle_model_picker`, `on_key_chat_model`, `pending_model` with `chat_session_changed`, the model button, and `draw_model_picker`.
- B32 to B34: `index_folders`, `index_mentions`, `MentionKind::Folder`, and `chat_refresh_mention` with `overlays.picker.index`.
- B39: the text "No file or folder matches." (`view/tools/chat.rs` line 527).
- B40: the row "Indexing files…" (`view/tools/chat.rs` line 525) and `chat_index_changed`, called from `UserEvent::Indexed` (`app/lifecycle/events.rs` line 823).

The implementation agent changed the text of B34 in the spec. The report gives the reason in log item 5 of revision 1. The Quick Open search does not rank open files first, so the chat list puts them in a group of their own. The program process allows this change with a reason in the report.

### Commands

Each Rust command ran with `~/.cargo/bin` in the `PATH`.

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib chat` | Exit 0. 21 passed, 1 ignored (`chat_real_pi`). |
| `MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture` | Exit 0. 1 passed in 25.6 s. The output shows steps 1, 1b, and 2 to 7. After the test, `pgrep -fl "pi --mode rpc"` found no process. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | Exit 0. 35 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib tools` | Exit 0. 14 passed. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib problems` | Exit 0. 9 passed. |
| `nice -n 10 cargo test -j 2 -p meru-design` | Exit 0. 10 passed. |
| `nice -n 10 cargo test -j 2 -p winc-i18n` | Exit 0. 2 passed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Exit 0. No warnings. Before this run, the agent touched `crates/winc-app/src/lib.rs`, so that Clippy read `winc-app` again. |

The output of R1 step 1b was: "83 models, the model was Some("atomic/mradermacher/DeepSeek-V4-Pro-Qwen3_5-9B-UNCENSORED-heretic_Q2_K"), now anthropic/claude-opus-5-5". So pi started with its own default model, and the model picker changed it.

### Format counts

The agent made the worktree `/tmp/meru-fmt-base` at `cdc1304` with `git worktree add`. It ran `rustfmt --edition 2024 --check` on the same paths there and in the working tree, and counted the lines that start with `Diff in`. Then it removed the worktree with `git worktree remove`.

| File | `cdc1304` | Now |
| --- | --- | --- |
| `crates/winc-app/src/app/lifecycle/events.rs` | 0 | 0 |
| `crates/winc-app/src/app/snapshot/chat.rs` | 0 | 0 |
| `crates/winc-app/src/app/tools/chat.rs` | 0 | 0 |
| `crates/winc-app/src/app/tools/mod.rs` | 21 | 21 |
| `crates/winc-app/src/view/tools/chat.rs` | 0 | 0 |
| Total | 21 | 21 |

Revision 1 adds no new `.rs` file.

### Red-green checks

For each new or changed test, the agent changed only the code of the fix and kept the test. It ran the test, put back the code from a copy, and ran the test again. The command for each run was `nice -n 10 cargo test -j 2 -p winc-app --lib <test>`.

| Test | Change to the code | Without the fix | With the fix |
| --- | --- | --- | --- |
| `chat_mention_finds_project_files` | `chat_refresh_mention` does not use the file index (`if true \|\| indexing ...`). | Fail (exit 101): `@packa` gave no rows, "index out of bounds" at `snapshot/chat.rs` line 363. | Pass |
| `chat_model_picker` | Remove the favorites-first sort in `model_rows`. | Fail (exit 101): `openai / gpt-c` was not first. | Pass |
| `chat_model_picker` | `chat_set_model` does not call `save_model`. | Fail (exit 101): `provider` was `Null`, not `"openai"`. | Pass |
| `chat_mention_sources` | `mention_items` puts the projects before the open files (the old order). | Fail (exit 101): the projects came first. | Pass |

After the restore, `nice -n 10 cargo test -j 2 -p winc-app --lib chat` gave exit 0 with 21 passed. The output of `git diff -- crates` was the same as in the scope step (`diff` gave no difference).

One event in this step needs a record. When the agent made its copy of `app/tools/chat.rs` for the first test, the file already had the change `if true || indexing`. The agent did not make that change, and the change was not there at the scope step. Another process changed the file in that time. The first green run then failed. The agent removed the change, made sure that `git diff -- crates` was the same as at the scope step, waited 60 seconds, and made sure again. Then it ran the red-green test for `chat_mention_finds_project_files` again from a clean copy: fail without the fix, pass with it. The R1 run and all other commands in this record ran after this repair.

R1 is a real pi test that costs model tokens. The agent ran it one time with the fix (pass). It did not run it without the fix.

### Checklist

| Item | Evidence | Result |
| --- | --- | --- |
| B1 | `chat_tool_toggles_from_action_status_and_tab` passed. | Pass |
| B2 | `chat_tool_focus_move_and_pin` passed. | Pass |
| B3 | `chat_tool_focus_move_and_pin` passed: Design mode keeps the tab and its state. | Pass |
| B4 | `chat_does_not_start_without_proxy` passed. R1 step 1 passed. | Pass |
| B5 | `chat_stops_on_folder_change` and `chat_mention_references` passed. | Pass |
| B6 | `ensure_chat` reads the environment with `spawn_blocking` (`app/tools/chat.rs` line 727). R1 step 1 passed. | Pass |
| B7 | `chat_composer_keys` passed: Enter does not send without a ready pi. R1 step 1 passed: "Starting pi…", then "Ready". | Pass |
| B8 | `chat_settings_path_uses_env_override` passed. | Pass |
| B8a | `chat_access_mode_picker` passed. R1 step 5 passed. | Pass |
| B8b | `chat_model_picker` passed: favorites first, a check mark on the active model, the query filter, Escape, and a save that keeps the other fields. It has two reds. R1 step 1b passed: 83 real models, `set_model` without a restart, and `provider` and `model` in the settings file. R1 step 4 passed: New keeps the model. The model button shows in every state of a local folder (`view/tools/chat.rs` lines 123 to 137), and errors show in the transcript as B17 says. | Pass |
| B9, B10 | `chat_place_for_roots` and `chat_empty_states` passed. | Pass |
| B11 | R1 step 7 passed: the stop reason and Restart. | Pass |
| B12 | R1 steps 2 and 3 passed. | Pass |
| B13 | `chat_composer_keys` passed. | Pass |
| B14, B15, B16 | R1 step 4 passed: a queued message, Escape stops `sleep 30`, and New gives an empty transcript. | Pass |
| B17, B18 | R1 step 2 passed: user row, agent row, `bash` tool row with status `Done`, and the text "FINISHED". | Pass |
| B19 | `chat_scroll_follows_bottom` passed. | Pass |
| B20 | `chat_empty_states` passed. | Pass |
| B21, B22 | `chat_dialog_answers` passed. | Pass |
| B23 | R1 step 5 passed: a real guard question, answered with Deny. | Pass |
| B24 | `chat_send` answers a text dialog (`app/tools/chat.rs` line 803). The bar shows "Type the answer and press Enter." (`view/tools/chat.rs` line 452). | Pass |
| B25 | R1 step 5 passed: Escape cancelled a real guard question. | Pass |
| B26 | `chat_close_keeps_state` passed. | Pass |
| B27 | `chat_stops_on_folder_change` passed. | Pass |
| B28 | `chat_window_close_stops_pi` passed. R1 step 6 passed, and `pgrep` found no pi process after R1. | Pass |
| B29 | Each `App` has its own `ChatState`. The spec accepts this. | Pass |
| B30 | `chat_composer_keys` passed. | Pass |
| B31 | `chat_mention_start` passed. | Pass |
| B32 | `chat_mention_finds_project_files` passed: `package.json` with no open tab, `src/lib/` as a Folder row, and no `dist/` file. It has a red. `chat_mention_sources` passed: open files from two panes, one row for `short.rs`, and the projects. R1 step 3 passed: `@not` found `notes.md` with no open tab. | Pass |
| B33 | `chat_mention_finds_project_files` and `chat_mention_sources` passed: names and kinds "File", "Folder", and "Project". The path shows in dim text (`view/tools/chat.rs` line 564). | Pass |
| B34 | `chat_mention_finds_project_files` passed: `@packa` and `@PACKA` give `package.json` first, an empty query gives the open file and then the project, and `@s` gives the open file first. `chat_mention_sources` passed with its red. The limits are `MENTION_LIMIT = 50` and `MENTION_VISIBLE = 8` (`app/tools/chat.rs` lines 29 and 31). | Pass |
| B35 | `chat_mention_filter_and_selection` and `chat_mention_keys` passed. | Pass |
| B36 | `chat_mention_insert` and `chat_mention_keys` passed. `chat_mention_finds_project_files` passed: a Folder row gives `@src/lib/ `. | Pass |
| B37 | `chat_mention_references` passed. | Pass |
| B38 | `chat_mention_keys` and `chat_mention_start` passed. | Pass |
| B39 | `chat_mention_keys` passed: with no match, Enter closes the list and keeps the text. R1 step 3 passed: the second Enter sent. The text is "No file or folder matches." (`view/tools/chat.rs` line 527). | Pass |
| B40 | `chat_mention_finds_project_files` passed: with a new real index that builds in the background, the list shows `indexing`, and the agent drew the "Indexing files…" frame. When the index was ready, the query `packa` stayed and `package.json` was the first row. It has a red. | Pass |
| B41 | `chat_mention_insert` passed. R1 step 3 passed: the sent text has `@notes.md` and not the word of the file, and pi named that word. | Pass |
| B42 | `chat_empty_states` passed: the list is above the composer and inside the panel. | Pass |
| B43 | `--lib tools` (14) and `--lib problems` (9) passed. | Pass |
| B44 | `--lib design` (35) and `meru-design` (10) passed. | Pass |
| B45 | `chat_does_not_start_without_proxy` passed. | Pass |

### Documents

`docs/reports/sprint-002-agent-chat-mentions.md` and `docs/test-reports/sprint-002-agent-chat-mentions.md` exist. Both have the frontmatter of `AGENTS.md`. The agent searched the text outside code blocks and code spans for em-dashes, bold text, semicolons, contractions, "has been", ", making", and the words "should", "may", "might", "could", and "would". The em-dashes that it found are in code blocks with the output of the engine tests. The other hits are sentences that name these words as search terms.

### Failures

None.

### Notes

- The live check L1 did not run in this round. The orchestrator does it after the verify step.
- The `target` folder was 7.1 GB at the end of this round. This is less than 8 GB, so no size rule applies.

## Close (revision 1)

Date: 2026-12-23. The `target` folder was 7.1G before the close. The spec has a live check, so the close agent deleted only `target/debug/incremental`. The orchestrator needs the debug build for L1, and it deletes `target/debug` after L1. After the delete, `du -sh target` gave 4.3G. This is less than 8 GB, so no other size rule applies.

The sprint status is `verified`, because the live check L1 of revision 1 did not run yet. The orchestrator does L1 and then sets the status to `done`.

The follow-ups C-05, C-06, and C-07 are in `BACKLOG.md`. The close agent added C-08 for the first two of these risks from the evaluation of revision 1:

- The chat list and Quick Open share one `FileIndex`. A chat query replaces the extra paths that the last Quick Open search kept. Each Quick Open search sets them again, so the effect is only on the cache.
- In a very large project, Meru checks each folder at each change of the query.
- No test opens a "text" dialog (B24) or two windows (B29).
