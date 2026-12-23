//! Window-level tests for the Agent chat panel, and the real pi test R1.
//!
//! The windows of these tests have no event proxy, so they never start pi by themselves.
//! A test that needs a chat object starts `PiChat` with a pi binary that does not exist: the
//! real start code runs and stops with its error, and no process starts. Only `chat_real_pi`
//! (ignored by default) starts the real pi.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use pi_chat_core::session::{ChatSession, DialogKind, Status, ToolStatus};
use pi_chat_core::settings::AccessMode;
use pi_chat_core::{ChatUpdate, PiChat};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use super::*;
use crate::app::tools::chat::{ChatEvent, ChatRow, transcript_rows};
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

    // Status-bar button.
    paint(&mut app);
    let rect = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Chat)
        .expect("the Agent button is in the status bar")
        .0;
    click(&mut app, center_of(rect));
    assert!(app.tool_tab_shown(ToolKind::Chat));
    paint(&mut app);
    click(&mut app, center_of(rect));
    assert!(!app.tool_tab_shown(ToolKind::Chat));

    // Panel tab strip.
    app.show_aux_tab(AuxTab::Chat);
    assert!(app.tool_tab_shown(ToolKind::Chat));
    assert!(
        app.aux_tabs_in(app.aux_tab_dock(AuxTab::Chat))
            .contains(&AuxTab::Chat)
    );
    app.close_aux_tab(AuxTab::Chat);
    assert!(!app.tool_open(ToolKind::Chat));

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

    app.set_aux_tab_pinned(AuxTab::Chat, true);
    assert!(app.state.pinned_tools.contains(&"chat".to_owned()));
    app.tools = ToolsState::default();
    app.restore_pinned_tools();
    assert!(app.tool_open(ToolKind::Chat));
    assert!(app.tools.dock(ToolKind::Chat).pinned);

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
    app.close_tool_tab(ToolKind::Chat);
    assert!(!app.tool_open(ToolKind::Chat));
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
    // The projects, then the front pane (short.rs), then the other pane (a.txt). The untitled
    // document is left out, and short.rs shows one time.
    let expected = vec![
        (name(&dir), "Project"),
        (name(&extra), "Project"),
        ("short.rs".to_owned(), "File"),
        ("a.txt".to_owned(), "File"),
    ];
    assert_eq!(rows, expected);
    assert_eq!(mention.items[0].path, "./");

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
    std::fs::write(
        &settings,
        serde_json::to_string_pretty(&serde_json::json!({
            "provider": provider,
            "model": model_id,
            "auto_session_titles": false,
        }))
        .unwrap(),
    )
    .unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("notes.md"));
    app.open_path(&dir.join("src/a.ts"));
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

    // Step 3: a mention of notes.md; pi reads the file.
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
