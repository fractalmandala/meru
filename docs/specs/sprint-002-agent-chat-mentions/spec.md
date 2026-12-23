---
title: Agent chat with @ mentions
type: spec
sprint: "002"
backlog: C-01
status: verified
revision: 1
created: 2026-12-23
updated: 2026-12-23
---

# Agent chat with @ mentions

All code references are pinned to commit `00563ec`. References to `pi_chat_core` give the file and the line in its source, `/Users/amrit/fractaldesign/modules/pi-chat/crates/pi_chat_core`. This sprint moves that crate into Meru at `crates/pi_chat_core`.

## Product

### Summary

Meru gets an "Agent" tab in its side panel. The tab runs the pi coding agent in the open folder through `pi_chat_core`. The user types a message, and the agent answers in a live transcript. In the message box, `@` opens a filtered list of the open files and projects. The selected item goes into the message as a path reference.

### Terms

- Pi: the pi coding agent (`pi --mode rpc`), started as a child process.
- Chat panel: the "Agent" tab in the dock panel system of Meru, with the OKLCH Lab, Hungnotes, Fractalstyler, and Problems tools.
- Chat folder: the folder that pi works in. It is the open folder (the root folder) of the window.
- Composer: the message box at the bottom of the chat panel.
- Transcript: the list of messages, agent answers, tool calls, and notices above the composer.
- Dialog: a question from pi that needs an answer, for example "Allow `bash`?".
- Open file: a document of the window that has a local file path. A document in any pane counts. Untitled documents, terminal tabs, and diff tabs do not count.
- Project: a folder of the workspace. The projects are the open folder and each attached folder ("Add to this project").
- Mention list: the filtered list that `@` opens in the composer.
- Query: the text between the `@` and the caret.
- Reference: the text that the mention list puts into the message: `@` and a path.

### Behavior

Open and close the chat panel:

1. B1. The chat panel is a built-in tool with the name "Agent". The user opens and closes it in three ways: the Agent button in the status bar, the command palette action "Toggle Agent Chat", and the panel tab strip. The panel opens in the right dock by default. The action has no default shortcut. The user can bind one in the shortcut settings.
2. B2. When the chat panel shows, the composer gets the keyboard focus. The user can move the tab to the bottom dock, pin it, and close it, as with the other tools. A pinned Agent tab is open again after a restart of Meru.
3. B3. The chat panel works in Code mode and in Design mode. A change between the two modes does not change the chat.

Start pi:

4. B4. Meru starts pi the first time that the chat panel shows in a window that has a local open folder. Meru does not start pi before that, and not at app start.
5. B5. The chat folder is the open folder. Attached folders are not the chat folder. The agent can still read them through their paths.
6. B6. Meru reads the login-shell environment for pi on a background thread. The interface does not stop during this read or during the start of pi.
7. B7. While pi starts, the header shows "Starting pi…". The user can type in the composer, but Enter does not send. The text stays in the composer.
8. B8. Meru reads the pi chat configuration from the file `pi-chat.json` in the Meru configuration folder (the folder of `config.json`). If the environment variable `MERU_PI_CHAT_SETTINGS` has a path, Meru reads that file instead. If the file is not there, Meru uses the defaults of `PiChatSettings`. Meru writes only the `access_mode` field of this file (B8a), and keeps the other fields as they are. Pi keeps its sessions, models, and keys in its own folder (`~/.pi/agent`), as the pi CLI does.

   Decision (user, 2026-12-23): The chat offers the three access modes of `pi_chat_core`, and "Full access" is the default.

   B8a. The chat panel has an access mode picker. The picker shows three rows, each with an icon, a name, and a description:
   - "Supervised": "Ask before commands and file changes".
   - "Auto-accept edits": "Auto-approve edits, ask before other actions".
   - "Full access": "Allow commands and edits without prompts".

   A check mark shows the active mode. The default is "Full access". When the user selects a row, the new mode applies from the next tool call, without a pi restart. The guard extension reads the mode before each tool call. Meru saves the selected mode in `access_mode` of `pi-chat.json`, and the next start of Meru uses it.

   B8b. Revision 1 (user decision after the live check, 2026-12-23). The chat panel has a model picker in the footer, next to the access mode picker. The button shows the model of the session, for example "claude-opus-5-5 ▾". A click opens a list of the models that pi reports (`get_available_models`), as "provider / model". The favorite models of `pi-chat.json` come first, and a check mark shows the active model. A query field at the top of the list filters it. When the user selects a model, Meru tells pi at once (`set_model`), without a restart, and saves `provider` and `model` in `pi-chat.json`. The next start of pi uses that model. If pi has no model or cannot reach its model, the transcript shows the error, as in B17. The model button stays usable, so the user can select another model.

