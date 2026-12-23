//! Window-level tests for the Agent chat panel, and the real pi test R1.
//!
//! The windows of these tests have no event proxy, so they never start pi by themselves.
//! A test that needs a chat object starts `PiChat` with a pi binary that does not exist: the
//! real start code runs and stops with its error, and no process starts. Only `chat_real_pi`
//! (ignored by default) starts the real pi.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use pi_chat_core::protocol::PiModel;
use pi_chat_core::session::{ChatSession, DialogKind, Status, ToolStatus};
use pi_chat_core::settings::AccessMode;
use pi_chat_core::{ChatUpdate, PiChat};
use winc_editor::FileIndex;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::tools::chat::{
    ChatEvent, ChatRow, ChipFilter, ModelListItem, list_rows, model_count_label, model_list,
    transcript_rows,
};
use crate::app::tools::{ToolFocus, ToolHit, ToolKind, ToolsState};
use crate::keymap::Action;

fn center_of(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

/// A temporary folder for the chat configuration of one test.
fn config_folder(name: &str) -> PathBuf {
    let dir = sample_folder(name).join(".chat-config");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Starts the real `PiChat` with a pi binary that does not exist and waits until it stops.
fn start_missing_pi(app: &mut App, folder: &Path, config: &Path) -> Arc<PiChat> {
    let settings = config.join("pi-chat.json");
    std::fs::write(&settings, "{\"binary\": \"no-such-pi-meru-test\"}\n").unwrap();
    app.tools.chat.settings_path = Some(settings);
    app.tools.chat.state_dir = Some(config.join("state"));
    app.tools.chat.env = Some(vec![("PATH".to_owned(), "/nonexistent".to_owned())]);
    app.chat_start(folder.to_path_buf(), Arc::new(|_| {}));
    let chat = app.tools.chat.chat.clone().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !matches!(chat.read(|s| s.status().clone()), Status::Stopped(_)) {
        assert!(Instant::now() < deadline, "the chat did not stop");
        std::thread::sleep(Duration::from_millis(10));
    }
    chat
}

fn type_text(app: &mut App, text: &str) {
    for ch in text.chars() {
        app.edit_field(|f| f.insert(ch.encode_utf8(&mut [0; 4])));
    }
}

fn press(app: &mut App, key: NamedKey) -> bool {
    app.on_key_tool_key(ToolFocus::ChatComposer, &Key::Named(key), "", false)
}

#[test]
fn chat_tool_toggles_from_action_status_and_tab() {
    let dir = sample_folder("chat-toggles");
    let mut app = app_with(&dir, false);
    assert_eq!(ToolKind::Chat.id(), "chat");
    assert_eq!(ToolKind::from_id("chat"), Some(ToolKind::Chat));
    assert!(
        app.aux_tab_right(AuxTab::Chat),
        "the right dock is the default"
    );

    // Command palette action.
    assert!(!app.tool_tab_shown(ToolKind::Chat));
    app.run_action(Action::ToggleChat);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    app.run_action(Action::ToggleChat);
    assert!(!app.tool_tab_shown(ToolKind::Chat));

    // The status bar has no Agent button (sprint 004): the Agent tab is a fixed tab in the
    // right panel, and ⌘⌥B shows it.
    app.run_action(Action::ToggleRightPanel);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    app.run_action(Action::ToggleRightPanel);
    assert!(!app.tool_tab_shown(ToolKind::Chat));

    // Panel tab strip.
    app.show_aux_tab(AuxTab::Chat);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    assert!(
        app.aux_tabs_in(app.aux_tab_dock(AuxTab::Chat))
            .contains(&AuxTab::Chat)
    );
    // The Agent tab is a fixed tab (sprint 004): a close does not remove it.
    app.close_aux_tab(AuxTab::Chat);
    assert!(app.tool_open(ToolKind::Chat));
    assert!(
        app.aux_tabs_in(app.aux_tab_dock(AuxTab::Chat))
            .contains(&AuxTab::Chat)
    );

    // The action is in the list, with its English title and no default key.
    assert!(crate::keymap::ACTIONS.contains(&Action::ToggleChat));
    assert_eq!(Action::ToggleChat.english(), "Toggle Agent Chat");
    for preset in crate::keymap::Preset::ALL {
        for os in [
            crate::keymap::Os::Mac,
            crate::keymap::Os::Windows,
            crate::keymap::Os::Linux,
        ] {
            assert!(
                preset
                    .bindings(os)
                    .iter()
                    .all(|b| b.action != Action::ToggleChat),
                "{preset:?} {os:?}"
            );
        }
    }
}

#[test]
fn chat_tool_focus_move_and_pin() {
    let dir = sample_folder("chat-focus-pin");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ChatComposer));

    app.move_aux_tab(AuxTab::Chat, false);
    assert!(!app.aux_tab_right(AuxTab::Chat));
    assert!(app.tool_tab_shown(ToolKind::Chat));
    app.move_aux_tab(AuxTab::Chat, true);
    assert!(app.aux_tab_right(AuxTab::Chat));

    // The Agent tab is a fixed tab (sprint 004): it cannot be pinned, and it is always there.
    app.set_aux_tab_pinned(AuxTab::Chat, true);
    assert!(!app.is_aux_tab_pinned(AuxTab::Chat));
    assert!(app.state.pinned_tools.is_empty());
    app.tools = ToolsState::default();
    app.restore_pinned_tools();
    assert!(app.tool_open(ToolKind::Chat));

    // B3: a change to Design mode keeps the panel and its state.
    app.show_tool_tab(ToolKind::Chat);
    type_text(&mut app, "draft");
    app.set_app_mode(crate::app::design::AppMode::Design);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    assert_eq!(app.tools.chat.composer.text(), "draft");
    app.set_app_mode(crate::app::design::AppMode::Code);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    assert_eq!(app.tools.chat.composer.text(), "draft");
}

#[test]
fn chat_does_not_start_without_proxy() {
    let dir = sample_folder("chat-no-proxy");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    app.tools_tick(Instant::now());
    assert!(app.tools.chat.chat.is_none());
    assert!(!app.tools.chat.env_pending);
}

