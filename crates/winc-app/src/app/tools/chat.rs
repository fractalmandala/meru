//! Agent chat: runs the pi coding agent (`pi --mode rpc`) in the open folder through
//! `pi_chat_core`, with `@` mentions of the files, folders, and projects of the workspace.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_render::Rect;
use pi_chat_core::attachments::fuzzy_filter;
use pi_chat_core::chat::Notify;
use pi_chat_core::client::UiResponse;
use pi_chat_core::modes;
use pi_chat_core::protocol::PiModel;
use pi_chat_core::session::{
    Block, ChatSession, DialogKind, Entry, NoticeKind, SendBehavior, Status, ToolStatus, UiDialog,
};
use pi_chat_core::settings::{AccessMode, ThinkingLevel, model_key};
use pi_chat_core::{ChatUpdate, PiChat, PiChatSettings, StartOptions};
use winc_editor::FileIndex;
use winit::keyboard::{Key, NamedKey};

use super::{ToolFocus, ToolHit, ToolKind};
use crate::app::{App, Focus, UserEvent};
use crate::field::TextField;

/// Environment variable that names another pi chat configuration file.
pub const SETTINGS_ENV: &str = "MERU_PI_CHAT_SETTINGS";
/// Most rows that the mention list keeps after filtering.
pub const MENTION_LIMIT: usize = 50;
/// Rows that the mention list shows at one time.
pub const MENTION_VISIBLE: usize = 8;

/// Background results for the chat of one window.
#[derive(Debug)]
pub enum ChatEvent {
    /// A change reported by `PiChat`.
    Update(ChatUpdate),
    /// The login-shell environment for pi.
    EnvReady(Vec<(String, String)>),
}

/// Where the chat can run for the root folder of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatPlace {
    /// The window has no open folder.
    NoFolder,
    /// The open folder is on a remote host.
    Remote,
    /// A local open folder: the chat folder.
    Local(PathBuf),
}

/// Gives the chat place for the root folder `root`.
pub fn chat_place(root: Option<&Path>) -> ChatPlace {
    match root {
        None => ChatPlace::NoFolder,
        Some(path) if winc_backend::is_remote(path) => ChatPlace::Remote,
        Some(path) => ChatPlace::Local(path.to_path_buf()),
    }
}

/// The pi chat configuration file: `override_path` if set, else `pi-chat.json` next to `config`.
pub fn chat_settings_path_with(
    override_path: Option<PathBuf>,
    config: Option<PathBuf>,
) -> Option<PathBuf> {
    override_path
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| config.map(|config| config.with_file_name("pi-chat.json")))
}

/// The pi chat configuration file: `MERU_PI_CHAT_SETTINGS`, else `pi-chat.json` in the
/// Meru configuration folder.
pub fn chat_settings_path() -> Option<PathBuf> {
    chat_settings_path_with(
        std::env::var_os(SETTINGS_ENV).map(PathBuf::from),
        winc_config::config_path(),
    )
}

/// Reads the pi chat configuration at `path`; a missing or bad file gives the defaults.
pub fn load_chat_settings(path: Option<&Path>) -> PiChatSettings {
    path.and_then(|path| PiChatSettings::load(path).ok())
        .unwrap_or_default()
}

/// Writes `mode` to the `access_mode` field of the configuration at `path` and keeps the
/// other fields as they are.
pub fn save_access_mode(path: &Path, mode: AccessMode) -> std::io::Result<()> {
    let mode = serde_json::to_value(mode).map_err(std::io::Error::other)?;
    save_settings_fields(path, &[("access_mode", mode)])
}

/// Writes `provider` and `model` of `model` to the configuration at `path` and keeps the other
/// fields as they are.
pub fn save_model(path: &Path, model: &PiModel) -> std::io::Result<()> {
    save_settings_fields(
        path,
        &[
            ("provider", serde_json::json!(model.provider)),
            ("model", serde_json::json!(model.id)),
        ],
    )
}

/// Writes `fields` to the configuration at `path` and keeps the other fields as they are.
#[allow(
    clippy::disallowed_methods,
    reason = "pi-chat.json is a local file of this machine"
)]
pub(crate) fn save_settings_fields(
    path: &Path,
    fields: &[(&str, serde_json::Value)],
) -> std::io::Result<()> {
    let mut value: serde_json::Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    for (key, field) in fields {
        value[*key] = field.clone();
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(&value).map_err(std::io::Error::other)? + "\n";
    std::fs::write(path, body)
}

/// Height of a model row in the model popover.
pub const MODEL_ROW_H: f32 = 40.0;
/// Height of a group header in the model popover.
pub const MODEL_HEADER_H: f32 = 22.0;

/// The filter of a chip in the model popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChipFilter {
    /// The favorite models.
    Favorites,
    /// The models of one provider.
    Provider(String),
}

/// One chip of the model popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChip {
    /// "Favorites" or the provider name.
    pub label: String,
    /// The number of models of the chip, without the query.
    pub count: usize,
    /// The models that the chip shows.
    pub filter: ChipFilter,
}

impl ModelChip {
    /// The text of the chip, for example "anthropic 12".
    pub fn text(&self) -> String {
        format!("{} {}", self.label, self.count)
    }
}

/// One model row of the model popover.
#[derive(Debug, Clone)]
pub struct ModelRow {
    /// Line 1: the name that pi reports, else the model ID.
    pub name: String,
    /// Line 2: the provider, the context window, and "reasoning".
    pub meta: String,
    /// The letter of the tile: the first letter of the provider, in upper case.
    pub letter: String,
    /// The model that a click selects.
    pub model: PiModel,
    /// The model is a favorite of `pi-chat.json`.
    pub favorite: bool,
    /// The model of the session (the filled background and the check mark).
    pub active: bool,
}

/// One item of the model list: a group header or a model row.
#[derive(Debug, Clone)]
pub enum ModelListItem {
    /// "FAVORITES" or "ALL MODELS".
    Header(&'static str),
    /// A model row.
    Row(ModelRow),
}

impl ModelListItem {
    /// The height of the item in the list.
    pub const fn height(&self) -> f32 {
        match self {
            Self::Header(_) => MODEL_HEADER_H,
            Self::Row(_) => MODEL_ROW_H,
        }
    }
}

fn is_favorite(favorites: &[String], model: &PiModel) -> bool {
    favorites.contains(&model_key(&model.provider, &model.id))
}

/// The row of `model`.
pub fn model_row(model: &PiModel, favorites: &[String], active: Option<&PiModel>) -> ModelRow {
    let mut meta = vec![model.provider.clone()];
    meta.extend(model.context_label());
    if model.reasoning {
        meta.push("reasoning".to_owned());
    }
    ModelRow {
        name: model.label(),
        meta: meta.join(" · "),
        letter: (model.provider.chars().next())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default(),
        model: model.clone(),
        favorite: is_favorite(favorites, model),
        active: active.is_some_and(|a| a.provider == model.provider && a.id == model.id),
    }
}

/// The chips of the model popover: "Favorites" first, then one chip for each provider in
/// alphabetical order.
pub fn model_chips(models: &[PiModel], favorites: &[String]) -> Vec<ModelChip> {
    let mut providers: std::collections::BTreeMap<&str, usize> = Default::default();
    for model in models {
        *providers.entry(model.provider.as_str()).or_default() += 1;
    }
    let favorite_count = models
        .iter()
        .filter(|model| favorites.contains(&model_key(&model.provider, &model.id)))
        .count();
    let mut chips = vec![ModelChip {
        label: "Favorites".to_owned(),
        count: favorite_count,
        filter: ChipFilter::Favorites,
    }];
    chips.extend(providers.into_iter().map(|(provider, count)| ModelChip {
        label: provider.to_owned(),
        count,
        filter: ChipFilter::Provider(provider.to_owned()),
    }));
    chips
}

/// The items of the model list for `query` and `chip`. Each word of `query` must be in the
/// name, the ID, or the provider (upper and lower case are the same). When a favorite shows,
/// the favorites come first under "FAVORITES", and the other models under "ALL MODELS".
pub fn model_list(
    models: &[PiModel],
    favorites: &[String],
    active: Option<&PiModel>,
    query: &str,
    chip: Option<&ChipFilter>,
) -> Vec<ModelListItem> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let rows: Vec<ModelRow> = models
        .iter()
        .filter(|model| match chip {
            None => true,
            Some(ChipFilter::Favorites) => is_favorite(favorites, model),
            Some(ChipFilter::Provider(provider)) => model.provider == *provider,
        })
        .filter(|model| {
            let text =
                format!("{}\n{}\n{}", model.label(), model.id, model.provider).to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .map(|model| model_row(model, favorites, active))
        .collect();
    let (favorite, other): (Vec<ModelRow>, Vec<ModelRow>) =
        rows.into_iter().partition(|row| row.favorite);
    if favorite.is_empty() {
        return other.into_iter().map(ModelListItem::Row).collect();
    }
    let mut items = vec![ModelListItem::Header("FAVORITES")];
    items.extend(favorite.into_iter().map(ModelListItem::Row));
    if !other.is_empty() {
        items.push(ModelListItem::Header("ALL MODELS"));
        items.extend(other.into_iter().map(ModelListItem::Row));
    }
    items
}

/// The rows of `items`, without the headers.
pub fn list_rows(items: Vec<ModelListItem>) -> Vec<ModelRow> {
    items
        .into_iter()
        .filter_map(|item| match item {
            ModelListItem::Row(row) => Some(row),
            ModelListItem::Header(_) => None,
        })
        .collect()
}

/// The top of the row at index `row` (headers not counted) in the content of `items`, and the
/// height of the content.
pub fn model_row_top(items: &[ModelListItem], row: usize) -> (f32, f32) {
    let mut y = 0.0;
    let mut top = 0.0;
    let mut seen = 0;
    for item in items {
        if matches!(item, ModelListItem::Row(_)) {
            if seen == row {
                top = y;
            }
            seen += 1;
        }
        y += item.height();
    }
    (top, y)
}

/// The note of an empty model list.
pub fn model_list_note(
    running: bool,
    models: &[PiModel],
    favorites: &[String],
    chip: Option<&ChipFilter>,
) -> &'static str {
    if !running {
        "Pi does not run yet."
    } else if models.is_empty() {
        "Pi reports no models."
    } else if chip == Some(&ChipFilter::Favorites)
        && !models.iter().any(|m| is_favorite(favorites, m))
    {
        "No favorite models. Click a star to add one."
    } else {
        "No model matches."
    }
}

/// The text of the footer row of the model popover.
pub fn model_count_label(rows: usize) -> String {
    if rows == 1 {
        "1 model".to_owned()
    } else {
        format!("{rows} models")
    }
}

/// The label of a thinking level as pi names it ("low" gives "Low").
pub fn thinking_label(level: &str) -> String {
    ThinkingLevel::ALL
        .iter()
        .find(|l| l.wire() == Some(level))
        .map_or_else(
            || {
                let mut chars = level.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            },
            |l| l.label().to_owned(),
        )
}

/// The rows of the thinking level list: the levels that pi reports, else the levels of
/// [`ThinkingLevel::ALL`] without "Model default".
pub fn thinking_rows(reported: &[String]) -> Vec<String> {
    if !reported.is_empty() {
        return reported.to_vec();
    }
    ThinkingLevel::ALL
        .iter()
        .filter_map(|level| level.wire().map(str::to_owned))
        .collect()
}

/// Kind of a mention row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentionKind {
    /// A folder of the workspace: the open folder or an attached folder.
    Project,
    /// A folder that holds at least one file of the file index.
    Folder,
    /// A file of the file index, or an open file.
    File,
}