9. B9. If the window has no open folder, the chat panel shows "Open a folder to chat with the agent." There is no composer and no pi process. When the user opens a folder while the chat panel shows, Meru starts pi (B4).
10. B10. If the open folder is on a remote host, the chat panel shows "Agent chat works only with local folders." Meru does not start pi.
11. B11. If pi cannot start, or if pi stops, the header shows "Stopped". A bar above the composer shows the reason (the first lines of it) and a Restart button. An example reason is "could not find `pi`". Restart starts a new pi in the chat folder. If the old chat had a saved session, the new pi opens that session again.

Send messages:

12. B12. Enter sends the composer text when two conditions are true. The text has a character that is not white space. Pi can accept a message: the status is "Ready" or "Working…", and no dialog is open. Meru sends the text as typed. The composer becomes empty, and the message shows at the end of the transcript.
13. B13. Shift+Enter puts a new line in the composer. The composer is about five lines high. Longer text scrolls inside the composer.
14. B14. While the agent works, Enter sends the message as a "steer" or as a "follow-up". The `enter_while_running` setting selects which (default: steer). Alt+Enter uses the other one.
15. B15. While the agent works, the header shows a Stop button. A click on Stop, or Escape in the composer, stops the agent. Escape first closes an open mention list (B38) or cancels an open dialog (B25).
16. B16. When the status is "Ready", the header shows a New button. New starts a new pi session in the same chat folder, and the transcript becomes empty.

The transcript:

17. B17. The transcript shows the entries in order:
    - A user message has the label "You" and its text.
    - An agent answer has the label "Agent". Its text shows as plain text, wrapped to the panel width. Markdown shows as its source text.
    - A thinking block shows as one dim line, "Thinking…".
    - A tool call shows as one line: the tool name, a short summary (the command or the path), and its status (running, done, or failed).
    - An error of an agent answer shows in the error color.
    - A notice (for example a retry) shows as one line in the color of its kind (information, warning, or error).
18. B18. The agent answer streams. The transcript changes as pi sends text, with no action from the user.
19. B19. If the transcript shows its last line when new content comes, it scrolls to keep the last line in view. If the user scrolled up, the transcript stays at that position. The mouse wheel scrolls the transcript.
20. B20. An empty transcript shows "Ask the agent about this project. Type @ to mention an open file or project."

Dialogs from pi:

21. B21. When pi asks a question, a dialog bar shows above the composer. The bar shows the title and the message of the question.
22. B22. For a "select" question, the bar shows one button for each option. For a "confirm" question, it shows Yes and No. A click on a button sends the answer, and the bar closes.
23. B23. For an access question from the guard extension, the bar shows the tool and the detail (the command or the path). It also shows the buttons "Allow once", "Always allow this tool", and "Deny".
24. B24. For a "text" question, the bar shows "Type the answer and press Enter." Enter sends the composer text as the answer, not as a message. The composer becomes empty.
25. B25. Escape in the composer cancels an open dialog. While a dialog is open, Enter does not send a message (except for B24).

Panel, folder, and window:

26. B26. When the user closes the Agent tab, pi continues to run, and the transcript stays. When the user opens the tab again, the same chat shows.
27. B27. When the open folder of the window changes to a different folder, Meru stops pi and clears the chat. If the chat panel shows, Meru starts a new pi in the new folder at once. If not, Meru starts it the next time the panel shows.
28. B28. When the window closes, Meru stops its pi process. No pi process stays after Meru quits.
29. B29. Each window has its own chat and its own pi process.
30. B30. If pi asks to put text in the composer, Meru replaces the composer text with that text.

Mentions:

31. B31. When the user types `@` at the start of the composer text, or after a space, a tab, or a new line, the mention list opens. An `@` after another character (for example in `a@b.com`) does not open the list.
32. B32. Revision 1 (user decision after the live check, 2026-12-23). The mention list searches the whole project, as Quick Open does. A list of open tabs only is not enough. The list has three kinds of rows:
    - File: each file of the project. The list uses the file index of Quick Open (`winc_editor::workspace::picker::FileIndex`, in `overlays.picker.index`). That index follows `.gitignore` and `files.exclude`. A file that is open in a tab is also in the list when the index does not have it. An example is a file with a path outside the project.
    - Folder: each folder that holds at least one file of the index.
    - Project: the open folder and the attached folders.