#[test]
fn chat_stops_on_folder_change() {
    let a = sample_folder("chat-folder-a");
    let b = sample_folder("chat-folder-b");
    let mut app = app_with(&a, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_missing_pi(&mut app, &a, &config_folder("chat-folder-config"));
    assert!(
        matches!(chat.read(|s| s.status().clone()), Status::Stopped(r) if r.contains("could not find `no-such-pi-meru-test`"))
    );
    assert_eq!(app.tools.chat.folder.as_deref(), Some(a.as_path()));

    app.open_path(&b);
    app.tools_tick(Instant::now());
    assert!(app.tools.chat.chat.is_none());
    assert!(app.tools.chat.folder.is_none());
    assert_eq!(
        chat.read(|s| s.status().clone()),
        Status::Stopped("pi was stopped".into())
    );
}

#[test]
fn chat_close_keeps_state() {
    let dir = sample_folder("chat-close");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_missing_pi(&mut app, &dir, &config_folder("chat-close-config"));
    type_text(&mut app, "draft");
    // The Agent tab is a fixed tab (sprint 004): hiding its panel is the "close".
    app.run_action(Action::ToggleChat);
    assert!(!app.tool_tab_shown(ToolKind::Chat));
    assert!(
        app.tool_open(ToolKind::Chat),
        "the Agent tab is a fixed tab"
    );
    assert_eq!(app.tools.chat.composer.text(), "draft");
    assert!(Arc::ptr_eq(app.tools.chat.chat.as_ref().unwrap(), &chat));
    app.show_tool_tab(ToolKind::Chat);
    assert_eq!(app.tools.chat.composer.text(), "draft");
    assert!(Arc::ptr_eq(app.tools.chat.chat.as_ref().unwrap(), &chat));
}

#[cfg(target_os = "macos")]
#[test]
fn chat_window_close_stops_pi() {
    let dir = sample_folder("chat-window-close");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_missing_pi(&mut app, &dir, &config_folder("chat-window-close-config"));
    app.request_close_window();
    assert!(app.tools.chat.chat.is_none());
    assert_eq!(
        chat.read(|s| s.status().clone()),
        Status::Stopped("pi was stopped".into())
    );
}

#[test]
fn chat_empty_states() {
    // No open folder: a message and no composer.
    let mut app = blank_app(false);
    app.show_tool_tab(ToolKind::Chat);
    paint(&mut app);
    assert!(
        !app.hits
            .tools
            .iter()
            .any(|(_, h)| *h == ToolHit::ChatComposer)
    );
    assert!(app.tools.chat.chat.is_none());

    // A local folder: the composer is there, and the empty transcript shows its hint.
    let dir = sample_folder("chat-empty");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    paint(&mut app);
    assert!(
        app.hits
            .tools
            .iter()
            .any(|(_, h)| *h == ToolHit::ChatComposer)
    );

    // B42: the mention list is above the composer, inside the panel.
    type_text(&mut app, "@");
    assert!(app.tools.chat.mention.is_some());
    paint(&mut app);
    let list = app
        .tools
        .chat
        .mention_rect
        .expect("the mention list is drawn");
    let composer = app.tools.chat.composer_rect;
    let panel = app.tool_content_rect(ToolKind::Chat).unwrap();
    assert!(list.bottom() <= composer.y + 0.5);
    assert!(list.x >= panel.x && list.right() <= panel.right());
    assert!(list.y >= panel.y);
    shoot_if_asked(&mut app, "chat-mention-list");
}

#[test]
fn chat_mention_sources() {
    let dir = sample_folder("chat-mention-sources");
    let extra = sample_folder("chat-mention-extra");
    let mut app = app_with(&dir, false);
    app.add_folder(&extra);
    app.open_path(&dir.join("a.txt"));
    app.new_file();
    app.open_path(&dir.join("short.rs"));
    app.split_editor(winc_editor::panes::Axis::Row);

    // short.rs has a tab in the front pane and in the other pane.
    let short = dir.join("short.rs");
    let short_id = (app.editor.documents.iter())
        .find(|d| d.path.as_deref() == Some(short.as_path()))
        .unwrap()
        .id;
    let front_tabs = app
        .editor
        .tabs()
        .iter()
        .filter(|d| d.id == short_id)
        .count();
    let other_tabs = (app.editor.panes.others.iter())
        .filter(|pane| pane.tabs.contains(&short_id))
        .count();
    assert_eq!((front_tabs, other_tabs), (1, 1), "short.rs is in two panes");
    let untitled = (app.editor.documents.iter())
        .filter(|d| d.path.is_none())
        .count();
    assert_eq!(untitled, 1, "one untitled document");

    app.show_tool_tab(ToolKind::Chat);
    type_text(&mut app, "@");
    let mention = app.tools.chat.mention.clone().expect("the list opens");
    let rows: Vec<(String, &str)> = mention
        .items
        .iter()
        .map(|i| (i.name.clone(), i.kind.label()))
        .collect();
    let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
    // The front pane (short.rs), then the other pane (a.txt), then the projects. The untitled
    // document is left out, and short.rs shows one time.
    let expected = vec![
        ("short.rs".to_owned(), "File"),
        ("a.txt".to_owned(), "File"),
        (name(&dir), "Project"),
        (name(&extra), "Project"),
    ];
    assert_eq!(rows, expected);
    assert_eq!(mention.items[2].path, "./");

    // B40: a file opened while the list is open shows the next time the list opens.
    app.open_path(&dir.join("Cargo.toml"));
    app.show_tool_tab(ToolKind::Chat);
    assert!(
        app.tools
            .chat
            .mention
            .as_ref()
            .is_none_or(|m| !m.items.iter().any(|i| i.name == "Cargo.toml"))
    );
    app.edit_field(|f| f.delete(crate::field::Unit::Char, false));
    assert!(
        app.tools.chat.mention.is_none(),
        "deleting the `@` closes the list"
    );
    type_text(&mut app, "@");
    let mention = app.tools.chat.mention.clone().unwrap();
    assert!(mention.items.iter().any(|i| i.name == "Cargo.toml"));
}

/// Types `text` in an empty composer and gives the rows of the mention list as (path, kind).
fn mention_rows(app: &mut App, text: &str) -> Vec<(String, &'static str)> {
    app.tools.chat.mention = None;
    app.tools.chat.composer.set_text("");
    type_text(app, text);
    let mention = app.tools.chat.mention.as_ref().expect("the list opens");
    (mention.matches.iter())
        .map(|&ix| &mention.items[ix])
        .map(|item| (item.path.clone(), item.kind.label()))
        .collect()
}

#[test]
fn chat_mention_finds_project_files() {
    let dir = sample_folder("chat-mention-project");
    std::fs::write(dir.join("package.json"), "{}\n").unwrap();
    std::fs::create_dir_all(dir.join("src/lib")).unwrap();
    std::fs::write(dir.join("src/lib/Button.svelte"), "<button></button>\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "dist/\n").unwrap();
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::write(dir.join("dist/out.js"), "export {};\n").unwrap();
    let mut app = app_with(&dir, false);
    assert!(
        app.editor.documents.iter().all(|d| d.path.is_none()),
        "no file is open"
    );
    app.show_tool_tab(ToolKind::Chat);

    // B32, B34: files that no tab has open, with the matching of Quick Open.
    let rows = mention_rows(&mut app, "@packa");
    assert_eq!(rows[0], ("package.json".to_owned(), "File"), "{rows:?}");
    let rows = mention_rows(&mut app, "@btn");
    assert!(
        rows.contains(&("src/lib/Button.svelte".to_owned(), "File")),
        "{rows:?}"
    );
    let rows = mention_rows(&mut app, "@lib");
    assert!(
        rows.contains(&("src/lib/".to_owned(), "Folder")),
        "{rows:?}"
    );
    let rows = mention_rows(&mut app, "@PACKA");
    assert_eq!(
        rows[0].0, "package.json",
        "upper and lower case are the same"
    );
    // `.gitignore` keeps `dist/` out of the index.
    for query in ["@out", "@dist"] {
        let rows = mention_rows(&mut app, query);
        assert!(
            !rows.iter().any(|(path, _)| path.starts_with("dist")),
            "{rows:?}"
        );
    }
    // A Folder row puts the folder with `/` into the message.
    mention_rows(&mut app, "@lib");
    let ix = (app.tools.chat.mention.as_ref().unwrap().items.iter())
        .position(|i| i.path == "src/lib/")
        .unwrap();
    app.chat_insert_mention(ix);
    assert_eq!(app.tools.chat.composer.text(), "@src/lib/ ");

    // B34: with an empty query, the open files come first, then the projects.
    app.open_path(&dir.join("src/lib/Button.svelte"));
    app.show_tool_tab(ToolKind::Chat);
    let rows = mention_rows(&mut app, "@");
    assert_eq!(
        rows,
        [
            ("src/lib/Button.svelte".to_owned(), "File"),
            ("./".to_owned(), "Project"),
        ]
    );
    // An open file ranks above the other files that match.
    let rows = mention_rows(&mut app, "@s");
    assert_eq!(rows[0].0, "src/lib/Button.svelte", "{rows:?}");

    // B40: while the index builds, the open files, the projects, and "Indexing files…" show.
    // The real index builds in the background; the rows update when it is ready.
    let root = app.editor.root().unwrap().to_path_buf();
    let extra = app.extra_folders();
    app.overlays.picker.index = FileIndex::spawn_with(&root, &extra, || {});
    let rows = mention_rows(&mut app, "@packa");
    let mention = app.tools.chat.mention.clone().unwrap();
    assert!(mention.indexing);
    assert!(rows.is_empty(), "{rows:?}");
    paint(&mut app);
    shoot_if_asked(&mut app, "chat-mention-indexing");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.overlays.picker.index.is_ready() {
        assert!(Instant::now() < deadline, "the index did not build");
        std::thread::sleep(Duration::from_millis(10));
        app.picker_indexed();
        app.chat_index_changed();
    }
    let mention = app.tools.chat.mention.clone().unwrap();
    assert!(!mention.indexing);
    assert_eq!(mention.query, "packa", "the query stays");
    assert_eq!(mention.items[mention.matches[0]].path, "package.json");
    paint(&mut app);
    shoot_if_asked(&mut app, "chat-mention-project-files");
}

/// Starts the real pi in `folder` with the configuration `settings` and waits until pi reports
/// its models. Pi starts no model turn, so the test costs no tokens.
fn start_real_pi(
    app: &mut App,
    folder: &Path,
    config: &Path,
    settings: serde_json::Value,
) -> Arc<PiChat> {
    let path = config.join("pi-chat.json");
    std::fs::write(&path, serde_json::to_string_pretty(&settings).unwrap()).unwrap();
    app.tools.chat.settings_path = Some(path);
    app.tools.chat.state_dir = Some(config.join("state"));
    app.tools.chat.env = Some(pi_chat_core::launch::login_shell_env());
    app.chat_start(folder.to_path_buf(), Arc::new(|_| {}));
    let chat = app.tools.chat.chat.clone().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while chat.read(|s| s.models().is_empty() || *s.status() != Status::Idle) {
        assert!(
            Instant::now() < deadline,
            "pi did not report its models: {:?}",
            chat.read(|s| s.status().clone())
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    chat
}

fn models_of(chat: &PiChat) -> Vec<PiModel> {
    chat.read(|s| s.models().to_vec())
}

fn key(model: &PiModel) -> String {
    format!("{}/{}", model.provider, model.id)
}

fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn query_key(app: &mut App, key: NamedKey) -> bool {
    app.on_key_tool_key(ToolFocus::ChatModelQuery, &Key::Named(key), "", false)
}

fn hit_rect(app: &App, hit: ToolHit) -> Option<Rect> {
    app.hits
        .tools
        .iter()
        .find(|(_, h)| *h == hit)
        .map(|(r, _)| *r)
}

#[test]
fn chat_model_picker() {
    let dir = sample_folder("chat-model");
    let config = config_folder("chat-model-config");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let settings = config.join("pi-chat.json");
    let chat = start_real_pi(
        &mut app,
        &dir,
        &config,
        serde_json::json!({ "access_mode": "supervised", "auto_session_titles": false }),
    );
    let models = models_of(&chat);
    assert!(models.len() >= 2, "pi reports {} models", models.len());
    // One favorite gives the two group headers.
    app.tools.chat.favorites = vec![key(&models[1])];

    // B1: the button opens the popover with an empty search field that has the focus.
    paint(&mut app);
    let button = hit_rect(&app, ToolHit::ChatModel).expect("the model button shows");
    click(&mut app, center_of(button));
    assert!(app.tools.chat.model_open);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ChatModelQuery));
    assert_eq!(app.tools.chat.model_query.text(), "");
    paint(&mut app);
    assert!(hit_rect(&app, ToolHit::ChatModelQuery).is_some());
    let items = app.tools.chat.model_items();
    assert!(matches!(items[0], ModelListItem::Header("FAVORITES")));
    assert!(matches!(items[2], ModelListItem::Header("ALL MODELS")));
    let rows = app.tools.chat.model_rows();
    assert_eq!(key(&rows[0].model), key(&models[1]));
    assert_eq!(key(&rows[1].model), key(&models[0]));

    // B14: Up and Down skip the headers and wrap.
    assert_eq!(app.tools.chat.model_selected, 0);
    query_key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.tools.chat.model_selected, 1, "the header is skipped");
    query_key(&mut app, NamedKey::ArrowUp);
    query_key(&mut app, NamedKey::ArrowUp);
    assert_eq!(app.tools.chat.model_selected, rows.len() - 1, "Up wraps");
    query_key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.tools.chat.model_selected, 0, "Down wraps");
    // The list scrolls to keep the last row in view.
    query_key(&mut app, NamedKey::ArrowUp);
    paint(&mut app);
    let last = rows.len() - 1;
    assert!(
        app.hits
            .tools
            .iter()
            .any(|(r, h)| *h == ToolHit::ChatModelRow(last)
                && app
                    .tools
                    .chat
                    .model_list_rect
                    .contains(r.x + 4.0, r.bottom() - 1.0)),
        "the last row shows"
    );
    // After a change of the query, the first row is selected.
    type_text(&mut app, &models[0].id);
    assert_eq!(app.tools.chat.model_selected, 0);
    assert_eq!(app.tools.chat.model_scroll, 0.0);
    shoot_if_asked(&mut app, "chat-model-picker");

    // B1: Escape closes the popover and gives the focus to the composer.
    query_key(&mut app, NamedKey::Escape);
    assert!(!app.tools.chat.model_open);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ChatComposer));
    // A second click on the button closes the popover.
    click(&mut app, center_of(button));
    assert!(app.tools.chat.model_open);
    click(&mut app, center_of(button));
    assert!(!app.tools.chat.model_open);
    // A click outside the popover closes it.
    click(&mut app, center_of(button));
    app.press_tool_hit(ToolHit::ChatTranscript, 0.0, 0.0, 1);
    assert!(!app.tools.chat.model_open);

    // B13: Enter selects the model, saves `provider` and `model`, and keeps the other fields.
    click(&mut app, center_of(button));
    type_text(
        &mut app,
        &format!("{} {}", models[0].provider, models[0].id),
    );
    let target = app.tools.chat.model_rows()[0].model.clone();
    query_key(&mut app, NamedKey::Enter);
    assert!(!app.tools.chat.model_open);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ChatComposer));
    let saved = read_json(&settings);
    assert_eq!(saved["provider"], target.provider.as_str());
    assert_eq!(saved["model"], target.id.as_str());
    assert_eq!(saved["access_mode"], "supervised");
    let deadline = Instant::now() + Duration::from_secs(30);
    while chat.read(|s| s.model().is_none_or(|m| key(m) != key(&target))) {
        assert!(Instant::now() < deadline, "pi did not change its model");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(app.tools.chat.model_label(), target.id);

    // The next start of pi reads the saved model.
    let loaded = crate::app::tools::chat::load_chat_settings(Some(&settings));
    assert_eq!(loaded.provider.as_deref(), Some(target.provider.as_str()));
    assert_eq!(loaded.model.as_deref(), Some(target.id.as_str()));
}