impl MentionKind {
    /// Label of the kind in a row.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Folder => "Folder",
            Self::File => "File",
        }
    }
}

/// One row of the mention list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionItem {
    /// File or folder name.
    pub name: String,
    /// Project or file.
    pub kind: MentionKind,
    /// The path of the reference, without `@` and quotes.
    pub path: String,
    /// The text that goes into the message.
    pub reference: String,
}

/// The open mention list.
#[derive(Debug, Clone, Default)]
pub struct MentionState {
    /// Byte offset of the `@` in the composer.
    pub at: usize,
    /// The query that `matches` belongs to.
    pub query: String,
    /// The rows for the query.
    pub items: Vec<MentionItem>,
    /// Indexes into `items` that match the query, best first.
    pub matches: Vec<usize>,
    /// Selected index into `matches`.
    pub selected: usize,
    /// First visible index into `matches`.
    pub first: usize,
    /// The file index is not ready: the rows are the open files and the projects only.
    pub indexing: bool,
    /// The folders of the file index, made once for each table of the index.
    pub folders: Option<Vec<PathBuf>>,
}

impl MentionState {
    /// Moves the selection by one row, with wrap, and keeps it in view.
    pub fn move_selection(&mut self, down: bool) {
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        self.selected = if down {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + MENTION_VISIBLE {
            self.first = self.selected + 1 - MENTION_VISIBLE;
        }
    }

    /// Shows `items` for `query`, all of them, and selects the first row.
    fn set_rows(&mut self, query: &str, items: Vec<MentionItem>) {
        self.query = query.to_owned();
        self.matches = (0..items.len()).collect();
        self.items = items;
        self.selected = 0;
        self.first = 0;
    }
}

/// Byte offset of the `@` that starts a mention before `caret`, if there is one.
///
/// The `@` must be at the start of the text or after a space, a tab, or a new line, and the
/// query between it and the caret has no white space.
pub fn mention_start(text: &str, caret: usize) -> Option<usize> {
    let before = text.get(..caret.min(text.len()))?;
    let at = before.rfind(|c: char| c == '@' || c.is_whitespace())?;
    if !before[at..].starts_with('@') {
        return None;
    }
    match before[..at].chars().next_back() {
        None | Some(' ' | '\t' | '\n') => Some(at),
        _ => None,
    }
}

fn reference_path(folder: &Path, path: &Path, dir: bool) -> String {
    match path.strip_prefix(folder) {
        Ok(relative) if relative.as_os_str().is_empty() => "./".to_owned(),
        Ok(relative) => {
            let parts: Vec<String> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let mut text = parts.join("/");
            if dir {
                text.push('/');
            }
            text
        }
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// The row for `path` of kind `kind`, with its reference relative to the chat folder `folder`.
pub fn mention_item(folder: &Path, path: &Path, kind: MentionKind) -> MentionItem {
    let path_text = reference_path(folder, path, kind != MentionKind::File);
    let reference = if path_text.chars().any(char::is_whitespace) {
        format!("@\"{path_text}\"")
    } else {
        format!("@{path_text}")
    };
    MentionItem {
        name: path.file_name().map_or_else(
            || path.to_string_lossy().into_owned(),
            |name| name.to_string_lossy().into_owned(),
        ),
        kind,
        path: path_text,
        reference,
    }
}

/// The rows of the mention list for an empty query: the open files first, then the projects.
pub fn mention_items(folder: &Path, projects: &[PathBuf], files: &[PathBuf]) -> Vec<MentionItem> {
    let files = files
        .iter()
        .map(|path| mention_item(folder, path, MentionKind::File));
    let projects = projects
        .iter()
        .map(|path| mention_item(folder, path, MentionKind::Project));
    files.chain(projects).collect()
}

/// Indexes of the rows that match `query`, best first, at most [`MENTION_LIMIT`]. The chat
/// folder itself (`./`) matches by its name.
pub fn filter_mentions(items: &[MentionItem], query: &str) -> Vec<usize> {
    let paths: Vec<String> = items
        .iter()
        .map(|item| match item.path.as_str() {
            "./" => item.name.clone(),
            path => path.to_owned(),
        })
        .collect();
    fuzzy_filter(&paths, query, MENTION_LIMIT)
        .into_iter()
        .filter_map(|found| paths.iter().position(|path| std::ptr::eq(path, found)))
        .collect()
}

/// The folders that hold at least one file of `index`, except the folders in `projects`.
pub fn index_folders(index: &FileIndex, projects: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut folders = Vec::new();
    let mut last = String::new();
    for i in 0..index.len() {
        let Some(file) = index.file(i) else {
            continue;
        };
        let dirs = &file.path[..file.path.len() - file.name.len()];
        if dirs == last {
            continue;
        }
        last = dirs.to_owned();
        let Some(absolute) = index.absolute(i) else {
            continue;
        };
        for (end, _) in dirs.match_indices('/') {
            if !seen.insert(dirs[..end].to_owned()) {
                continue;
            }
            // Each `/` from `end` on is one level between the file and this folder.
            let up = dirs[end..].matches('/').count();
            if let Some(path) = absolute.ancestors().nth(up)
                && !projects.iter().any(|project| project == path)
            {
                folders.push(path.to_path_buf());
            }
        }
    }
    folders
}

/// The rows of the mention list for a query that is not empty, with the matching of Quick
/// Open: the open files that match, then the other files and the folders, then the projects.
pub fn index_mentions(
    index: &mut FileIndex,
    folder: &Path,
    query: &str,
    projects: &[PathBuf],
    files: &[PathBuf],
    folders: &[PathBuf],
) -> Vec<MentionItem> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let opened = index.search_among(query, files.iter().map(PathBuf::as_path));
    paths.extend(opened.into_iter().filter_map(|i| index.absolute(i)));
    // Open files outside the workspace are not in the index.
    let outside: Vec<PathBuf> = (files.iter())
        .filter(|path| index.indexed(path).is_none())
        .cloned()
        .collect();
    let outside_items = mention_items(folder, &[], &outside);
    for ix in filter_mentions(&outside_items, query) {
        paths.push(outside[ix].clone());
    }
    let open_count = paths.len();
    let candidates: Vec<&Path> = files.iter().chain(folders).map(PathBuf::as_path).collect();
    let all = index.search_with_opened(query, candidates.into_iter());
    for path in all.into_iter().filter_map(|i| index.absolute(i)) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let project_items: Vec<MentionItem> = projects
        .iter()
        .map(|path| mention_item(folder, path, MentionKind::Project))
        .collect();
    let project_matches = filter_mentions(&project_items, query);
    paths.truncate(MENTION_LIMIT.saturating_sub(project_matches.len()));
    let folder_set: HashSet<&Path> = folders.iter().map(PathBuf::as_path).collect();
    let mut items: Vec<MentionItem> = paths
        .iter()
        .enumerate()
        .map(|(ix, path)| {
            let kind = if ix >= open_count && folder_set.contains(path.as_path()) {
                MentionKind::Folder
            } else {
                MentionKind::File
            };
            mention_item(folder, path, kind)
        })
        .collect();
    items.extend(
        project_matches
            .into_iter()
            .map(|ix| project_items[ix].clone()),
    );
    items
}

/// Replaces the `@` at `at` and the query up to the caret with `reference` and one space.
pub fn insert_mention(field: &mut TextField, at: usize, reference: &str) {
    let caret = field.caret();
    field.set_caret(at, false);
    field.set_caret(caret, true);
    field.insert(&format!("{reference} "));
}

/// One row of the transcript, before the view wraps it.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatRow {
    /// A user message.
    User(String),
    /// The label of an agent answer.
    Agent,
    /// Text of an agent answer.
    Text(String),
    /// A thinking block.
    Thinking,
    /// A tool call.
    Tool {
        /// Tool name.
        name: String,
        /// The command or the path.
        summary: String,
        /// Running, done, or failed.
        status: ToolStatus,
    },
    /// The error of an agent answer.
    Error(String),
    /// A notice line.
    Notice(NoticeKind, String),
}

/// Turns the entries of `session` into transcript rows.
pub fn transcript_rows(session: &ChatSession) -> Vec<ChatRow> {
    let mut rows = Vec::new();
    for entry in session.entries() {
        match entry {
            Entry::User(text) => rows.push(ChatRow::User(text.clone())),
            Entry::Assistant(answer) => {
                rows.push(ChatRow::Agent);
                for block in answer.blocks.values() {
                    match block {
                        Block::Text(text) if text.trim().is_empty() => {}
                        Block::Text(text) => rows.push(ChatRow::Text(text.clone())),
                        Block::Thinking(_) => rows.push(ChatRow::Thinking),
                        Block::Tool(id) => {
                            if let Some(tool) = session.tool(id) {
                                rows.push(ChatRow::Tool {
                                    name: tool.name.clone(),
                                    summary: tool.summary.clone(),
                                    status: tool.status,
                                });
                            }
                        }
                    }
                }
                if let Some(error) = &answer.error {
                    rows.push(ChatRow::Error(error.clone()));
                }
            }
            Entry::Notice(kind, text) => rows.push(ChatRow::Notice(*kind, text.clone())),
        }
    }
    rows
}

/// Label of a tool status in a tool row.
pub const fn tool_status_label(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending | ToolStatus::Running => "running",
        ToolStatus::Done => "done",
        ToolStatus::Failed => "failed",
    }
}