33. B33. Each row shows the name of the file or folder, the kind ("File", "Folder", or "Project"), and the path of the reference (B37) in dim text.
34. B34. The list filters by the query with the matching of Quick Open (`FileIndex::search_among` and `FileIndex::search_with_opened`). Upper case and lower case are the same. The open files that match come first, then the other files and the folders, then the projects. In each group, the best matches come first. Implementation note: the Quick Open search does not rank open files above other files. So the chat list puts the matching open files in a group of their own. With an empty query, the list shows the open files first (the tabs of the front pane first), then the projects. The list has at most 50 rows. It shows 8 rows, and the user can scroll the rest. For example, `@packa` finds `package.json` when no tab has it open.
35. B35. The first row is selected when the list opens and after each change of the query. Up and Down move the selection. The selection wraps from the last row to the first row, and from the first row to the last row.
36. B36. Enter or Tab puts the selected item into the message. A click on a row puts that item into the message. Meru replaces the `@` and the query with the reference and one space. The caret goes after the space, and the list closes.
37. B37. The reference has this form:
    - A file in the chat folder: `@` and the path relative to the chat folder, with `/` separators, for example `@src/lib/Button.svelte`.
    - A project folder in the chat folder: the same, with a `/` at the end, for example `@packages/ui/`. The chat folder itself is `@./`.
    - A file or folder outside the chat folder: `@` and the absolute path.
    - A path that contains white space goes between double quotes, for example `@"docs/my notes.md"`.
38. B38. The list closes and does not change the text in these cases:
    - The user presses Escape.
    - The query gets a white-space character.
    - The caret moves before the `@`, or the user deletes the `@`.
    - The composer loses the focus, or the user clicks outside the list.
39. B39. If no row matches, the list shows "No file or folder matches." Enter then closes the list and does not send. The next Enter sends the message (B12).

    Decision (proposed default, approved with the spec on 2026-12-23): close the list first, as written above, so that a mistyped query does not send a message.

40. B40. The list uses the index of Quick Open, so it has the same files as Quick Open at all times. Meru builds that index when a folder opens and updates it when files change. While the index builds, the list shows the open files and the projects, and one dim row "Indexing files…". The rows update when the index is ready, and the query stays.
41. B41. A reference is only text. The user can edit it or delete it as other text. Meru does not attach the content of the file. The agent reads the file from disk with its own tools. Unsaved changes in Meru are not in the file on disk, so the agent does not see them.
42. B42. The mention list works in every status of pi, also while pi starts or works. The list shows above the composer, inside the chat panel, with the width of the panel.

Behavior that must not change:

43. B43. The other tools (OKLCH Lab, Hungnotes, Fractalstyler, Problems) open, close, move, and pin as before. Their status-bar buttons work as before.
44. B44. Design mode works as before. The Design tests and the `meru-design` tests pass.
45. B45. A unit test never starts a real pi process. Meru starts pi only when the window has an event proxy, and the test windows (`App::for_test`) have none.

Decision (proposed default, approved with the spec on 2026-12-23): keep one sprint. The implementation agent builds B1 to B30 first and the mentions (B31 to B42) second. If the user wants two sprints, C-01a is B1 to B30 with B43 to B45, and C-01b is B31 to B42.

Decision (proposed default, approved with the spec on 2026-12-23): the folders of the workspace (the open folder and the attached folders), as B32 says. Another choice is to also list the Svelte projects that Design finds in the open folder (for example `fracta/ui`). That choice is not in this spec.

## Technicals

### Context

The dock tools are the right place for the chat panel. Meru already has four built-in dock tools, and each one follows the same pattern:

- `crates/winc-app/src/app/tools/mod.rs` has `ToolKind` (line 28), `ToolFocus` (line 127), `ToolHit` (line 164), and `ToolsState` (line 305). It also has the shared methods: `init_tool_state` (line 410), `show_tool_tab` (line 501), `close_tool_tab` (line 514), `tools_tick` (line 554), `tool_focused_field` (line 589), `tool_field_changed` (line 603), `tool_hit_at` (line 619), and `on_key_tool_key` (line 770).
- `crates/winc-app/src/view/tools/mod.rs` draws each shown tool in its dock content area (line 20 to 36). It has shared helpers: `draw_panel_subheader`, `draw_action_button`, `draw_code_area`, `draw_panel_scrollbar`, and `draw_row_highlight`.
- `view/tools/hungnotes.rs` is the nearest example. It has a header with buttons, a multi-line `TextField` body, and a scrolling list.
- The tool joins the dock through `AuxTab` (`app/workspace/aux_tabs.rs`, line 35). It is in the status bar through `StatusItem` (`app/status/status_bar.rs`) and `draw_tool_toggles` (`view/status.rs`, line 1061). It is in the command palette through `keymap/action.rs` and its `list.rs`, `title.rs`, `english.rs`, and `group.rs`. The command title is a Fluent string in `crates/winc-i18n/locales/*/commands.ftl`.
- Pinned tools are saved as string IDs (`ToolKind::id`) in `state.json`. A new tool does not need a change in `winc-config`.

Background work reaches the window through `UserEvent` (`crates/winc-app/src/app.rs`, line 161). The window-bound proxy is `App::link.proxy` (`app/lifecycle.rs`, line 189). It is `None` in tests. Design mode uses the same pattern: a callback that sends `UserEvent::Design(..)` (`app/design.rs`, line 1110 to 1118), and `handle_user_event` routes it (`app/lifecycle/events.rs`, line 999).

`pi_chat_core` gives the engine:

- `PiChat::start(StartOptions, Notify)` (`src/chat.rs`, line 68) returns at once. It starts pi on a background thread and calls `Notify` with `ChatUpdate::Changed`, `SetComposerText`, or `SessionChanged` after each change.
- `PiChat::read` gives the `ChatSession` under a lock. `ChatSession` (`src/session.rs`) gives `status()`, `entries()`, `tool(id)`, `dialog()`, `can_send()`, and `revision()`. `Entry`, `Block`, `ToolCall`, `UiDialog`, and `DialogKind` are at line 48 to 111.
- `send`, `abort`, `new_session`, `respond`, and `stop` are the commands (`src/chat.rs`, line 211 to 293).
- Mentions use the Quick Open file index: `winc_editor::workspace::picker::FileIndex` (`search_with_opened`, `search_among`, `matched`), held in `overlays.picker.index` and built by `index_folder` when a folder opens (revision 1). `attachments::fuzzy_filter` is not used for mentions.
- `launch::login_shell_env` (`src/launch.rs`, line 95) runs a login shell. It is slow, so it must not run on the interface thread.
- The start thread of `PiChat` keeps an `Arc<PiChat>` while pi runs. So the drop of the last `Arc` in Meru does not stop pi. Meru must call `PiChat::stop` itself.
- `pi_chat_core` depends only on `serde` and `serde_json` with the feature `preserve_order`. Meru builds `serde_json` without that feature today (`Cargo.lock`). With the new dependency, Cargo turns the feature on for every crate in the `winc-app` build. Then `serde_json::Map` keeps the insertion order and not the sorted order. In Meru, only the Design code and `meru-design` use `serde_json`.
- Pi in RPC mode does not expand `@file` in a prompt. The `@path` text reaches the model as text, and the agent reads the file with its tools. The pi-chat GPUI view (`crates/pi_chat_gpui/src/chat_view.rs`, line 941) uses the same idea.

### Proposed changes

Dependency:

1. Move the crate `pi_chat_core` into Meru at `crates/pi_chat_core`, with its source, its tests, and its embedded extensions. From then on, it is Meru code. The workspace member list `crates/*` includes it. In the workspace `Cargo.toml`, add `pi_chat_core = { path = "crates/pi_chat_core" }` to `[workspace.dependencies]`. In `crates/winc-app/Cargo.toml`, add `pi_chat_core.workspace = true`. `Cargo.lock` changes. Add a line to `NOTICE` that says where the crate came from and that it has the MIT license. Do not change any file in the pi-chat module folder.

New files:

2. `crates/winc-app/src/app/tools/chat.rs`. It holds the state and the logic:
   - `ChatState` with these fields: `chat: Option<Arc<PiChat>>`, `folder: Option<PathBuf>` (the chat folder of `chat`), `env: Option<Vec<(String, String)>>`, `env_pending: bool`, `composer: TextField` (made with `TextField::multiline()`), `scroll`, `max_scroll`, `at_bottom: bool`, `mention: Option<MentionState>`, and `last_session: Option<PathBuf>` for Restart (B11).
   - `impl Drop for ChatState` calls `PiChat::stop` (B28).
   - `ChatEvent { Update(ChatUpdate), EnvReady(Vec<(String, String)>) }`, sent as the new `UserEvent::Chat(ChatEvent)`.
   - `fn chat_place(root: Option<&Path>) -> ChatPlace`, a pure function that gives `NoFolder`, `Remote`, or `Local(PathBuf)` (B9, B10). The view picks its message from it.
   - `App::ensure_chat(&mut self)`. It applies B4, B9, B10, B27, and B45. If there is no proxy, no local root, or the chat already runs in the root, it does nothing. If `env` is `None`, it sets `env_pending` and starts `login_shell_env` with `winc_editor::background::spawn_blocking`. The thread sends `ChatEvent::EnvReady` (B6). With an environment, it calls `PiChat::start` with the chat folder, the settings from `chat_settings_path()` (B8), and the state folder `<config dir>/pi-chat`. The `Notify` callback sends `UserEvent::Chat(ChatEvent::Update(..))`.
   - `chat_settings_path()`: `MERU_PI_CHAT_SETTINGS` if set, otherwise `winc_config::config_path()` with the file name `pi-chat.json`. The pure function `chat_settings_path_with(override, config)` holds the rule, so that a test can check it without a change to the process environment.
   - `App::chat_start(folder, notify)` holds the start itself. `ensure_chat` calls it with the `Notify` of the proxy. The real pi test R1 calls it with its own `Notify`, because a test window has no proxy.
   - `ChatState` also has `settings_path` and `state_dir`. When they are set, they replace `chat_settings_path()` and `<config dir>/pi-chat`. Only tests set them. In Rust 2024, a change to an environment variable is `unsafe`, and the workspace denies unsafe code. So a test cannot set `MERU_PI_CHAT_SETTINGS`.
   - `ChatState` also has `access_mode` and `access_open` for the access mode picker (B8a). `App::chat_set_access_mode` writes `access_mode` to the configuration file, and keeps the other fields. Then it calls `PiChat::apply_settings`, or `modes::write_agent_state` when pi does not run.
   - Revision 1: `ChatState` also has `model_open`, `model_query` (a `TextField`), `model_selected`, `favorites`, and `settings_model` for the model picker (B8b). The pure function `model_rows(models, favorites, active, query)` gives the rows. `App::chat_set_model` writes `provider` and `model` to the configuration file, keeps the other fields, and calls `PiChat::set_model`. Opening the picker calls `PiChat::refresh_models`. New (B16) selects the model of the old session again in the new session.
   - Revision 1: the mention rows come from `overlays.picker.index`. The pure functions `index_folders(index, projects)` and `index_mentions(index, folder, query, projects, files, folders)` give the Folder rows and the rows for a query. `App::chat_index_changed` makes the rows again when the index changes (`UserEvent::Indexed`), and keeps the query.
   - `App::handle_chat_event`. `EnvReady` stores the environment and calls `ensure_chat`. `Update(SetComposerText)` replaces the composer text (B30). Each update calls `request_redraw`.
   - `App::chat_send(behavior)`, `chat_stop`, `chat_new`, `chat_restart`, and `chat_answer(UiResponse)`. These hold the rules of B12, B14 to B16, B22 to B25, and B11.
   - `fn transcript_rows(session: &ChatSession) -> Vec<ChatRow>`. It is a pure function that turns the entries into rows (B17). The view wraps the rows. The live check L1 and the real pi test R1 show its output with real pi events.
   - The mention logic as pure functions, so that tests do not need a window:
     - `fn mention_start(text: &str, caret: usize) -> Option<usize>` gives the byte offset of the active `@` (B31, B38).
     - `fn mention_items(folder: &Path, projects: &[PathBuf], files: &[PathBuf]) -> Vec<MentionItem>` gives the rows of B32 and B33 with their reference text (B37).
     - `fn filter_mentions(items: &[MentionItem], query: &str) -> Vec<usize>` uses `fuzzy_filter` with a limit of 50 (B34).
     - `fn insert_mention(field: &mut TextField, at: usize, reference: &str)` does the replacement of B36.
   - `App::chat_mention_sources(&self) -> (Vec<PathBuf>, Vec<PathBuf>)` reads `editor.root()` and `extra_folders()`. For the files, it reads the tabs of the front pane (`editor.tabs()`) and then the tabs of each other pane (`editor.panes.others`). It skips `path == None`, `terminal`, `diff.is_some()`, and remote paths, and it removes repeats. A file in two panes is one document with a tab in each pane, so the walk meets it two times.
3. `crates/winc-app/src/view/tools/chat.rs`. It draws the header: the title "AGENT", the status label, and the New, Stop, or Restart button. It draws the transcript with wrapped text and a scroll bar. It also draws the stop banner (B11), the dialog bar (B21 to B24), the mention list (B42), and the composer with `draw_code_area`. It also draws the messages of B9, B10, and B20. It records hit areas in `app.hits.tools`.
4. `crates/winc-app/src/app/snapshot/chat.rs`, registered in `app/snapshot/mod.rs`. It holds the window-level tests (see Testing).

Edits in existing files (the wiring for one more tool):

5. `app/tools/mod.rs`: add `ToolKind::Chat` (ID `"chat"`, default dock right), `ToolFocus::ChatComposer` and `ToolFocus::ChatModelQuery` (revision 1), the `ToolHit` variants for the chat (header buttons, dialog buttons, mention rows, transcript, composer, and the model button, rows, and query field of revision 1), `chat_dock` and `chat` in `ToolsState`, and the chat arms in each `match`. `init_tool_state` calls `ensure_chat`. `on_key_tool_key` handles Enter, Shift+Enter, Alt+Enter, Tab, Up, Down, and Escape for `ChatComposer`, in the order of B15, B25, B35, and B38. `tool_field_changed` updates the mention state. `tools_tick` calls `ensure_chat` when the root changed (B27), as `design_draft_tick` does for Design.
6. `app.rs`: add `UserEvent::Chat(tools::chat::ChatEvent)`. `app/lifecycle/events.rs`: route it to `handle_chat_event`.
7. `app/workspace/aux_tabs.rs`, `app/workspace/aux_tabs/session.rs`, and `app/terminal/docks.rs`: add `AuxTab::Chat` in the same arms as `AuxTab::Hungnotes`.
7a. `app/lifecycle/closing.rs`: `close_window_now` calls `ChatState::reset`, which stops pi (B28). On macOS, a closed window is hidden and its `App` is not dropped, so `impl Drop for ChatState` alone does not stop pi. When Meru quits, pi also stops: pi exits when its standard input closes.
7b. `view/tools/mod.rs`: `CodeHighlight::Plain` for the composer, so that `draw_code_area` does not color Markdown in a message.
8. `app/status/status_bar.rs`, `app/hover.rs`, `view/status.rs`, `view/workspace/panel.rs`, `view/terminal/tabs.rs`, and `icons.rs`: the status-bar button, its tooltip, the tab title "Agent", and a speech-bubble icon `chat_tool`.
9. `keymap/action.rs`, `keymap/action/list.rs`, `title.rs`, `english.rs`, `group.rs`, and `app/input/actions.rs`: the action `ToggleChat` ("Toggle Agent Chat"), with no default key.
10. `crates/winc-i18n/locales/en-US/commands.ftl`, `zh-CN/commands.ftl`, and `zh-Hant/commands.ftl`: the key `cmd-toggle-chat`.