#[test]
fn chat_model_popover_layout() {
    let dir = sample_folder("chat-model-layout");
    let config = config_folder("chat-model-layout-config");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_real_pi(&mut app, &dir, &config, serde_json::json!({}));
    let models = models_of(&chat);
    app.chat_toggle_model_picker();
    paint(&mut app);

    // B2: above the composer, as wide as it, with a 6 pixel gap, and inside the panel.
    let rect = app.tools.chat.model_rect.expect("the popover is drawn");
    let composer = app.tools.chat.composer_rect;
    let panel = app.tool_content_rect(ToolKind::Chat).unwrap();
    assert_eq!(rect.bottom(), composer.y - 6.0);
    assert_eq!((rect.x, rect.w), (composer.x, composer.w));
    assert!(rect.y >= panel.y + 8.0 - 0.01 && rect.h <= 480.0);
    // B3: the search field, the chips, the rows, and the stars have hits.
    assert!(hit_rect(&app, ToolHit::ChatModelQuery).is_some());
    assert!(hit_rect(&app, ToolHit::ChatModelChip(0)).is_some());
    assert!(hit_rect(&app, ToolHit::ChatModelRow(0)).is_some());
    assert!(hit_rect(&app, ToolHit::ChatModelStar(0)).is_some());
    let query = hit_rect(&app, ToolHit::ChatModelQuery).unwrap();
    let chips = app.tools.chat.chip_rect;
    let list = app.tools.chat.model_list_rect;
    assert!(query.bottom() <= chips.y + 0.01 && chips.bottom() <= list.y + 0.01);
    assert!(list.bottom() < rect.bottom());
    // B12: the footer counts the rows.
    assert_eq!(app.tools.chat.model_rows().len(), models.len());
    assert_eq!(
        model_count_label(models.len()),
        format!("{} models", models.len())
    );
    shoot_if_asked(&mut app, "chat-model-popover");

    // The popover keeps its place while the user types.
    let unique = models
        .iter()
        .map(|m| format!("{} {}", m.provider, m.id))
        .find(|q| model_list(&models, &[], None, q, None).len() == 1)
        .expect("one model has a unique query");
    type_text(&mut app, &unique);
    paint(&mut app);
    assert_eq!(app.tools.chat.model_rect, Some(rect));
    assert_eq!(app.tools.chat.model_rows().len(), 1);
    assert_eq!(model_count_label(1), "1 model");
    // A click inside the popover, but not on a row, keeps it open.
    app.press_tool_hit(ToolHit::ChatModelPopover, 0.0, 0.0, 1);
    app.tools_tick(Instant::now());
    assert!(app.tools.chat.model_open);
}