/// The buttons of a dialog and the answer of each one.
pub fn dialog_buttons(dialog: &UiDialog) -> Vec<(String, UiResponse)> {
    match &dialog.kind {
        DialogKind::Select(options) | DialogKind::Guard { options, .. } => options
            .iter()
            .map(|option| (option.clone(), UiResponse::Value(option.clone())))
            .collect(),
        DialogKind::Confirm => vec![
            ("Yes".to_owned(), UiResponse::Confirmed(true)),
            ("No".to_owned(), UiResponse::Confirmed(false)),
        ],
        DialogKind::Text => Vec::new(),
    }
}

/// State of the Agent chat panel of one window.
pub struct ChatState {
    /// The running chat, if pi was started.
    pub chat: Option<Arc<PiChat>>,
    /// The chat folder of `chat`.
    pub folder: Option<PathBuf>,
    /// The login-shell environment for pi, once read.
    pub env: Option<Vec<(String, String)>>,
    /// The login-shell environment is being read.
    pub env_pending: bool,
    /// The message box.
    pub composer: TextField,
    /// Scroll offset of the transcript.
    pub scroll: f32,
    /// Largest scroll offset of the transcript.
    pub max_scroll: f32,
    /// The transcript shows its last line.
    pub at_bottom: bool,
    /// The open mention list.
    pub mention: Option<MentionState>,
    /// The saved session that Restart opens again.
    pub last_session: Option<PathBuf>,
    /// The access mode picker is open.
    pub access_open: bool,
    /// The active access mode.
    pub access_mode: AccessMode,
    /// The access mode was read from the configuration file.
    pub access_loaded: bool,
    /// The model picker is open.
    pub model_open: bool,
    /// The query field of the model picker.
    pub model_query: TextField,
    /// Selected row of the model picker: an index into the rows, without the headers.
    pub model_selected: usize,
    /// The active chip of the model popover.
    pub model_chip: Option<ChipFilter>,
    /// Scroll offset of the model list.
    pub model_scroll: f32,
    /// Largest scroll offset of the model list.
    pub model_max_scroll: f32,
    /// Scroll offset of the chip row.
    pub chip_scroll: f32,
    /// Largest scroll offset of the chip row.
    pub chip_max_scroll: f32,
    /// Last drawn model popover.
    pub model_rect: Option<Rect>,
    /// Last drawn model list area.
    pub model_list_rect: Rect,
    /// Last drawn chip row.
    pub chip_rect: Rect,
    /// The thinking level list is open.
    pub thinking_open: bool,
    /// The thinking level of the configuration file, for the button before pi reports a level.
    pub settings_thinking: ThinkingLevel,
    /// The favorite models of the configuration file, as "provider/model".
    pub favorites: Vec<String>,
    /// The model of the configuration file, for the button before pi reports its model.
    pub settings_model: Option<String>,
    /// The model to select again after New, with the ID of the old session. Pi resets the model
    /// when its new session is ready, so Meru selects the model after that.
    pub pending_model: Option<(Option<String>, PiModel)>,
    /// Another configuration file than [`chat_settings_path`] (tests).
    pub settings_path: Option<PathBuf>,
    /// Another state folder than `<config dir>/pi-chat` (tests).
    pub state_dir: Option<PathBuf>,
    /// Last drawn composer area.
    pub composer_rect: Rect,
    /// Last drawn transcript area.
    pub transcript_rect: Rect,
    /// Last drawn mention list area.
    pub mention_rect: Option<Rect>,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            chat: None,
            folder: None,
            env: None,
            env_pending: false,
            composer: TextField::multiline(),
            scroll: 0.0,
            max_scroll: 0.0,
            at_bottom: true,
            mention: None,
            last_session: None,
            access_open: false,
            access_mode: AccessMode::default(),
            access_loaded: false,
            model_open: false,
            model_query: TextField::default(),
            model_selected: 0,
            model_chip: None,
            model_scroll: 0.0,
            model_max_scroll: 0.0,
            chip_scroll: 0.0,
            chip_max_scroll: 0.0,
            model_rect: None,
            model_list_rect: Rect::default(),
            chip_rect: Rect::default(),
            thinking_open: false,
            settings_thinking: ThinkingLevel::default(),
            favorites: Vec::new(),
            settings_model: None,
            pending_model: None,
            settings_path: None,
            state_dir: None,
            composer_rect: Rect::default(),
            transcript_rect: Rect::default(),
            mention_rect: None,
        }
    }
}

impl Drop for ChatState {
    fn drop(&mut self) {
        if let Some(chat) = self.chat.take() {
            chat.stop();
        }
    }
}

impl ChatState {
    /// Stops pi and clears the chat. The composer text stays.
    pub fn reset(&mut self) {
        if let Some(chat) = self.chat.take() {
            chat.stop();
        }
        self.folder = None;
        self.mention = None;
        self.model_open = false;
        self.thinking_open = false;
        self.pending_model = None;
        self.scroll = 0.0;
        self.max_scroll = 0.0;
        self.at_bottom = true;
        self.last_session = None;
    }

    /// Records the height of the transcript; keeps the last line in view when it was in view.
    pub fn set_content_height(&mut self, content_h: f32, view_h: f32) {
        self.max_scroll = (content_h - view_h).max(0.0);
        self.scroll = if self.at_bottom {
            self.max_scroll
        } else {
            self.scroll.min(self.max_scroll)
        };
    }