The other tools use English text in their panels, and the chat panel does the same. Only the command title goes through Fluent.

Decision (proposed default, approved with the spec on 2026-12-23): these edits are in scope because the chat cannot show without them. They add match arms and list entries only.

### Risks and mitigations

- The `preserve_order` feature of `serde_json` changes the order of keys in `serde_json::Map` for the Design code. The Design tests and the `meru-design` tests find a change in behavior. If a test fails because of the order, the implementation agent writes the cause in the report. Then it changes the Design code to sort the keys where the order matters.
- Pi runs with "Full access" by default (B8). The agent can change files that are open in Meru. Meru already reloads files that change on disk, and it asks when a buffer has unsaved changes.
- The pump thread of `PiChat` holds an `Arc`. If `ChatState` does not call `stop`, pi stays after the window closes. B28 has its own step in R1 and in the live check L1.
- `ChatUpdate::Changed` comes for each streamed text delta. Each event only asks for a redraw, and the event loop joins redraws into frames.

### Testing and validation

The unit tests are in the `tests` module of `app/tools/chat.rs` and in `app/snapshot/chat.rs`. Their test paths contain `chat`. Run them with `nice -n 10 cargo test -j 2 -p winc-app --lib chat`. This command follows the Design row of the checks table in the program README. The tests use `App::for_test`, which has no proxy, so no test starts pi (B45). A test that needs a running chat sets `ChatState` fields by hand. No test uses a mock, a fake provider, a fake process, or hand-written pi output (user decision, 2026-12-23). Each behavior that needs pi output uses the real pi integration test R1 below.