#[test]
fn chat_model_chip_scroll() {
    let dir = sample_folder("chat-model-chips");
    let config = config_folder("chat-model-chips-config");
    let mut app = app_with(&dir, false);
    // A narrow panel.
    app.terminal.width = 1.0;
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_real_pi(&mut app, &dir, &config, serde_json::json!({}));
    let models = models_of(&chat);
    app.chat_toggle_model_picker();
    paint(&mut app);
    let chips = app.tools.chat.model_chips();
    assert!(chips.len() >= 3, "{chips:?}");
    assert!(
        app.tools.chat.chip_max_scroll > 0.0,
        "the chips are wider than the popover"
    );

    // B7: the wheel over the chip row scrolls it, along either axis, and nothing else.
    let transcript = app.tools.chat.scroll;
    let chip_row = app.tools.chat.chip_rect;
    app.pointer.mouse = center_of(chip_row);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -30.0,
    )));
    assert!(app.tools.chat.chip_scroll > 0.0);
    assert_eq!(app.tools.chat.model_scroll, 0.0);
    assert_eq!(app.tools.chat.scroll, transcript);
    let after = app.tools.chat.chip_scroll;
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        20.0, 0.0,
    )));
    assert!(
        app.tools.chat.chip_scroll < after,
        "the sideways wheel scrolls back"
    );
    paint(&mut app);
    shoot_if_asked(&mut app, "chat-model-chips");

    // B6: a provider chip shows only its models; a second click shows all models again.
    let provider = chips
        .iter()
        .position(|c| matches!(c.filter, ChipFilter::Provider(_)))
        .unwrap();
    let ChipFilter::Provider(name) = chips[provider].filter.clone() else {
        unreachable!()
    };
    app.press_tool_hit(ToolHit::ChatModelChip(provider), 0.0, 0.0, 1);
    assert!(app.tools.chat.model_open);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ChatModelQuery));
    let rows = app.tools.chat.model_rows();
    assert_eq!(rows.len(), chips[provider].count);
    assert!(rows.iter().all(|r| r.model.provider == name));
    // The query and the chip filter together. The counts do not change.
    type_text(&mut app, "zzzz-no-model");
    assert!(app.tools.chat.model_rows().is_empty());
    assert_eq!(app.tools.chat.model_chips(), chips);
    app.tools.chat.model_query.set_text("");
    app.press_tool_hit(ToolHit::ChatModelChip(provider), 0.0, 0.0, 1);
    assert_eq!(app.tools.chat.model_chip, None);
    assert_eq!(app.tools.chat.model_rows().len(), models.len());
    // B17: the "Favorites" chip without favorites.
    app.press_tool_hit(ToolHit::ChatModelChip(0), 0.0, 0.0, 1);
    assert_eq!(app.tools.chat.model_chip, Some(ChipFilter::Favorites));
    assert!(app.tools.chat.model_rows().is_empty());
    assert_eq!(
        app.tools.chat.model_note(),
        "No favorite models. Click a star to add one."
    );
    // B6: when the popover opens again, no chip is active.
    app.chat_toggle_model_picker();
    app.chat_toggle_model_picker();
    assert_eq!(app.tools.chat.model_chip, None);
}

#[test]
fn chat_model_list_wheel() {
    let dir = sample_folder("chat-model-wheel");
    let config = config_folder("chat-model-wheel-config");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    start_real_pi(&mut app, &dir, &config, serde_json::json!({}));
    // A long transcript under the popover would scroll if the wheel went to it.
    app.tools.chat.max_scroll = 500.0;
    app.tools.chat.scroll = 200.0;
    app.tools.chat.at_bottom = false;
    app.chat_toggle_model_picker();
    paint(&mut app);
    assert!(
        app.tools.chat.model_max_scroll > 0.0,
        "pi reports more models than fit"
    );
    let transcript = app.tools.chat.scroll;
    query_key(&mut app, NamedKey::ArrowDown);
    let selected = app.tools.chat.model_selected;

    // B15: the wheel over the list scrolls the list, keeps the selection, and not the transcript.
    let list = app.tools.chat.model_list_rect;
    app.pointer.mouse = center_of(list);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -80.0,
    )));
    assert!(app.tools.chat.model_scroll > 0.0, "the list scrolls");
    assert_eq!(app.tools.chat.model_selected, selected);
    assert_eq!(app.tools.chat.scroll, transcript);
    paint(&mut app);
    shoot_if_asked(&mut app, "chat-model-wheel");

    // B16: the wheel over the search field and over the footer row changes nothing.
    let scrolled = app.tools.chat.model_scroll;
    let query = hit_rect(&app, ToolHit::ChatModelQuery).unwrap();
    let rect = app.tools.chat.model_rect.unwrap();
    for at in [center_of(query), (rect.x + 20.0, rect.bottom() - 10.0)] {
        app.pointer.mouse = at;
        app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0, -80.0,
        )));
        assert_eq!(app.tools.chat.model_scroll, scrolled);
        assert_eq!(app.tools.chat.scroll, transcript);
    }
}