    /// Scrolls the transcript by `dy`.
    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).clamp(0.0, self.max_scroll);
        self.at_bottom = self.scroll >= self.max_scroll - 0.5;
    }

    /// The label of the model button: the model of the session, else the model of the
    /// configuration file.
    pub fn model_label(&self) -> String {
        let model = (self.chat.as_ref()).and_then(|chat| chat.read(|s| s.model().cloned()));
        match model {
            Some(model) => model.id,
            None => self
                .settings_model
                .clone()
                .unwrap_or_else(|| "Model".to_owned()),
        }
    }

    /// The items of the model list for the query and the active chip.
    pub fn model_items(&self) -> Vec<ModelListItem> {
        let Some(chat) = &self.chat else {
            return Vec::new();
        };
        let query = self.model_query.text();
        let chip = self.model_chip.as_ref();
        chat.read(|s| model_list(s.models(), &self.favorites, s.model(), query, chip))
    }

    /// The model rows of the model list, without the headers.
    pub fn model_rows(&self) -> Vec<ModelRow> {
        list_rows(self.model_items())
    }

    /// The chips of the model popover.
    pub fn model_chips(&self) -> Vec<ModelChip> {
        let Some(chat) = &self.chat else {
            return model_chips(&[], &self.favorites);
        };
        chat.read(|s| model_chips(s.models(), &self.favorites))
    }

    /// Pi runs and can answer.
    pub fn pi_runs(&self) -> bool {
        (self.chat.as_ref())
            .is_some_and(|chat| chat.read(|s| matches!(s.status(), Status::Idle | Status::Running)))
    }

    /// The note of the model list when it has no row.
    pub fn model_note(&self) -> &'static str {
        let running = self.pi_runs();
        let chip = self.model_chip.as_ref();
        match &self.chat {
            Some(chat) => {
                chat.read(|s| model_list_note(running, s.models(), &self.favorites, chip))
            }
            None => model_list_note(false, &[], &self.favorites, chip),
        }
    }

    /// Selects the first row and scrolls the list to the top.
    pub fn reset_model_selection(&mut self) {
        self.model_selected = 0;
        self.model_scroll = 0.0;
    }

    /// Scrolls the model list so that the selected row shows.
    fn scroll_to_selected(&mut self) {
        let view_h = self.model_list_rect.h;
        if view_h <= 0.0 {
            return;
        }
        let items = self.model_items();
        let (top, content_h) = model_row_top(&items, self.model_selected);
        let max = (content_h - view_h).max(0.0);
        // The first row shows its group header too.
        let top = if self.model_selected == 0 { 0.0 } else { top };
        if top < self.model_scroll {
            self.model_scroll = top;
        } else if top + MODEL_ROW_H > self.model_scroll + view_h {
            self.model_scroll = top + MODEL_ROW_H - view_h;
        }
        self.model_scroll = self.model_scroll.clamp(0.0, max);
    }

    /// The thinking level that pi reports, as pi names it, else the level of the configuration
    /// file. `None` for "Model default".
    pub fn thinking_level(&self) -> Option<String> {
        let reported = (self.chat.as_ref())
            .and_then(|chat| chat.read(|s| s.thinking_level().map(str::to_owned)));
        reported.or_else(|| self.settings_thinking.wire().map(str::to_owned))
    }

    /// The label of the thinking level button, without "▾".
    pub fn thinking_button_label(&self) -> String {
        let reported = (self.chat.as_ref())
            .and_then(|chat| chat.read(|s| s.thinking_level().map(str::to_owned)));
        match reported {
            Some(level) => thinking_label(&level),
            None => self.settings_thinking.label().to_owned(),
        }
    }

    /// The rows of the thinking level list, as pi names the levels.
    pub fn thinking_rows(&self) -> Vec<String> {
        let reported = (self.chat.as_ref())
            .map(|chat| chat.read(|s| s.thinking_levels().to_vec()))
            .unwrap_or_default();
        thinking_rows(&reported)
    }

    /// Closes the access mode popover, the model popover, the thinking level list, and the
    /// mention list.
    pub fn close_popovers(&mut self) {
        self.access_open = false;
        self.model_open = false;
        self.thinking_open = false;
        self.mention = None;
    }

    /// Reads the access mode, the favorite models, and the model from `settings`.
    fn take_settings(&mut self, settings: &PiChatSettings) {
        self.access_mode = settings.access_mode;
        self.favorites = settings.favorite_models.clone();
        self.settings_model = settings.model.clone();
        self.settings_thinking = settings.thinking_level;
        self.access_loaded = true;
    }

    /// The status label of the header.
    pub fn status_label(&self) -> &'static str {
        match &self.chat {
            Some(chat) => chat.read(|session| session.status().label()),
            None => Status::Starting.label(),
        }
    }
}

impl App {
    /// The pi chat configuration file of this window.
    pub(crate) fn chat_settings_file(&self) -> Option<PathBuf> {
        self.tools
            .chat
            .settings_path
            .clone()
            .or_else(chat_settings_path)
    }

    /// The folder where pi keeps the access mode files and the bundled extensions.
    pub(crate) fn chat_state_dir(&self) -> PathBuf {
        self.tools.chat.state_dir.clone().unwrap_or_else(|| {
            winc_config::config_path()
                .and_then(|path| path.parent().map(|dir| dir.join("pi-chat")))
                .unwrap_or_else(|| std::env::temp_dir().join("meru-pi-chat"))
        })
    }

    /// Reads the access mode from the configuration file the first time the panel shows.
    pub(in crate::app) fn chat_load_access_mode(&mut self) {
        if !self.tools.chat.access_loaded {
            let settings = load_chat_settings(self.chat_settings_file().as_deref());
            self.tools.chat.take_settings(&settings);
        }
    }