| Behavior | Test or check |
| --- | --- |
| B1 | Snapshot test `chat_tool_toggles_from_action_status_and_tab`: `Action::ToggleChat` shows and hides the tool. `StatusItem::Chat` does the same. `ToolKind::Chat.id()` is `"chat"`, and `from_id` returns it. The action is in the action list with the English title "Toggle Agent Chat" and no default key. |
| B2 | Snapshot test `chat_tool_focus_move_and_pin`: after `show_tool_tab(ToolKind::Chat)`, the focus is `Focus::Tool(ToolFocus::ChatComposer)`. `move_aux_tab` and `set_aux_tab_pinned` work, and `state.pinned_tools` contains `"chat"`. |
| B3 | In the same test: `set_app_mode(AppMode::Design)` keeps the tool shown and its state. |
| B4, B45 | Snapshot test `chat_does_not_start_without_proxy`: with a local root, the panel shows, `chat` stays `None`, and `env_pending` stays false. |
| B5, B37 | Unit test `chat_mention_references`: a file in the chat folder, a project in it, the chat folder itself (`@./`), a path outside it, and a path with a space. |
| B6, B7, B11, B12, B14, B15, B16, B18, B28 | Real pi integration test R1. Live check L1 in the real Meru window. |
| B27 | Snapshot test `chat_stops_on_folder_change`: opening another folder calls stop on the chat and clears it. Live check L1. |
| B8 | Unit test `chat_settings_path_uses_env_override`: `chat_settings_path_with` gives the override path when it is set. Without it, the file name is `pi-chat.json` next to `config_path()`. When `MERU_PI_CHAT_SETTINGS` is not set, `chat_settings_path()` gives that file. |
| B8a | Unit test `chat_access_mode_picker`: the picker rows have the three names and descriptions of B8a in that order. The default is Full access. Selecting "Supervised" writes `"mode": "supervised"` to `access.json` in the chat state folder and `"access_mode": "supervised"` to the settings file. Live check L1, step 7. |
| B8b (revision 1) | Unit test `chat_model_picker`: the rows come from a model list, favorites first, with a check mark on the active model. Selecting a row writes `provider` and `model` to the settings file and keeps the other fields. Real pi test R1 step 1b and live check L1 step 7. |
| B9, B10 | Unit test `chat_place_for_roots`: `None` gives `NoFolder`. A path from `winc_backend::virtual_path` gives `Remote`. A local temporary folder gives `Local`. |
| B9, B20 | Snapshot test `chat_empty_states`: draw a frame with no root and make sure that the hit areas contain no composer. Draw a frame with a local root and an empty transcript, and make sure that the composer hit area is there. |
| B13 | Snapshot test `chat_composer_keys`: Shift+Enter puts `\n` in the composer and does not call send. |
| B17 | Real pi integration test R1, step 2: the transcript rows that come from a real pi run have the kinds, texts, and statuses of B17. |
| B19 | Unit test `chat_scroll_follows_bottom`: with `at_bottom` true, a longer transcript sets `scroll` to `max_scroll`. With `at_bottom` false, `scroll` does not change. |
| B21 to B25 | Unit test `chat_dialog_answers`: for each `DialogKind`, the dialog buttons give the expected `UiResponse`. The test uses the pure function `dialog_buttons(&UiDialog)`. In step 5 of the real pi integration test R1, the test answers one real guard question with Deny. It cancels a second real guard question with Escape in the composer. A test cannot open a "text" dialog without a fake, because no bundled extension asks a text question. The Enter rule of B24 is in `App::chat_send`, and the verify step reads it there. |
| B28 | Snapshot test `chat_window_close_stops_pi` (macOS): closing the window stops the chat. Real pi integration test R1, step 6. |
| B26 | Snapshot test `chat_close_keeps_state`: `close_tool_tab(ToolKind::Chat)` keeps the composer text and the transcript state. |
| B29 | Each `App` owns its own `ChatState`. Live check L1 opens one window. Two-window behavior follows from one `ChatState` per `App`. |
| B30 | Snapshot test `chat_composer_keys`: `handle_chat_event(ChatEvent::Update(ChatUpdate::SetComposerText(..)))` replaces the text. |
| B31, B38 | Unit test `chat_mention_start`: `@` at the start, after a space, after a new line, and in `a@b` (no list). A query with a space, a caret before the `@`, and a deleted `@` close the list. |
| B32, B33, B34, B40 (revision 1) | Snapshot test `chat_mention_finds_project_files`: a real temporary folder with `package.json`, `src/lib/Button.svelte`, a `.gitignore` that ignores `dist/`, and `dist/out.js`. The index is built with the real `FileIndex`. With no file open, `@packa` gives `package.json` first, `@btn` gives `src/lib/Button.svelte`, `@lib` gives the folder `src/lib` as a Folder row, and no query gives `dist/out.js`. With `src/lib/Button.svelte` open, an empty query lists it first. While the index is not ready, the open files, the projects, and "Indexing files…" show. |
| B32, B33 (open tabs) | Snapshot test `chat_mention_sources`: a root with an attached folder, the files `a.txt` and `short.rs`, and one untitled document. A split puts `short.rs` in the front pane and in the other pane, and the test makes sure of this. The rows are exactly `short.rs` (front pane), `a.txt` (other pane), the root, and the attached folder, with "File" and "Project" (the order of B34 for an empty query). The untitled document is not there, and `short.rs` shows one time. |
| B34, B35 | Unit test `chat_mention_filter_and_selection`: the query `btn` matches `src/lib/Button.svelte` and not `README.md`. An empty query keeps the order. The limit is 50. Up from the first row selects the last row. |
| B36 | Unit test `chat_mention_insert`: `look at @sr` with the caret at the end becomes `look at @src/a.ts ` with the caret at the end. Snapshot test `chat_mention_keys`: Tab and Enter give the same result. |
| B35, B38 | Snapshot test `chat_mention_keys`: Up and Down wrap. Escape, a space, the caret before the `@`, and a click outside the list close the list. |
| B39 | Snapshot test `chat_mention_keys`: with no match, Enter closes the list and does not change the text. Real pi integration test R1, step 3: the second Enter sends. |
| B41 | Unit test in `chat_mention_insert`: the sent text equals the composer text. No file content is in it. |
| B42 | In `chat_empty_states`: with the mention list open, the list rectangle is above the composer and inside the panel. |
| B43 | The existing tests in `app/snapshot/problems.rs` and the other tool tests pass: `nice -n 10 cargo test -j 2 -p winc-app --lib tools` and `--lib problems`. |
| B44 | `nice -n 10 cargo test -j 2 -p winc-app --lib design` and `nice -n 10 cargo test -j 2 -p meru-design`. |
| All | `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings`. `nice -n 10 cargo test -j 2 -p winc-i18n` for the new Fluent key. `rustfmt --edition 2024 --check` on each changed Rust file: the count of `Diff in` lines is not larger than at the start of the sprint. New files have no `Diff in` lines. |

Real pi integration test R1. This test runs the real `pi` binary in RPC mode through the chat code of Meru. It uses the real pi configuration of the user (`~/.pi/agent`) and a real model. It costs model tokens, so it is marked `#[ignore]`, and the normal test commands do not run it. The test agent runs it on purpose with this command:

```bash
MERU_CHAT_TEST_MODEL=<provider/model> nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture
```