#[test]
fn chat_model_favorite_star() {
    let dir = sample_folder("chat-model-star");
    let config = config_folder("chat-model-star-config");
    let settings = config.join("pi-chat.json");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_real_pi(
        &mut app,
        &dir,
        &config,
        serde_json::json!({ "access_mode": "supervised", "auto_session_titles": false }),
    );
    let before = chat.read(|s| s.model().map(key));
    app.chat_toggle_model_picker();
    paint(&mut app);
    let row = app.tools.chat.model_rows()[1].model.clone();

    // B10: the star writes `favorite_models` at once, keeps the other fields, keeps the popover
    // open, and does not select the model.
    let star = hit_rect(&app, ToolHit::ChatModelStar(1)).expect("the star shows");
    click(&mut app, center_of(star));
    app.tools_tick(Instant::now());
    assert!(app.tools.chat.model_open);
    assert_eq!(app.tools.chat.favorites, [key(&row)]);
    let saved = read_json(&settings);
    assert_eq!(saved["favorite_models"], serde_json::json!([key(&row)]));
    assert_eq!(saved["access_mode"], "supervised");
    assert!(saved.get("model").is_none());
    assert_eq!(chat.read(|s| s.model().map(key)), before);
    // B11: the favorite shows under "FAVORITES", one time.
    let items = app.tools.chat.model_items();
    assert!(matches!(items[0], ModelListItem::Header("FAVORITES")));
    let rows = list_rows(items);
    assert_eq!(key(&rows[0].model), key(&row));
    assert_eq!(
        rows.iter().filter(|r| key(&r.model) == key(&row)).count(),
        1
    );
    paint(&mut app);
    shoot_if_asked(&mut app, "chat-model-favorite");

    // A second click removes it.
    app.press_tool_hit(ToolHit::ChatModelStar(0), 0.0, 0.0, 1);
    assert!(app.tools.chat.favorites.is_empty());
    assert_eq!(
        read_json(&settings)["favorite_models"],
        serde_json::json!([])
    );

    // B10: when Meru cannot write the file, the star goes back and the status bar says why.
    let blocked = config.join("blocked");
    std::fs::write(&blocked, "a file, not a folder").unwrap();
    let path = blocked.join("pi-chat.json");
    app.tools.chat.settings_path = Some(path.clone());
    app.press_tool_hit(ToolHit::ChatModelStar(0), 0.0, 0.0, 1);
    assert!(app.tools.chat.favorites.is_empty());
    let flash = app.status.message.clone().unwrap_or_default();
    assert!(
        flash.starts_with(&format!("Agent: could not save {}: ", path.display())),
        "{flash}"
    );
}

#[test]
fn chat_thinking_button() {
    let dir = sample_folder("chat-thinking-button");
    let config = config_folder("chat-thinking-button-config");
    let settings = config.join("pi-chat.json");
    std::fs::write(&settings, "{\n  \"thinking_level\": \"low\"\n}\n").unwrap();
    let mut app = app_with(&dir, false);
    app.tools.chat.settings_path = Some(settings.clone());
    app.tools.chat.state_dir = Some(config.join("state"));
    app.show_tool_tab(ToolKind::Chat);

    // B18, B19: right of the model button, with the level of the configuration file.
    assert_eq!(app.tools.chat.thinking_button_label(), "Low");
    paint(&mut app);
    let model = hit_rect(&app, ToolHit::ChatModel).unwrap();
    let thinking = hit_rect(&app, ToolHit::ChatThinking).unwrap();
    assert!(thinking.x >= model.right());
    assert!((thinking.y - model.y).abs() < 0.5);
    std::fs::write(&settings, "{}\n").unwrap();
    app.tools = ToolsState::default();
    app.tools.chat.settings_path = Some(settings.clone());
    app.show_tool_tab(ToolKind::Chat);
    assert_eq!(app.tools.chat.thinking_button_label(), "Model default");

    // B24: in a narrow panel, the hint goes first and the thinking label stays whole.
    app.tools.chat.settings_model = Some("a-very-long-model-name-for-the-narrow-footer".to_owned());
    app.terminal.width = 1.0;
    paint(&mut app);
    let panel = app.tool_content_rect(ToolKind::Chat).unwrap();
    let model = hit_rect(&app, ToolHit::ChatModel).unwrap();
    let thinking = hit_rect(&app, ToolHit::ChatThinking).unwrap();
    let font = cpui_render::Font::ui(app.fonts.ui_small);
    let renderer = app.frame.renderer.as_ref().unwrap().font_system();
    let full_w = renderer.measure(font, "Model default ▾").ceil() + 16.0;
    let model_full = renderer
        .measure(font, "a-very-long-model-name-for-the-narrow-footer ▾")
        .ceil()
        + 16.0;
    assert!(
        (thinking.w - full_w).abs() < 0.5,
        "{} {}",
        thinking.w,
        full_w
    );
    assert!(model.w < model_full, "the model label gets shorter");
    assert!(thinking.right() <= panel.right());
    shoot_if_asked(&mut app, "chat-thinking-narrow");
}

#[test]
fn chat_thinking_list() {
    let dir = sample_folder("chat-thinking-list");
    let config = config_folder("chat-thinking-list-config");
    let settings = config.join("pi-chat.json");
    std::fs::write(&settings, "{\n  \"model\": \"keep-me\"\n}\n").unwrap();
    let mut app = app_with(&dir, false);
    app.tools.chat.settings_path = Some(settings.clone());
    app.tools.chat.state_dir = Some(config.join("state"));
    app.show_tool_tab(ToolKind::Chat);

    // B20: without pi, the levels of `ThinkingLevel::ALL` without "Model default".
    app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    assert!(app.tools.chat.thinking_open);
    paint(&mut app);
    let rows = app.tools.chat.thinking_rows();
    assert_eq!(
        rows,
        ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
    );
    for ix in 0..rows.len() {
        assert!(hit_rect(&app, ToolHit::ChatThinkingRow(ix)).is_some());
    }
    shoot_if_asked(&mut app, "chat-thinking-list");

    // B21: a click on "High" saves the level and keeps the other fields.
    let high = rows.iter().position(|l| l == "high").unwrap();
    app.press_tool_hit(ToolHit::ChatThinkingRow(high), 0.0, 0.0, 1);
    assert!(!app.tools.chat.thinking_open);
    let saved = read_json(&settings);
    assert_eq!(saved["thinking_level"], "high");
    assert_eq!(saved["model"], "keep-me");
    assert_eq!(app.tools.chat.thinking_button_label(), "High");
    let loaded = crate::app::tools::chat::load_chat_settings(Some(&settings));
    assert_eq!(
        loaded.thinking_level,
        pi_chat_core::settings::ThinkingLevel::High
    );

    // Escape and a click outside the list close it without a change.
    app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    assert!(app.tools.chat.thinking_open);
    assert!(press(&mut app, NamedKey::Escape));
    assert!(!app.tools.chat.thinking_open);
    app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    app.press_tool_hit(ToolHit::ChatTranscript, 0.0, 0.0, 1);
    assert!(!app.tools.chat.thinking_open);
    assert_eq!(read_json(&settings)["thinking_level"], "high");
}

#[test]
fn chat_popovers_exclusive() {
    let dir = sample_folder("chat-popovers");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.show_tool_tab(ToolKind::Chat);
    let open = |app: &App| {
        let c = &app.tools.chat;
        (
            c.access_open,
            c.model_open,
            c.thinking_open,
            c.mention.is_some(),
        )
    };
    type_text(&mut app, "@");
    assert_eq!(open(&app), (false, false, false, true));
    app.press_tool_hit(ToolHit::ChatAccess, 0.0, 0.0, 1);
    assert_eq!(open(&app), (true, false, false, false));
    app.press_tool_hit(ToolHit::ChatModel, 0.0, 0.0, 1);
    assert_eq!(open(&app), (false, true, false, false));
    app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    assert_eq!(open(&app), (false, false, true, false));
    app.press_tool_hit(ToolHit::ChatAccess, 0.0, 0.0, 1);
    assert_eq!(open(&app), (true, false, false, false));
    app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    assert_eq!(open(&app), (false, false, true, false));
    app.press_tool_hit(ToolHit::ChatComposer, 0.0, 0.0, 1);
    app.tools.chat.composer.set_text("");
    app.tools.chat.thinking_open = true;
    type_text(&mut app, "@");
    assert_eq!(open(&app), (false, false, false, true));
    app.press_tool_hit(ToolHit::ChatModel, 0.0, 0.0, 1);
    assert_eq!(open(&app), (false, true, false, false));
}