    /// Starts pi when the panel shows in a window with a local open folder, and stops it when
    /// the open folder changes. Does nothing without an event proxy (tests).
    pub(in crate::app) fn ensure_chat(&mut self) {
        let place = chat_place(self.editor.root());
        let folder = match &place {
            ChatPlace::Local(folder) => Some(folder.clone()),
            ChatPlace::NoFolder | ChatPlace::Remote => None,
        };
        if self.tools.chat.folder.is_some() && self.tools.chat.folder != folder {
            self.tools.chat.reset();
            self.request_redraw();
        }
        let Some(folder) = folder else {
            return;
        };
        if self.tools.chat.chat.is_some() || !self.tool_tab_shown(ToolKind::Chat) {
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        if self.tools.chat.env.is_none() {
            if !self.tools.chat.env_pending {
                self.tools.chat.env_pending = true;
                winc_editor::background::spawn_blocking(move || {
                    let env = pi_chat_core::launch::login_shell_env();
                    let _ = proxy.send_event(UserEvent::Chat(ChatEvent::EnvReady(env)));
                });
            }
            return;
        }
        let notify: Notify = Arc::new(move |update| {
            let _ = proxy.send_event(UserEvent::Chat(ChatEvent::Update(update)));
        });
        self.chat_start(folder, notify);
    }

    /// Starts pi in `folder` with the configuration of this window. `notify` gets each change.
    pub(crate) fn chat_start(&mut self, folder: PathBuf, notify: Notify) {
        let settings = load_chat_settings(self.chat_settings_file().as_deref());
        self.tools.chat.take_settings(&settings);
        let options = StartOptions {
            settings,
            cwd: folder.clone(),
            session: self.tools.chat.last_session.take(),
            env: self.tools.chat.env.clone().unwrap_or_default(),
            state_dir: self.chat_state_dir(),
        };
        self.tools.chat.chat = Some(PiChat::start(options, notify));
        self.tools.chat.folder = Some(folder);
        self.tools.chat.at_bottom = true;
        self.request_redraw();
    }

    /// Handles a background chat event.
    pub(in crate::app) fn handle_chat_event(&mut self, event: ChatEvent) {
        match event {
            ChatEvent::EnvReady(env) => {
                self.tools.chat.env = Some(env);
                self.tools.chat.env_pending = false;
                self.ensure_chat();
            }
            ChatEvent::Update(ChatUpdate::SetComposerText(text)) => {
                let composer = &mut self.tools.chat.composer;
                composer.set_text(&text);
                composer.set_caret(text.len(), false);
                self.tools.chat.mention = None;
            }
            ChatEvent::Update(ChatUpdate::SessionChanged) => self.chat_session_changed(),
            ChatEvent::Update(ChatUpdate::Changed) => {}
        }
        self.request_redraw();
    }

    /// The session of pi changed: after New, selects the model of the old session again.
    fn chat_session_changed(&mut self) {
        let Some(chat) = self.tools.chat.chat.clone() else {
            return;
        };
        let Some((old_id, model)) = &self.tools.chat.pending_model else {
            return;
        };
        let (id, current) = chat.read(|s| (s.session_id().map(str::to_owned), s.model().cloned()));
        // Without session IDs (no saved sessions), the first change after New is the new session.
        if id == *old_id && id.is_some() {
            return;
        }
        if current.is_none_or(|m| m.provider != model.provider || m.id != model.id) {
            chat.set_model(model.clone());
        }
        self.tools.chat.pending_model = None;
    }

    /// Enter in the composer: answers a text dialog, or sends the message.
    pub(in crate::app) fn chat_send(&mut self, behavior: SendBehavior) {
        let Some(chat) = self.tools.chat.chat.clone() else {
            return;
        };
        let text = self.tools.chat.composer.text().to_owned();
        let (dialog, can_send) = chat.read(|s| (s.dialog().map(|d| d.kind.clone()), s.can_send()));
        if dialog == Some(DialogKind::Text) {
            chat.respond(UiResponse::Value(text));
            self.tools.chat.composer.set_text("");
            return;
        }
        if text.trim().is_empty() || !can_send {
            return;
        }
        chat.send(text, Vec::new(), behavior);
        self.tools.chat.composer.set_text("");
        self.tools.chat.at_bottom = true;
        self.request_redraw();
    }

    /// Stops the running turn of the agent.
    pub(in crate::app) fn chat_stop(&mut self) {
        if let Some(chat) = &self.tools.chat.chat
            && chat.read(ChatSession::is_running)
        {
            chat.abort();
        }
    }

    /// Starts a new pi session in the same chat folder.
    pub(in crate::app) fn chat_new(&mut self) {
        if let Some(chat) = &self.tools.chat.chat
            && chat.read(|s| *s.status() == Status::Idle)
        {
            // A new pi session starts with the default model of pi, so select the model of the
            // old session again when the new session is ready (`chat_session_changed`).
            let (id, model) =
                chat.read(|s| (s.session_id().map(str::to_owned), s.model().cloned()));
            self.tools.chat.pending_model = model.map(|model| (id, model));
            chat.new_session();
            self.tools.chat.scroll = 0.0;
            self.tools.chat.at_bottom = true;
        }
    }

    /// Starts a new pi in the chat folder after pi stopped; opens the saved session again.
    pub(in crate::app) fn chat_restart(&mut self) {
        let session = self
            .tools
            .chat
            .chat
            .as_ref()
            .and_then(|chat| chat.read(ChatSession::session_file));
        self.tools.chat.reset();
        self.tools.chat.last_session = session;
        self.ensure_chat();
        self.request_redraw();
    }

    /// Answers the open dialog.
    pub(in crate::app) fn chat_answer(&mut self, response: UiResponse) {
        if let Some(chat) = &self.tools.chat.chat {
            chat.respond(response);
        }
        self.request_redraw();
    }

    /// Selects access mode `mode`: saves it and applies it from the next tool call.
    pub(in crate::app) fn chat_set_access_mode(&mut self, mode: AccessMode) {
        self.tools.chat.access_mode = mode;
        self.tools.chat.access_loaded = true;
        self.tools.chat.access_open = false;
        let path = self.chat_settings_file();
        if let Some(path) = &path
            && let Err(error) = save_access_mode(path, mode)
        {
            self.flash(format!("Agent: could not save {}: {error}", path.display()));
        }
        let settings = load_chat_settings(path.as_deref());
        match &self.tools.chat.chat {
            Some(chat) => chat.apply_settings(PiChatSettings {
                access_mode: mode,
                ..settings
            }),
            None => modes::write_agent_state(
                &self.chat_state_dir(),
                &PiChatSettings {
                    access_mode: mode,
                    ..settings
                },
            ),
        }
        self.request_redraw();
    }

    /// Opens or closes the model picker. Opening asks pi for its models again.
    pub(in crate::app) fn chat_toggle_model_picker(&mut self) {
        let chat = &mut self.tools.chat;
        let open = !chat.model_open;
        chat.close_popovers();
        chat.model_open = open;
        if open {
            chat.model_query.set_text("");
            chat.model_chip = None;
            chat.reset_model_selection();
            chat.chip_scroll = 0.0;
            if let Some(pi) = &chat.chat {
                pi.refresh_models();
            }
            self.set_focus(Focus::Tool(ToolFocus::ChatModelQuery));
        } else {
            self.set_focus(Focus::Tool(ToolFocus::ChatComposer));
        }
        self.request_redraw();
    }

    /// Opens or closes the thinking level list.
    pub(in crate::app) fn chat_toggle_thinking(&mut self) {
        let chat = &mut self.tools.chat;
        let open = !chat.thinking_open;
        chat.close_popovers();
        chat.thinking_open = open;
        self.request_redraw();
    }

    /// Selects `model`: tells pi at once and saves it for the next start of pi.
    pub(in crate::app) fn chat_set_model(&mut self, model: PiModel) {
        self.tools.chat.model_open = false;
        if let Some(path) = self.chat_settings_file()
            && let Err(error) = save_model(&path, &model)
        {
            self.flash(format!("Agent: could not save {}: {error}", path.display()));
        }
        self.tools.chat.settings_model = Some(model.id.clone());
        if let Some(chat) = &self.tools.chat.chat {
            chat.set_model(model);
        }
        self.set_focus(Focus::Tool(ToolFocus::ChatComposer));
        self.request_redraw();
    }

    /// Adds `model` to the favorite models or removes it, and saves `favorite_models` at once.
    pub(in crate::app) fn chat_toggle_favorite(&mut self, model: &PiModel) {
        let old = self.tools.chat.favorites.clone();
        let mut settings = PiChatSettings {
            favorite_models: old.clone(),
            ..PiChatSettings::default()
        };
        settings.toggle_favorite(&model.provider, &model.id);
        self.tools.chat.favorites = settings.favorite_models.clone();
        if let Some(path) = self.chat_settings_file() {
            let value = serde_json::json!(settings.favorite_models);
            if let Err(error) = save_settings_fields(&path, &[("favorite_models", value)]) {
                self.tools.chat.favorites = old;
                self.flash(format!("Agent: could not save {}: {error}", path.display()));
            }
        }
        self.request_redraw();
    }

    /// Selects the thinking level `level` (as pi names it): tells pi at once and saves it for
    /// the next start of pi.
    pub(in crate::app) fn chat_set_thinking(&mut self, level: String) {
        self.tools.chat.thinking_open = false;
        // Only a level that the configuration file can read is saved. Another value would make
        // the whole file unreadable.
        if let Ok(parsed) = serde_json::from_value::<ThinkingLevel>(serde_json::json!(level)) {
            self.tools.chat.settings_thinking = parsed;
            if let Some(path) = self.chat_settings_file()
                && let Err(error) =
                    save_settings_fields(&path, &[("thinking_level", serde_json::json!(level))])
            {
                self.flash(format!("Agent: could not save {}: {error}", path.display()));
            }
        }
        if let Some(chat) = &self.tools.chat.chat {
            chat.set_thinking_level(level);
        }
        self.request_redraw();
    }

    /// Makes `chip` the active chip, or no chip when it is active.
    pub(in crate::app) fn chat_toggle_chip(&mut self, chip: ChipFilter) {
        let chat = &mut self.tools.chat;
        chat.model_chip = if chat.model_chip.as_ref() == Some(&chip) {
            None
        } else {
            Some(chip)
        };
        chat.reset_model_selection();
        self.request_redraw();
    }

    /// Keys in the query field of the model picker. Returns `true` when handled.
    pub(in crate::app) fn on_key_chat_model(&mut self, key: &Key) -> bool {
        match key {
            Key::Named(NamedKey::Escape) => self.chat_toggle_model_picker(),
            Key::Named(NamedKey::Enter) => {
                let selected = self.tools.chat.model_selected;
                if let Some(row) = self.tools.chat.model_rows().into_iter().nth(selected) {
                    self.chat_set_model(row.model);
                }
            }
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) => {
                let n = self.tools.chat.model_rows().len();
                if n > 0 {
                    let down = matches!(key, Key::Named(NamedKey::ArrowDown));
                    let s = self.tools.chat.model_selected.min(n - 1);
                    self.tools.chat.model_selected =
                        if down { (s + 1) % n } else { (s + n - 1) % n };
                    self.tools.chat.scroll_to_selected();
                }
                self.request_redraw();
            }
            _ => return false,
        }
        true
    }