The model for this sprint is `anthropic/claude-opus-5-5`. If `MERU_CHAT_TEST_MODEL` is not set, the test fails with a message that names the variable. The test does not use the default model of the pi settings, because that model can be offline. The test makes a new temporary folder as the chat folder, with two small files, `notes.md` and `src/a.ts`. Each file holds one unique word. The test then does these steps:

1. Start the chat in the temporary folder. Make sure that the status changes from "Starting pi…" to "Ready" in 60 seconds (B6, B7).
1b. Request the model list from the real pi. Make sure that it is not empty and contains the test model. Select the test model through `set_model`, and make sure that the session state reports it (B8b).
2. Send "Use the bash tool to run `ls`, then reply with the single word FINISHED." Make sure that the transcript gets a `bash` tool row that goes from running to done. Make sure that it also gets an agent answer that contains `FINISHED` (B12, B17, B18).
3. With no file open in a tab, type `@not` in the composer, and select the `notes.md` row with Enter. Send the composer text with " Reply with the unique word in that file." Make sure that the sent text contains `@notes.md` and no file content (B36, B41). Make sure that the answer contains the unique word of `notes.md`. This proves that pi read the referenced file.
4. Send "Run `sleep 30` with the bash tool." Stop the turn while the tool runs. Make sure that the turn ends in less than 10 seconds and that the status is "Ready" (B15). Click New, and make sure that the transcript is empty (B16). Send while a turn runs, and make sure that the message waits as B14 says (B14).
5. Select "Supervised" with the access mode picker (B8a), with a temporary settings file (`ChatState::settings_path`), and do not restart pi. Ask the agent to create a file. Make sure that a real guard question comes, answer it with deny, and make sure that the file does not exist (B11, B23). Ask for a second file, press Escape when the guard asks, and make sure that the file does not exist (B25).
6. Drop the chat. Make sure in 5 seconds that no child process of the test runs `pi --mode rpc` (B28).
7. Start a chat with `"binary": "no-such-pi-meru-test"` in a temporary settings file. Make sure that the stop bar shows the reason and the Restart button (B11).

Pi saves the sessions of this test under the temporary folder name in the real session store. The test does not delete them, because they are records of a real run.

Live check L1. This is the main acceptance check of the sprint. The sprint is not done until L1 passes. L1 uses the built feature for real, with the real Meru window and the real `pi` binary. It also uses the real pi configuration of the user and a real model. Nothing in L1 is a mock or a simulation.

The orchestrator does L1 after the verify step, with window control (Orbit computer use). It records a screenshot for each step in `docs/test-reports/sprint-002-agent-chat-mentions/`.

1. Build a debug binary with `nice -n 10 cargo build -j 2 -p winc`. Do not replace `/Applications/Meru.app`.
2. Start `target/debug/meru` and open `/Users/amrit/fractaldesign/apps/fracta`.
3. Open `ui/src/App.svelte` and one more file in tabs.
4. Delete `~/Library/Application Support/meru/pi-chat.json` if it exists, so that pi starts with its own default model. Open the Agent tab. Make sure that "Starting pi…" changes to "Ready" (B4, B6, B7).
5. Type `@packa`. Make sure that `ui/package.json` is in the list, although no tab has it open (B32, B34). Delete the query, type `App`, and make sure that the open `ui/src/App.svelte` is the first row (B34). Press Enter, and make sure that `@ui/src/App.svelte` is in the message box (B36).
6. Open the model picker. Make sure that it lists the models of pi, with a check mark on the active model. Select `anthropic / claude-opus-5-5`. Make sure that the button shows it and that `pi-chat.json` has it (B8b).
7. Complete the message with "What does this component render? Answer in two sentences." and send it. Make sure that the answer streams in, that the tool rows show their status, and that the answer describes the real `App.svelte` (B12, B17, B18).
8. Open the access mode picker. Make sure that it shows the three modes with their descriptions and that "Full access" has the check mark (B8a). Select "Supervised", and ask the agent to create a file `meru-live-check.txt`. Make sure that a real access question comes, and click "Deny". Make sure that the file does not exist (B23). Select "Full access" again.
9. Send a long task and press Escape while the agent works. Make sure that the turn stops (B15). Click New, and make sure that the transcript is empty (B16).
10. Change to Design mode. Make sure that the Agent tab and its transcript stay (B3).
11. Close the window. Make sure with `pgrep -fl "pi --mode rpc"` that no pi process stays (B28).

If L1 fails, the sprint goes back to the implementation agent with the failed step and its screenshot, as a verify failure does.

### Parallelization

One agent does the work. The new tool touches the same match arms in about 20 files, and the view needs the state types first. Parallel agents edit the same files, so the work does not get faster.

### Follow-ups

- A sessions list and a settings page for the chat. `pi_chat_core` has the data for them.
- Markdown in agent answers, and text selection and copy in the transcript.
- Image and file attachments in the composer.