#[test]
fn chat_mention_keys() {
    let dir = sample_folder("chat-mention-keys");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.show_tool_tab(ToolKind::Chat);

    // B36: Tab puts the selected item into the message.
    type_text(&mut app, "look at @shor");
    assert_eq!(app.tools.chat.mention.as_ref().unwrap().selected, 0);
    assert!(press(&mut app, NamedKey::Tab));
    assert!(app.tools.chat.mention.is_none());
    assert_eq!(app.tools.chat.composer.text(), "look at @short.rs ");
    assert_eq!(app.tools.chat.composer.caret(), "look at @short.rs ".len());

    // Enter gives the same result.
    app.tools.chat.composer.set_text("");
    type_text(&mut app, "@shor");
    assert!(press(&mut app, NamedKey::Enter));
    assert_eq!(app.tools.chat.composer.text(), "@short.rs ");

    // B35: Down and Up move the selection with wrap.
    app.tools.chat.composer.set_text("");
    type_text(&mut app, "@");
    let n = app.tools.chat.mention.as_ref().unwrap().matches.len();
    assert!(n >= 2);
    press(&mut app, NamedKey::ArrowUp);
    assert_eq!(app.tools.chat.mention.as_ref().unwrap().selected, n - 1);
    press(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.tools.chat.mention.as_ref().unwrap().selected, 0);

    // B38: Escape closes the list and does not change the text, and a space closes it.
    assert!(press(&mut app, NamedKey::Escape));
    assert!(app.tools.chat.mention.is_none());
    assert_eq!(app.tools.chat.composer.text(), "@");
    type_text(&mut app, " @a");
    assert!(app.tools.chat.mention.is_some());
    type_text(&mut app, " ");
    assert!(app.tools.chat.mention.is_none());
    // The caret moves before the `@`.
    type_text(&mut app, "@s");
    assert!(app.tools.chat.mention.is_some());
    let at = app.tools.chat.composer.text().rfind('@').unwrap();
    app.tools.chat.composer.set_caret(at, false);
    app.chat_sync_mention();
    assert!(app.tools.chat.mention.is_none());

    // B39: with no match, Enter closes the list and does not send.
    app.tools.chat.composer.set_text("");
    type_text(&mut app, "x @zzzz");
    assert!(app.tools.chat.mention.as_ref().unwrap().matches.is_empty());
    assert!(press(&mut app, NamedKey::Enter));
    assert!(app.tools.chat.mention.is_none());
    assert_eq!(app.tools.chat.composer.text(), "x @zzzz");

    // B38: a click outside the list closes it.
    type_text(&mut app, " @");
    assert!(app.tools.chat.mention.is_some());
    app.press_tool_hit(ToolHit::ChatTranscript, 0.0, 0.0, 1);
    assert!(app.tools.chat.mention.is_none());
}

#[test]
fn chat_composer_keys() {
    let dir = sample_folder("chat-composer-keys");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    type_text(&mut app, "hi");
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(press(&mut app, NamedKey::Enter));
    app.pointer.modifiers = ModifiersState::empty();
    assert_eq!(app.tools.chat.composer.text(), "hi\n");

    // B7: without a ready pi, Enter does not send and the text stays.
    assert!(press(&mut app, NamedKey::Enter));
    assert_eq!(app.tools.chat.composer.text(), "hi\n");

    // B30: pi asks to put text in the composer.
    app.handle_chat_event(ChatEvent::Update(ChatUpdate::SetComposerText(
        "from pi".to_owned(),
    )));
    assert_eq!(app.tools.chat.composer.text(), "from pi");
}

#[test]
fn chat_access_mode_picker() {
    let dir = sample_folder("chat-access");
    let config = config_folder("chat-access-config");
    let settings = config.join("pi-chat.json");
    std::fs::write(&settings, "{\n  \"model\": \"keep-me\"\n}\n").unwrap();
    let mut app = app_with(&dir, false);
    app.tools.chat.settings_path = Some(settings.clone());
    app.tools.chat.state_dir = Some(config.join("state"));
    app.show_tool_tab(ToolKind::Chat);
    assert_eq!(app.tools.chat.access_mode, AccessMode::FullAccess);

    let rows: Vec<(&str, &str)> = AccessMode::ALL
        .iter()
        .map(|m| (m.label(), m.description()))
        .collect();
    assert_eq!(
        rows,
        [
            ("Supervised", "Ask before commands and file changes"),
            (
                "Auto-accept edits",
                "Auto-approve edits, ask before other actions"
            ),
            ("Full access", "Allow commands and edits without prompts"),
        ]
    );

    app.press_tool_hit(ToolHit::ChatAccess, 0.0, 0.0, 1);
    assert!(app.tools.chat.access_open);
    paint(&mut app);
    for ix in 0..3 {
        assert!(
            app.hits
                .tools
                .iter()
                .any(|(_, h)| *h == ToolHit::ChatAccessRow(ix))
        );
    }
    shoot_if_asked(&mut app, "chat-access-picker");

    app.press_tool_hit(ToolHit::ChatAccessRow(0), 0.0, 0.0, 1);
    assert!(!app.tools.chat.access_open);
    assert_eq!(app.tools.chat.access_mode, AccessMode::Supervised);
    let access = std::fs::read_to_string(config.join("state/access.json")).unwrap();
    let access: serde_json::Value = serde_json::from_str(&access).unwrap();
    assert_eq!(access["mode"], "supervised");
    let saved = std::fs::read_to_string(&settings).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["access_mode"], "supervised");
    assert_eq!(saved["model"], "keep-me");

    // The next start of Meru reads the saved mode.
    app.tools = ToolsState::default();
    app.tools.chat.settings_path = Some(settings);
    app.show_tool_tab(ToolKind::Chat);
    assert_eq!(app.tools.chat.access_mode, AccessMode::Supervised);
}

// Real pi integration test R1 ------------------------------------------------------------------

/// What the notify callback saw: each tool status and the largest queue.
#[derive(Default)]
struct Seen {
    tools: Vec<(String, String, ToolStatus)>,
    queued: usize,
}

struct Live {
    app: App,
    rx: mpsc::Receiver<ChatUpdate>,
    seen: Arc<std::sync::Mutex<Seen>>,
}

impl Live {
    fn chat(&self) -> Arc<PiChat> {
        self.app.tools.chat.chat.clone().expect("the chat runs")
    }

    fn read<R>(&self, read: impl FnOnce(&ChatSession) -> R) -> R {
        self.chat().read(read)
    }