    /// The projects and the open files for the mention list.
    pub(in crate::app) fn chat_mention_sources(&self) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut projects: Vec<PathBuf> = self
            .editor
            .root()
            .map(Path::to_path_buf)
            .into_iter()
            .collect();
        for folder in self.extra_folders() {
            if !projects.contains(&folder) {
                projects.push(folder);
            }
        }
        // The tabs of the front pane first, then the tabs of the other panes. A file in two
        // panes is one document with a tab in each pane, so the walk meets it twice.
        let others = self.editor.panes.others.iter().flat_map(|pane| {
            (pane.tabs.iter()).filter_map(|id| self.editor.documents.iter().find(|d| d.id == *id))
        });
        let mut files: Vec<PathBuf> = Vec::new();
        for doc in self.editor.tabs().iter().chain(others) {
            let Some(path) = &doc.path else {
                continue;
            };
            if doc.terminal || doc.diff.is_some() || winc_backend::is_remote(path) {
                continue;
            }
            if !files.contains(path) {
                files.push(path.clone());
            }
        }
        (projects, files)
    }

    /// Opens the mention list for the `@` at `at`.
    fn chat_open_mention(&mut self, at: usize) {
        if self.chat_mention_folder().is_none() {
            return;
        }
        self.tools.chat.close_popovers();
        self.tools.chat.mention = Some(MentionState {
            at,
            ..MentionState::default()
        });
        self.chat_refresh_mention();
    }

    fn chat_mention_folder(&self) -> Option<PathBuf> {
        (self.tools.chat.folder.clone()).or_else(|| self.editor.root().map(Path::to_path_buf))
    }

    /// Makes the rows of the open mention list for its query again, from the file index of
    /// Quick Open. While the index builds, the rows are the open files and the projects.
    pub(in crate::app) fn chat_refresh_mention(&mut self) {
        let Some(query) = self.tools.chat.mention.as_ref().map(|m| m.query.clone()) else {
            return;
        };
        let Some(folder) = self.chat_mention_folder() else {
            self.tools.chat.mention = None;
            return;
        };
        let (projects, files) = self.chat_mention_sources();
        self.prepare_index();
        let index = &mut self.overlays.picker.index;
        let indexing = !index.is_ready() && index.is_empty();
        let Some(mention) = &mut self.tools.chat.mention else {
            return;
        };
        let items = if indexing || query.trim().is_empty() {
            let all = mention_items(&folder, &projects, &files);
            let matches = filter_mentions(&all, &query);
            matches.into_iter().map(|ix| all[ix].clone()).collect()
        } else {
            let folders = mention
                .folders
                .get_or_insert_with(|| index_folders(index, &projects));
            index_mentions(index, &folder, &query, &projects, &files, folders)
        };
        mention.indexing = indexing;
        mention.set_rows(&query, items);
    }

    /// The file index changed: the open mention list makes its folders and rows again.
    pub(in crate::app) fn chat_index_changed(&mut self) {
        if let Some(mention) = &mut self.tools.chat.mention {
            mention.folders = None;
            self.chat_refresh_mention();
            self.request_redraw();
        }
    }

    /// Opens, filters, or closes the mention list after the composer changed.
    pub(in crate::app) fn chat_composer_changed(&mut self) {
        let field = &self.tools.chat.composer;
        let caret = field.caret();
        let start = mention_start(field.text(), caret);
        if self.tools.chat.mention.is_none()
            && let Some(at) = start
            && at + 1 == caret
        {
            self.chat_open_mention(at);
        }
        self.chat_sync_mention();
    }

    /// Updates the query of the open mention list, or closes it (B38).
    pub(in crate::app) fn chat_sync_mention(&mut self) {
        let Some(mention) = &mut self.tools.chat.mention else {
            return;
        };
        let field = &self.tools.chat.composer;
        let caret = field.caret();
        if mention_start(field.text(), caret) != Some(mention.at) {
            self.tools.chat.mention = None;
            return;
        }
        let query = field.text()[mention.at + 1..caret].to_owned();
        if query != mention.query {
            mention.query = query;
            self.chat_refresh_mention();
        }
    }

    /// Puts the item at index `index` of the matches into the message.
    pub(in crate::app) fn chat_insert_mention(&mut self, index: usize) {
        let Some(mention) = self.tools.chat.mention.take() else {
            return;
        };
        let Some(item) = mention
            .matches
            .get(index)
            .and_then(|&ix| mention.items.get(ix))
        else {
            return;
        };
        insert_mention(&mut self.tools.chat.composer, mention.at, &item.reference);
        self.reset_blink();
        self.request_redraw();
    }

    /// Keys in the composer that the chat handles. Returns `true` when handled.
    pub(in crate::app) fn on_key_chat(&mut self, key: &Key, cmd: bool) -> bool {
        let shift = self.pointer.modifiers.shift_key();
        let alt = self.pointer.modifiers.alt_key();
        match key {
            Key::Named(NamedKey::Escape) => {
                if self.tools.chat.mention.is_some() {
                    self.tools.chat.mention = None;
                } else if self.tools.chat.access_open {
                    self.tools.chat.access_open = false;
                } else if self.tools.chat.model_open {
                    self.tools.chat.model_open = false;
                } else if self.tools.chat.thinking_open {
                    self.tools.chat.thinking_open = false;
                } else if self
                    .tools
                    .chat
                    .chat
                    .as_ref()
                    .is_some_and(|chat| chat.read(|s| s.dialog().is_some()))
                {
                    self.chat_answer(UiResponse::Cancelled);
                } else {
                    self.chat_stop();
                }
            }
            Key::Named(NamedKey::Enter) if shift => {
                self.tools.chat.mention = None;
                self.edit_field(|f| f.insert("\n"));
            }
            Key::Named(NamedKey::Enter | NamedKey::Tab) if self.tools.chat.mention.is_some() => {
                let empty = self
                    .tools
                    .chat
                    .mention
                    .as_ref()
                    .is_some_and(|m| m.matches.is_empty());
                if empty {
                    self.tools.chat.mention = None;
                } else {
                    let selected = self.tools.chat.mention.as_ref().map_or(0, |m| m.selected);
                    self.chat_insert_mention(selected);
                }
            }
            Key::Named(NamedKey::Enter) => self.chat_send(if alt {
                SendBehavior::Alternate
            } else {
                SendBehavior::Default
            }),
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
                if self.tools.chat.mention.is_some() =>
            {
                let down = matches!(key, Key::Named(NamedKey::ArrowDown));
                if let Some(mention) = &mut self.tools.chat.mention {
                    mention.move_selection(down);
                }
            }
            Key::Named(NamedKey::ArrowUp) if !cmd => self.edit_field(|f| {
                f.move_vertical(false, shift);
                false
            }),
            Key::Named(NamedKey::ArrowDown) if !cmd => self.edit_field(|f| {
                f.move_vertical(true, shift);
                false
            }),
            Key::Named(NamedKey::PageUp) => self.edit_field(|f| {
                f.move_page(false, shift);
                false
            }),
            Key::Named(NamedKey::PageDown) => self.edit_field(|f| {
                f.move_page(true, shift);
                false
            }),
            _ => return false,
        }
        true
    }

    /// Closes the mention list when the composer lost the focus, the model picker when its
    /// query field lost the focus, and the thinking level list when the chat panel lost the
    /// focus.
    pub(in crate::app) fn chat_tick(&mut self) {
        if self.tools.chat.thinking_open
            && !matches!(
                self.focus,
                Focus::Tool(ToolFocus::ChatComposer | ToolFocus::ChatModelQuery)
            )
        {
            self.tools.chat.thinking_open = false;
            self.request_redraw();
        }
        if self.tools.chat.mention.is_some() && self.focus != Focus::Tool(ToolFocus::ChatComposer) {
            self.tools.chat.mention = None;
            self.request_redraw();
        }
        if self.tools.chat.model_open && self.focus != Focus::Tool(ToolFocus::ChatModelQuery) {
            self.tools.chat.model_open = false;
            self.request_redraw();
        }
        if self.tools.chat.folder.is_some() || self.tool_tab_shown(ToolKind::Chat) {
            self.ensure_chat();
        }
    }

    /// Handles a click on a chat hit target.
    pub(in crate::app) fn press_chat_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        if !matches!(hit, ToolHit::ChatMentionRow(_)) {
            self.tools.chat.mention = None;
        }
        if !matches!(hit, ToolHit::ChatAccess | ToolHit::ChatAccessRow(_)) {
            self.tools.chat.access_open = false;
        }
        if !matches!(hit, ToolHit::ChatThinking | ToolHit::ChatThinkingRow(_)) {
            self.tools.chat.thinking_open = false;
        }
        if !matches!(
            hit,
            ToolHit::ChatModel
                | ToolHit::ChatModelRow(_)
                | ToolHit::ChatModelQuery
                | ToolHit::ChatModelStar(_)
                | ToolHit::ChatModelChip(_)
                | ToolHit::ChatModelPopover
        ) {
            self.tools.chat.model_open = false;
        }
        match hit {
            ToolHit::ChatPanel | ToolHit::ChatTranscript => {}
            ToolHit::ChatNew => self.chat_new(),
            ToolHit::ChatStop => self.chat_stop(),
            ToolHit::ChatRestart => self.chat_restart(),
            ToolHit::ChatAccess => {
                let open = !self.tools.chat.access_open;
                self.tools.chat.close_popovers();
                self.tools.chat.access_open = open;
            }
            ToolHit::ChatThinking => self.chat_toggle_thinking(),
            ToolHit::ChatThinkingRow(ix) => {
                if let Some(level) = self.tools.chat.thinking_rows().into_iter().nth(ix) {
                    self.chat_set_thinking(level);
                }
            }
            ToolHit::ChatModel => return self.chat_toggle_model_picker(),
            ToolHit::ChatModelRow(ix) => {
                if let Some(row) = self.tools.chat.model_rows().into_iter().nth(ix) {
                    self.chat_set_model(row.model);
                }
                return;
            }
            ToolHit::ChatModelStar(ix) => {
                if let Some(row) = self.tools.chat.model_rows().into_iter().nth(ix) {
                    self.chat_toggle_favorite(&row.model);
                }
                return self.set_focus(Focus::Tool(ToolFocus::ChatModelQuery));
            }
            ToolHit::ChatModelChip(ix) => {
                if let Some(chip) = self.tools.chat.model_chips().into_iter().nth(ix) {
                    self.chat_toggle_chip(chip.filter);
                }
                return self.set_focus(Focus::Tool(ToolFocus::ChatModelQuery));
            }
            ToolHit::ChatModelPopover => {
                return self.set_focus(Focus::Tool(ToolFocus::ChatModelQuery));
            }
            ToolHit::ChatModelQuery => {
                self.set_focus(Focus::Tool(ToolFocus::ChatModelQuery));
                let field = &mut self.tools.chat.model_query;
                let pos = field.view.position_at(x);
                field.set_caret(pos, false);
                self.pointer.drag = crate::app::Drag::Field;
                return self.request_redraw();
            }
            ToolHit::ChatAccessRow(ix) => {
                if let Some(&mode) = AccessMode::ALL.get(ix) {
                    self.chat_set_access_mode(mode);
                }
            }
            ToolHit::ChatDialogButton(ix) => {
                let dialog = self
                    .tools
                    .chat
                    .chat
                    .as_ref()
                    .and_then(|chat| chat.read(|s| s.dialog().cloned()));
                if let Some((_, response)) = dialog
                    .as_ref()
                    .and_then(|dialog| dialog_buttons(dialog).into_iter().nth(ix))
                {
                    self.chat_answer(response);
                }
            }
            ToolHit::ChatMentionRow(ix) => self.chat_insert_mention(ix),
            ToolHit::ChatComposer => {
                self.set_focus(Focus::Tool(ToolFocus::ChatComposer));
                let field = &mut self.tools.chat.composer;
                let pos = field.view.position_at_point(x, y);
                if clicks >= 3 {
                    field.select_all();
                } else if clicks == 2 {
                    field.select_word_at(pos);
                } else {
                    field.set_caret(pos, self.pointer.modifiers.shift_key());
                    self.pointer.drag = crate::app::Drag::Field;
                }
                return self.request_redraw();
            }
            _ => {}
        }
        if self.tool_tab_shown(ToolKind::Chat) {
            self.set_focus(Focus::Tool(ToolFocus::ChatComposer));
        }
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(folder: &Path) -> Vec<MentionItem> {
        mention_items(
            folder,
            &[folder.to_path_buf(), folder.join("packages/ui")],
            &[
                folder.join("src/lib/Button.svelte"),
                folder.join("README.md"),
                PathBuf::from("/elsewhere/notes.md"),
                folder.join("docs/my notes.md"),
            ],
        )
    }

    fn model(provider: &str, id: &str, name: Option<&str>) -> PiModel {
        PiModel {
            id: id.to_owned(),
            name: name.map(str::to_owned),
            provider: provider.to_owned(),
            context_window: None,
            reasoning: false,
        }
    }

    fn models() -> Vec<PiModel> {
        vec![
            model("openai", "gpt-5", Some("GPT-5")),
            model("anthropic", "claude-opus-5-5", Some("Claude Opus 5.5")),
            model("anthropic", "claude-haiku-4", None),
            model("google", "gemini-3-pro", Some("Gemini 3 Pro")),
        ]
    }

    /// The items as text: "# HEADER" or the model key.
    fn shown(items: &[ModelListItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                ModelListItem::Header(title) => format!("# {title}"),
                ModelListItem::Row(row) => model_key(&row.model.provider, &row.model.id),
            })
            .collect()
    }

    #[test]
    fn chat_model_list_filters() {
        let models = models();
        let none: Vec<String> = Vec::new();
        let anthropic = ChipFilter::Provider("anthropic".to_owned());
        // No favorite: no headers, in the order of pi.
        assert_eq!(
            shown(&model_list(&models, &none, None, "", None)),
            [
                "openai/gpt-5",
                "anthropic/claude-opus-5-5",
                "anthropic/claude-haiku-4",
                "google/gemini-3-pro"
            ]
        );
        // A word of the name, of the ID, and of the provider. Upper case is the same.
        assert_eq!(
            shown(&model_list(&models, &none, None, "OPUS 5.5", None)),
            ["anthropic/claude-opus-5-5"]
        );
        assert_eq!(
            shown(&model_list(&models, &none, None, "haiku-4", None)),
            ["anthropic/claude-haiku-4"]
        );
        assert_eq!(
            shown(&model_list(&models, &none, None, "Google", None)),
            ["google/gemini-3-pro"]
        );
        assert!(model_list(&models, &none, None, "gpt claude", None).is_empty());
        // A provider chip, and a chip with a query.
        assert_eq!(
            shown(&model_list(&models, &none, None, "", Some(&anthropic))),
            ["anthropic/claude-opus-5-5", "anthropic/claude-haiku-4"]
        );
        assert_eq!(
            shown(&model_list(&models, &none, None, "haiku", Some(&anthropic))),
            ["anthropic/claude-haiku-4"]
        );
        assert!(model_list(&models, &none, None, "gpt", Some(&anthropic)).is_empty());
        // Favorites first under a header, each model one time, then "ALL MODELS".
        let favorites = vec![
            "google/gemini-3-pro".to_owned(),
            "anthropic/claude-haiku-4".to_owned(),
        ];
        assert_eq!(
            shown(&model_list(&models, &favorites, None, "", None)),
            [
                "# FAVORITES",
                "anthropic/claude-haiku-4",
                "google/gemini-3-pro",
                "# ALL MODELS",
                "openai/gpt-5",
                "anthropic/claude-opus-5-5"
            ]
        );
        assert_eq!(
            shown(&model_list(
                &models,
                &favorites,
                None,
                "",
                Some(&ChipFilter::Favorites)
            )),
            [
                "# FAVORITES",
                "anthropic/claude-haiku-4",
                "google/gemini-3-pro"
            ]
        );
        // The query hides the favorites: no headers.
        assert_eq!(
            shown(&model_list(&models, &favorites, None, "gpt", None)),
            ["openai/gpt-5"]
        );
        // Rows skip the headers, and the top of a row counts the headers above it.
        let items = model_list(&models, &favorites, None, "", None);
        assert_eq!(list_rows(items.clone()).len(), 4);
        assert_eq!(
            model_row_top(&items, 0),
            (MODEL_HEADER_H, 2.0 * MODEL_HEADER_H + 4.0 * MODEL_ROW_H)
        );
        assert_eq!(
            model_row_top(&items, 2).0,
            2.0 * MODEL_HEADER_H + 2.0 * MODEL_ROW_H
        );
    }

    #[test]
    fn chat_model_chips() {
        let models = models();
        let favorites = vec![
            "openai/gpt-5".to_owned(),
            // Pi does not report this model, so the count leaves it out.
            "mistral/large".to_owned(),
        ];
        let chips: Vec<(String, ChipFilter)> = model_chips(&models, &favorites)
            .into_iter()
            .map(|chip| (chip.text(), chip.filter))
            .collect();
        assert_eq!(
            chips,
            [
                ("Favorites 1".to_owned(), ChipFilter::Favorites),
                (
                    "anthropic 2".to_owned(),
                    ChipFilter::Provider("anthropic".to_owned())
                ),
                (
                    "google 1".to_owned(),
                    ChipFilter::Provider("google".to_owned())
                ),
                (
                    "openai 1".to_owned(),
                    ChipFilter::Provider("openai".to_owned())
                ),
            ]
        );
        assert_eq!(model_chips(&[], &favorites)[0].text(), "Favorites 0");
    }

    #[test]
    fn chat_model_row_text() {
        let mut opus = model("anthropic", "claude-opus-5-5", Some("Claude Opus 5.5"));
        opus.context_window = Some(200_000);
        opus.reasoning = true;
        let row = model_row(&opus, &[], Some(&opus));
        assert_eq!(
            (row.letter.as_str(), row.name.as_str(), row.meta.as_str()),
            ("A", "Claude Opus 5.5", "anthropic · 200K · reasoning")
        );
        assert!(row.active && !row.favorite);
        let mut big = model("google", "gemini-3-pro", None);
        big.context_window = Some(1_000_000);
        assert_eq!(model_row(&big, &[], None).meta, "google · 1M");
        let plain = model_row(
            &model("openai", "gpt-5", None),
            &["openai/gpt-5".to_owned()],
            Some(&opus),
        );
        assert_eq!(
            (plain.name.as_str(), plain.meta.as_str()),
            ("gpt-5", "openai")
        );
        assert!(plain.favorite && !plain.active);
        assert_eq!(model_count_label(1), "1 model");
        assert_eq!(model_count_label(92), "92 models");
    }

    #[test]
    fn chat_model_list_empty() {
        let models = models();
        let none: Vec<String> = Vec::new();
        assert_eq!(
            model_list_note(false, &[], &none, None),
            "Pi does not run yet."
        );
        assert_eq!(
            model_list_note(true, &[], &none, None),
            "Pi reports no models."
        );
        assert_eq!(
            model_list_note(true, &models, &none, Some(&ChipFilter::Favorites)),
            "No favorite models. Click a star to add one."
        );
        assert!(model_list(&models, &none, None, "", Some(&ChipFilter::Favorites)).is_empty());
        assert_eq!(
            model_list_note(true, &models, &none, None),
            "No model matches."
        );
        assert!(model_list(&models, &none, None, "zzz", None).is_empty());
    }

    #[test]
    fn chat_thinking_labels() {
        assert_eq!(thinking_label("low"), "Low");
        assert_eq!(thinking_label("xhigh"), "Extra high");
        assert_eq!(thinking_label("ultra"), "Ultra");
        assert_eq!(
            thinking_rows(&[]),
            ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(thinking_rows(&["off".to_owned()]), ["off"]);
    }

    #[test]
    fn chat_place_for_roots() {
        assert_eq!(chat_place(None), ChatPlace::NoFolder);
        let target = winc_backend::Target::new("example-host").unwrap();
        let remote = winc_backend::virtual_path(&target, b"/srv/app");
        assert_eq!(chat_place(Some(&remote)), ChatPlace::Remote);
        let local = std::env::temp_dir();
        assert_eq!(chat_place(Some(&local)), ChatPlace::Local(local.clone()));
    }

    #[test]
    fn chat_settings_path_uses_env_override() {
        let config = PathBuf::from("/cfg/meru/config.json");
        assert_eq!(
            chat_settings_path_with(Some(PathBuf::from("/tmp/x.json")), Some(config.clone())),
            Some(PathBuf::from("/tmp/x.json"))
        );
        assert_eq!(
            chat_settings_path_with(None, Some(config)),
            Some(PathBuf::from("/cfg/meru/pi-chat.json"))
        );
        let real = chat_settings_path().unwrap();
        if std::env::var_os(SETTINGS_ENV).is_none() {
            assert_eq!(real.file_name().unwrap(), "pi-chat.json");
            assert_eq!(real.parent(), winc_config::config_path().unwrap().parent());
        }
    }

    #[test]
    fn chat_mention_references() {
        let folder = PathBuf::from("/work/app");
        let refs: Vec<(String, MentionKind)> = items(&folder)
            .into_iter()
            .map(|item| (item.reference, item.kind))
            .collect();
        assert_eq!(
            refs,
            vec![
                ("@src/lib/Button.svelte".to_owned(), MentionKind::File),
                ("@README.md".to_owned(), MentionKind::File),
                ("@/elsewhere/notes.md".to_owned(), MentionKind::File),
                ("@\"docs/my notes.md\"".to_owned(), MentionKind::File),
                ("@./".to_owned(), MentionKind::Project),
                ("@packages/ui/".to_owned(), MentionKind::Project),
            ]
        );
        let all = items(&folder);
        assert_eq!(all[4].name, "app");
        assert_eq!(all[0].name, "Button.svelte");
        assert_eq!(all[0].path, "src/lib/Button.svelte");
        // A folder row ends with `/`, as a project row does.
        let lib = mention_item(&folder, &folder.join("src/lib"), MentionKind::Folder);
        assert_eq!(
            (lib.reference.as_str(), lib.kind.label()),
            ("@src/lib/", "Folder")
        );
    }

    #[test]
    fn chat_mention_start() {
        assert_eq!(mention_start("@", 1), Some(0));
        assert_eq!(mention_start("look @sr", 8), Some(5));
        assert_eq!(mention_start("a\n@x", 4), Some(2));
        assert_eq!(mention_start("a\t@x", 4), Some(2));
        assert_eq!(mention_start("a@b", 3), None);
        assert_eq!(mention_start("mail a@b.com", 12), None);
        // A space in the query, the caret before the `@`, and a deleted `@`.
        assert_eq!(mention_start("@src x", 6), None);
        assert_eq!(mention_start("look @src", 4), None);
        assert_eq!(mention_start("look src", 8), None);
    }

    #[test]
    fn chat_mention_filter_and_selection() {
        let folder = PathBuf::from("/work/app");
        let all = items(&folder);
        let found = filter_mentions(&all, "btn");
        assert!(
            found
                .iter()
                .any(|&ix| all[ix].path == "src/lib/Button.svelte")
        );
        assert!(!found.iter().any(|&ix| all[ix].path == "README.md"));
        assert_eq!(
            filter_mentions(&all, ""),
            (0..all.len()).collect::<Vec<_>>()
        );
        assert_eq!(
            filter_mentions(&all, "BUTTON"),
            filter_mentions(&all, "button")
        );

        let many: Vec<PathBuf> = (0..80).map(|i| folder.join(format!("f{i}.rs"))).collect();
        let big = mention_items(&folder, &[], &many);
        assert_eq!(filter_mentions(&big, "").len(), MENTION_LIMIT);

        let mut mention = MentionState {
            items: all.clone(),
            matches: filter_mentions(&all, ""),
            ..MentionState::default()
        };
        mention.move_selection(false);
        assert_eq!(mention.selected, all.len() - 1);
        mention.move_selection(true);
        assert_eq!(mention.selected, 0);
        mention.move_selection(true);
        assert_eq!(mention.selected, 1);
        mention.set_rows("re", all.clone());
        assert_eq!(mention.selected, 0);
    }

    #[test]
    fn chat_dialog_answers() {
        let dialog = |kind| UiDialog {
            id: "1".into(),
            title: "t".into(),
            message: None,
            kind,
        };
        let labels = |d: &UiDialog| -> Vec<String> {
            dialog_buttons(d)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        let select = dialog(DialogKind::Select(vec!["a".into(), "b".into()]));
        assert_eq!(labels(&select), ["a", "b"]);
        assert!(matches!(&dialog_buttons(&select)[1].1, UiResponse::Value(v) if v == "b"));
        let confirm = dialog(DialogKind::Confirm);
        assert_eq!(labels(&confirm), ["Yes", "No"]);
        assert!(matches!(
            dialog_buttons(&confirm)[0].1,
            UiResponse::Confirmed(true)
        ));
        assert!(matches!(
            dialog_buttons(&confirm)[1].1,
            UiResponse::Confirmed(false)
        ));
        let guard = dialog(DialogKind::Guard {
            tool: "bash".into(),
            detail: "ls".into(),
            options: vec![
                "Allow once".into(),
                "Always allow this tool".into(),
                "Deny".into(),
            ],
        });
        assert_eq!(
            labels(&guard),
            ["Allow once", "Always allow this tool", "Deny"]
        );
        assert!(matches!(&dialog_buttons(&guard)[2].1, UiResponse::Value(v) if v == "Deny"));
        assert!(dialog_buttons(&dialog(DialogKind::Text)).is_empty());
    }

    #[test]
    fn chat_scroll_follows_bottom() {
        let mut state = ChatState::default();
        state.set_content_height(500.0, 200.0);
        assert_eq!(state.scroll, 300.0);
        state.set_content_height(800.0, 200.0);
        assert_eq!(state.scroll, state.max_scroll);
        state.scroll_by(-100.0);
        assert!(!state.at_bottom);
        let kept = state.scroll;
        state.set_content_height(900.0, 200.0);
        assert_eq!(state.scroll, kept);
        state.scroll_by(10_000.0);
        assert!(state.at_bottom);
    }

    #[test]
    fn chat_mention_insert() {
        let mut field = TextField::multiline();
        field.insert("look at @sr");
        let at = mention_start(field.text(), field.caret()).unwrap();
        insert_mention(&mut field, at, "@src/a.ts");
        assert_eq!(field.text(), "look at @src/a.ts ");
        assert_eq!(field.caret(), field.text().len());
        // Only the reference text goes into the message, not the content of the file.
        assert!(!field.text().contains("export"));
    }
}