    /// Feeds the updates to the window and waits until `done` is true.
    fn wait(&mut self, what: &str, secs: u64, done: impl Fn(&ChatSession) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            while let Ok(update) = self.rx.try_recv() {
                self.app.handle_chat_event(ChatEvent::Update(update));
            }
            if self.read(&done) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out: {what}\nrows: {:#?}",
                self.read(transcript_rows)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn send(&mut self, text: &str) {
        self.app.tools.chat.composer.set_text(text);
        assert!(press(&mut self.app, NamedKey::Enter));
        assert_eq!(
            self.app.tools.chat.composer.text(),
            "",
            "the composer empties"
        );
    }

    fn answer_text(&self) -> String {
        self.read(transcript_rows)
            .into_iter()
            .filter_map(|row| match row {
                ChatRow::Text(text) => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn idle(s: &ChatSession) -> bool {
    *s.status() == Status::Idle
}

fn pi_children() -> String {
    let out = std::process::Command::new("pgrep")
        .args(["-P", &std::process::id().to_string(), "-f", "--mode rpc"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
#[ignore = "runs the real pi binary with a real model and costs tokens"]
fn chat_real_pi() {
    let model = std::env::var("MERU_CHAT_TEST_MODEL")
        .expect("set MERU_CHAT_TEST_MODEL=<provider/model> to run the real pi test");
    let (provider, model_id) = model
        .split_once('/')
        .expect("MERU_CHAT_TEST_MODEL has the form <provider/model>");
    let dir = sample_folder("chat-real-pi");
    std::fs::write(dir.join("notes.md"), "The unique word is QUILLMARROW.\n").unwrap();
    std::fs::write(dir.join("src/a.ts"), "export const word = \"TIDEFERN\";\n").unwrap();
    let config = config_folder("chat-real-pi-config");
    let settings = config.join("pi-chat.json");
    // Pi starts with its own default model. Step 1b selects the test model.
    std::fs::write(
        &settings,
        serde_json::to_string_pretty(&serde_json::json!({
            "auto_session_titles": false,
        }))
        .unwrap(),
    )
    .unwrap();

    // No file is open in a tab: the mention list finds the files through the file index.
    let mut app = app_with(&dir, false);
    app.tools.chat.settings_path = Some(settings.clone());
    app.tools.chat.state_dir = Some(config.join("state"));
    app.tools.chat.env = Some(pi_chat_core::launch::login_shell_env());
    app.show_tool_tab(ToolKind::Chat);

    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let seen = Arc::new(std::sync::Mutex::new(Seen::default()));
    let weak: Arc<std::sync::OnceLock<std::sync::Weak<PiChat>>> = Arc::default();
    let notify = {
        let (seen, weak) = (Arc::clone(&seen), Arc::clone(&weak));
        Arc::new(move |update: ChatUpdate| {
            if let Some(chat) = weak.get().and_then(std::sync::Weak::upgrade) {
                let rows = chat.read(|s| (transcript_rows(s), s.queued()));
                let mut seen = seen.lock().unwrap();
                seen.queued = seen.queued.max(rows.1);
                for row in rows.0 {
                    if let ChatRow::Tool {
                        name,
                        summary,
                        status,
                    } = row
                    {
                        let entry = (name, summary, status);
                        if !seen.tools.contains(&entry) {
                            seen.tools.push(entry);
                        }
                    }
                }
            }
            let _ = tx.lock().unwrap().send(update);
        })
    };
    app.chat_start(dir.clone(), notify);
    let mut live = Live { app, rx, seen };
    weak.set(Arc::downgrade(&live.chat())).ok();

    // Step 1: "Starting pi…" changes to "Ready".
    assert_eq!(live.app.tools.chat.status_label(), "Starting pi…");
    live.wait("pi is ready", 60, idle);
    assert_eq!(live.app.tools.chat.status_label(), "Ready");
    eprintln!("R1 step 1: ready");

    // Step 1b: the model picker lists the models of pi and selects the test model with Enter.
    live.wait("pi reports its models", 30, |s| !s.models().is_empty());
    let before = live.read(|s| s.model().map(|m| format!("{}/{}", m.provider, m.id)));
    live.app.press_tool_hit(ToolHit::ChatModel, 0.0, 0.0, 1);
    assert!(live.app.tools.chat.model_open);
    live.wait("pi reports its models again", 30, |s| {
        !s.models().is_empty()
    });
    let count = live.read(|s| s.models().len());
    let rows = live.app.tools.chat.model_rows();
    assert!(
        rows.iter()
            .any(|r| r.model.provider == provider && r.model.id == model_id),
        "pi lists {model}: {} models",
        rows.len()
    );
    paint(&mut live.app);
    assert!(
        live.app
            .hits
            .tools
            .iter()
            .any(|(_, h)| matches!(h, ToolHit::ChatModelRow(_)))
    );
    type_text(&mut live.app, model_id);
    while live.app.tools.chat.model_rows()[live.app.tools.chat.model_selected]
        .model
        .provider
        != provider
        || live.app.tools.chat.model_rows()[live.app.tools.chat.model_selected]
            .model
            .id
            != model_id
    {
        query_key(&mut live.app, NamedKey::ArrowDown);
    }
    assert!(query_key(&mut live.app, NamedKey::Enter));
    assert!(!live.app.tools.chat.model_open);
    live.wait("pi uses the test model", 30, |s| {
        s.model()
            .is_some_and(|m| m.provider == provider && m.id == model_id)
    });
    assert_eq!(live.app.tools.chat.model_label(), model_id);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(saved["provider"], provider);
    assert_eq!(saved["model"], model_id);
    assert_eq!(saved["auto_session_titles"], false);
    eprintln!("R1 step 1b: {count} models, the model was {before:?}, now {model}");

    // Step 1c: the star of the test model makes it a favorite.
    live.app.press_tool_hit(ToolHit::ChatModel, 0.0, 0.0, 1);
    let ix = (live.app.tools.chat.model_rows().iter())
        .position(|r| r.model.provider == provider && r.model.id == model_id)
        .unwrap();
    live.app
        .press_tool_hit(ToolHit::ChatModelStar(ix), 0.0, 0.0, 1);
    assert!(live.app.tools.chat.model_open);
    assert_eq!(
        read_json(&settings)["favorite_models"],
        serde_json::json!([model])
    );
    let items = live.app.tools.chat.model_items();
    assert!(matches!(items[0], ModelListItem::Header("FAVORITES")));
    assert!(
        matches!(&items[1], ModelListItem::Row(r) if r.model.provider == provider && r.model.id == model_id && r.active)
    );
    query_key(&mut live.app, NamedKey::Escape);
    eprintln!("R1 step 1c: {model} is a favorite");

    // Step 1d: pi reports the thinking levels of the test model; "high" applies at once.
    live.wait("pi reports the thinking levels", 30, |s| {
        !s.thinking_levels().is_empty()
    });
    let levels = live.app.tools.chat.thinking_rows();
    let reported = live.read(|s| s.thinking_levels().to_vec());
    assert_eq!(levels, reported);
    live.app.press_tool_hit(ToolHit::ChatThinking, 0.0, 0.0, 1);
    assert!(live.app.tools.chat.thinking_open);
    let high = levels
        .iter()
        .position(|l| l == "high")
        .unwrap_or_else(|| panic!("{model} has the level high: {levels:?}"));
    live.app
        .press_tool_hit(ToolHit::ChatThinkingRow(high), 0.0, 0.0, 1);
    live.wait("pi uses the level high", 30, |s| {
        s.thinking_level() == Some("high")
    });
    assert_eq!(live.app.tools.chat.thinking_button_label(), "High");
    assert_eq!(read_json(&settings)["thinking_level"], "high");
    assert_eq!(read_json(&settings)["model"], model_id);
    eprintln!("R1 step 1d: the levels are {levels:?}, and pi uses high");

    // Step 2: a bash tool row goes from running to done, and the answer streams in.
    live.send("Use the bash tool to run `ls`, then reply with the single word FINISHED.");
    live.wait("the first turn starts", 60, |s| !s.entries().is_empty());
    live.wait("the first turn ends", 240, |s| {
        idle(s)
            && s.entries()
                .iter()
                .any(|e| matches!(e, pi_chat_core::session::Entry::Assistant(_)))
    });
    let rows = live.read(transcript_rows);
    assert!(
        matches!(&rows[0], ChatRow::User(t) if t.contains("FINISHED")),
        "{rows:#?}"
    );
    assert!(rows.contains(&ChatRow::Agent), "{rows:#?}");
    assert!(
        rows.iter().any(
            |r| matches!(r, ChatRow::Tool { name, status: ToolStatus::Done, .. } if name == "bash")
        ),
        "{rows:#?}"
    );
    assert!(live.answer_text().contains("FINISHED"), "{rows:#?}");
    {
        let seen = live.seen.lock().unwrap();
        assert!(
            seen.tools
                .iter()
                .any(|(n, _, s)| n == "bash"
                    && matches!(s, ToolStatus::Running | ToolStatus::Pending)),
            "the bash row showed running: {:?}",
            seen.tools
        );
    }
    eprintln!("R1 step 2: {rows:#?}");

    // Step 3: a mention of notes.md, which no tab has open; pi reads the file.
    assert!(live.app.editor.documents.iter().all(|d| d.path.is_none()));
    type_text(&mut live.app, "@not");
    let mention = live.app.tools.chat.mention.clone().expect("the list opens");
    assert_eq!(mention.items[mention.matches[0]].path, "notes.md");
    assert!(press(&mut live.app, NamedKey::Enter));
    type_text(&mut live.app, "Reply with the unique word in that file.");
    let sent = live.app.tools.chat.composer.text().to_owned();
    assert!(sent.starts_with("@notes.md "), "{sent}");
    assert!(!sent.contains("QUILLMARROW"));
    // B39: a query without a match closes on the first Enter, and the second Enter sends.
    type_text(&mut live.app, " @zzzz");
    assert!(press(&mut live.app, NamedKey::Enter));
    assert!(live.app.tools.chat.mention.is_none());
    let sent = live.app.tools.chat.composer.text().to_owned();
    let before = live.read(|s| s.entries().len());
    assert!(press(&mut live.app, NamedKey::Enter));
    assert_eq!(live.app.tools.chat.composer.text(), "");
    live.wait("the mention turn starts", 60, |s| {
        s.entries().len() > before
    });
    live.wait("the mention turn ends", 240, idle);
    let user = live.read(|s| {
        s.entries().iter().rev().find_map(|e| match e {
            pi_chat_core::session::Entry::User(t) => Some(t.clone()),
            _ => None,
        })
    });
    assert_eq!(
        user.as_deref(),
        Some(sent.as_str()),
        "the sent text equals the composer text"
    );
    assert!(
        live.answer_text().contains("QUILLMARROW"),
        "{:#?}",
        live.read(transcript_rows)
    );
    eprintln!("R1 step 3: the answer names the word of notes.md");

    // Step 4: stop a long tool call, start a new session, and send while a turn runs.
    live.send("Run `sleep 30` with the bash tool.");
    live.wait("sleep runs", 120, |s| {
        transcript_rows(s).iter().any(|r| {
            matches!(r, ChatRow::Tool { summary, status: ToolStatus::Running, .. } if summary.contains("sleep"))
        })
    });
    let stopped_at = Instant::now();
    assert!(press(&mut live.app, NamedKey::Escape));
    live.wait("the turn stops", 10, idle);
    assert!(stopped_at.elapsed() < Duration::from_secs(10));
    assert_eq!(live.app.tools.chat.status_label(), "Ready");
    live.app.press_tool_hit(ToolHit::ChatNew, 0.0, 0.0, 1);
    live.wait("the new session is empty", 30, |s| s.entries().is_empty());
    // B8b: the new session keeps the selected model.
    live.wait("the new session keeps the test model", 30, |s| {
        s.model()
            .is_some_and(|m| m.provider == provider && m.id == model_id)
    });
    live.send("Run `sleep 8` with the bash tool, then reply with the single word DONE.");
    live.wait("the second sleep runs", 120, |s| {
        transcript_rows(s).iter().any(|r| {
            matches!(r, ChatRow::Tool { summary, status: ToolStatus::Running, .. } if summary.contains("sleep"))
        })
    });
    assert!(live.read(ChatSession::is_running));
    live.send("Also include the word STEERED in your reply.");
    live.wait("the steered turn ends", 240, |s| {
        idle(s)
            && transcript_rows(s)
                .iter()
                .filter(|r| matches!(r, ChatRow::User(_)))
                .count()
                >= 2
    });
    let rows = live.read(transcript_rows);
    let users: Vec<&ChatRow> = rows
        .iter()
        .filter(|r| matches!(r, ChatRow::User(_)))
        .collect();
    assert!(
        matches!(users[1], ChatRow::User(t) if t.contains("STEERED")),
        "{rows:#?}"
    );
    eprintln!(
        "R1 step 4: queued at most {}",
        live.seen.lock().unwrap().queued
    );

    // Step 5: Supervised without a restart; deny a real guard question.
    let pid = live.chat().runtime_info().unwrap().pid;
    live.app
        .press_tool_hit(ToolHit::ChatAccessRow(0), 0.0, 0.0, 1);
    assert_eq!(
        live.chat().runtime_info().unwrap().pid,
        pid,
        "pi did not restart"
    );
    live.send("Use the write tool to create the file created.txt with the text hi. Do not use any other tool.");
    live.wait("the guard asks", 180, |s| {
        matches!(s.dialog().map(|d| &d.kind), Some(DialogKind::Guard { .. }))
    });
    let dialog = live.read(|s| s.dialog().cloned()).unwrap();
    let buttons = crate::app::tools::chat::dialog_buttons(&dialog);
    let labels: Vec<&str> = buttons.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["Allow once", "Always allow this tool", "Deny"]);
    paint(&mut live.app);
    assert!(
        live.app
            .hits
            .tools
            .iter()
            .any(|(_, h)| *h == ToolHit::ChatDialogButton(2))
    );
    live.app
        .press_tool_hit(ToolHit::ChatDialogButton(2), 0.0, 0.0, 1);
    live.wait("the denied turn ends", 240, |s| {
        idle(s) && s.dialog().is_none()
    });
    assert!(!dir.join("created.txt").exists());
    // B25: Escape in the composer cancels a real guard question.
    live.send("Use the write tool to create the file second.txt with the text hi. Do not use any other tool.");
    live.wait("the guard asks again", 180, |s| {
        matches!(s.dialog().map(|d| &d.kind), Some(DialogKind::Guard { .. }))
    });
    assert!(press(&mut live.app, NamedKey::Escape));
    assert!(live.read(|s| s.dialog().is_none()));
    live.wait("the cancelled turn ends", 240, idle);
    assert!(!dir.join("second.txt").exists());
    live.app
        .press_tool_hit(ToolHit::ChatAccessRow(2), 0.0, 0.0, 1);
    eprintln!("R1 step 5: denied and cancelled");

    // Step 6: dropping the chat stops pi.
    let Live { app, .. } = live;
    drop(app);
    let deadline = Instant::now() + Duration::from_secs(5);
    while process_alive(pid) || !pi_children().is_empty() {
        assert!(
            Instant::now() < deadline,
            "pi still runs: {}",
            pi_children()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("R1 step 6: no pi process stays");

    // Step 7: a pi binary that does not exist shows the reason and Restart.
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Chat);
    let chat = start_missing_pi(&mut app, &dir, &config_folder("chat-real-pi-missing"));
    assert!(
        matches!(chat.read(|s| s.status().clone()), Status::Stopped(r) if r.contains("could not find"))
    );
    paint(&mut app);
    assert!(
        app.hits
            .tools
            .iter()
            .any(|(_, h)| *h == ToolHit::ChatRestart)
    );
    assert_eq!(app.tools.chat.status_label(), "Stopped");
    eprintln!("R1 step 7: the stop bar shows the reason");
}
