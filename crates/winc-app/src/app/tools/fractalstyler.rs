//! Fractalstyler right-panel tool: direct Sass/SCSS/CSS sidebar editor for fractalstyler
//! projects, with pinned files, directory-wide search, file drawer, and workspace discovery.
//!
//! Ported from `fractalstyler-vscode/src/extension.ts`.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_core::Lines;

use super::{ToolFocus, ToolHit};
use crate::app::{App, Focus, Pick};
use crate::field::TextField;

/// Debounce delay before auto-saving style edits to disk.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
/// Default file to open when initializing a fractalstyler styles folder.
const DEFAULT_FILE: &str = "_04_layouts.sass";
/// Candidate styles folders searched relative to the workspace root, in priority order.
const DISCOVERY_CANDIDATES: &[&str] = &[
    "src/lib/styles",
    "node_modules/@fractaldesign/fractalstyler/dist/styles",
    "node_modules/@fractaldesign/fractalstyler/styles",
    "src/styles",
    "styles",
];

/// One style file listed in the Fractalstyler drawer.
#[derive(Debug, Clone)]
pub struct StyleFileItem {
    /// Filename (e.g. `_04_layouts.sass`).
    pub filename: String,
}

/// One match returned by directory-wide Sass search.
#[derive(Debug, Clone)]
pub struct StyleSearchMatch {
    /// Filename containing the match.
    pub filename: String,
    /// 1-based line number.
    pub line: usize,
    /// Trimmed line text for preview.
    pub line_text: String,
}

/// Persistent state for the Fractalstyler right-side panel.
pub struct FractalstylerState {
    /// Whether initialization has been attempted for `last_workspace`.
    pub initialized: bool,
    /// Workspace root for which `styles_dir` was last auto-discovered.
    last_workspace: Option<PathBuf>,
    /// Whether the saved folder and pins from `state.json` were read into this state.
    pub saved_loaded: bool,
    /// User-chosen styles folder override (from native folder picker).
    pub override_dir: Option<PathBuf>,
    /// Resolved styles folder currently in use, if found.
    pub styles_dir: Option<PathBuf>,
    /// Active style filename inside `styles_dir`.
    pub current_file: String,
    /// All `.sass` / `.scss` / `.css` files in `styles_dir`, naturally sorted.
    pub files: Vec<StyleFileItem>,
    /// Pinned filenames shown in the top strip.
    pub pinned: Vec<String>,
    /// Editable Sass/SCSS/CSS code body.
    pub body: TextField,
    /// Whether the file drawer is currently open.
    pub drawer_open: bool,
    /// Whether the directory-wide search overlay is currently open.
    pub search_open: bool,
    /// Search query field.
    pub search_query: TextField,
    /// Current search matches across all style files.
    pub search_results: Vec<StyleSearchMatch>,
    /// Selected index in `search_results` for keyboard navigation.
    pub search_selected: usize,
    /// Whether the inline "new file" input bar is open.
    pub new_file_open: bool,
    /// Inline new filename input field.
    pub new_file_input: TextField,
    /// Scroll offset inside the file drawer.
    pub drawer_scroll: f32,
    /// Maximum scroll offset inside the file drawer.
    pub drawer_max_scroll: f32,
    /// Scroll offset inside the search results list.
    pub search_scroll: f32,
    /// Maximum scroll offset inside the search results list.
    pub search_max_scroll: f32,
    /// Pending debounced auto-save deadline.
    pub save_due: Option<Instant>,
    /// Last saved text (deduplicates unchanged writes).
    last_saved: String,
    /// Number of class entries discovered in `registry.json` (0 if none found).
    pub registry_count: usize,
    /// Last drawn code viewport rect.
    pub body_rect: Rect,
    /// Last drawn drawer viewport rect.
    pub drawer_rect: Rect,
    /// Last drawn search results viewport rect.
    pub search_rect: Rect,
}

impl Default for FractalstylerState {
    fn default() -> Self {
        Self {
            initialized: false,
            last_workspace: None,
            saved_loaded: false,
            override_dir: None,
            styles_dir: None,
            current_file: String::new(),
            files: Vec::new(),
            pinned: vec!["_00_tokens.sass".to_owned(), "_04_layouts.sass".to_owned()],
            body: TextField::multiline().keeping_tabs(),
            drawer_open: false,
            search_open: false,
            search_query: TextField::default(),
            search_results: Vec::new(),
            search_selected: 0,
            new_file_open: false,
            new_file_input: TextField::default(),
            drawer_scroll: 0.0,
            drawer_max_scroll: 0.0,
            search_scroll: 0.0,
            search_max_scroll: 0.0,
            save_due: None,
            last_saved: String::new(),
            registry_count: 0,
            body_rect: Rect::default(),
            drawer_rect: Rect::default(),
            search_rect: Rect::default(),
        }
    }
}

/// Natural alphanumeric compare so `_00`, `_01`, `_02`, `_10` sort in human order.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.bytes().peekable();
    let mut ib = b.bytes().peekable();
    while let (Some(&ca), Some(&cb)) = (ia.peek(), ib.peek()) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let mut na = 0u64;
            while let Some(&d) = ia.peek()
                && d.is_ascii_digit()
            {
                na = na.saturating_mul(10).saturating_add(u64::from(d - b'0'));
                ia.next();
            }
            let mut nb = 0u64;
            while let Some(&d) = ib.peek()
                && d.is_ascii_digit()
            {
                nb = nb.saturating_mul(10).saturating_add(u64::from(d - b'0'));
                ib.next();
            }
            match na.cmp(&nb) {
                Ordering::Equal => continue,
                ord => return ord,
            }
        }
        let la = ca.to_ascii_lowercase();
        let lb = cb.to_ascii_lowercase();
        if la != lb {
            return la.cmp(&lb);
        }
        ia.next();
        ib.next();
    }
    ia.peek().is_some().cmp(&ib.peek().is_some())
}

#[allow(
    clippy::disallowed_methods,
    reason = "Fractalstyler discovers local workspace styles folders"
)]
fn discover_styles_dir(workspace: Option<&Path>) -> Option<PathBuf> {
    let root = workspace?;
    for rel in DISCOVERY_CANDIDATES {
        let candidate = root.join(rel);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

#[allow(
    clippy::disallowed_methods,
    reason = "Fractalstyler checks that the saved styles folder still exists"
)]
fn dir_exists(dir: &Path) -> bool {
    dir.is_dir()
}

#[allow(
    clippy::disallowed_methods,
    reason = "Fractalstyler lists local .sass/.scss/.css files in the styles directory"
)]
fn read_styles_dir(dir: &Path) -> Vec<StyleFileItem> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if !(lower.ends_with(".sass") || lower.ends_with(".scss") || lower.ends_with(".css")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        items.push(StyleFileItem {
            filename: name.to_owned(),
        });
    }
    items.sort_by(|a, b| natural_cmp(&a.filename, &b.filename));
    items
}

#[allow(
    clippy::disallowed_methods,
    reason = "Fractalstyler checks parent directories for a local registry.json"
)]
fn count_registry_entries(styles_dir: &Path) -> usize {
    let mut cur = Some(styles_dir);
    for _ in 0..5 {
        let Some(dir) = cur else {
            break;
        };
        let candidate = dir.join("registry.json");
        if candidate.is_file() {
            if let Ok(raw) = fs::read_to_string(&candidate) {
                return raw.matches("\"class\"").count();
            }
            return 0;
        }
        cur = dir.parent();
    }
    0
}

impl FractalstylerState {
    /// Ensure the styles folder is discovered for `workspace` and load the default file.
    pub fn ensure_initialized(&mut self, workspace: Option<&Path>) {
        let ws = workspace.map(Path::to_path_buf);
        if self.initialized && self.last_workspace == ws {
            self.refresh_files();
            return;
        }
        self.flush_save();
        self.initialized = true;
        self.last_workspace = ws.clone();
        // A saved folder that is gone falls back to the project's own folder; the saved path stays,
        // so it comes back when the folder exists again.
        self.styles_dir = self
            .override_dir
            .clone()
            .filter(|dir| dir_exists(dir))
            .or_else(|| discover_styles_dir(ws.as_deref()));
        self.load_initial_file();
    }

    /// Manually select a styles folder (from native folder picker).
    pub fn set_styles_dir(&mut self, dir: PathBuf) {
        self.flush_save();
        self.override_dir = Some(dir.clone());
        self.styles_dir = Some(dir);
        self.initialized = true;
        self.load_initial_file();
    }

    fn load_initial_file(&mut self) {
        self.refresh_files();
        self.registry_count = self
            .styles_dir
            .as_deref()
            .map_or(0, count_registry_entries);
        let chosen = if self.files.iter().any(|f| f.filename == DEFAULT_FILE) {
            Some(DEFAULT_FILE.to_owned())
        } else {
            self.files.first().map(|f| f.filename.clone())
        };
        if let Some(file) = chosen {
            self.load_file(&file, None);
        } else {
            self.current_file.clear();
            self.body.set_text("");
            self.last_saved.clear();
        }
    }

    /// Refresh the list of style files in `self.styles_dir`.
    pub fn refresh_files(&mut self) {
        self.files = self
            .styles_dir
            .as_deref()
            .map(read_styles_dir)
            .unwrap_or_default();
    }

    /// Load `filename` from `self.styles_dir` into the embedded editor, optionally jumping to `target_line` (1-based).
    #[allow(
        clippy::disallowed_methods,
        reason = "Fractalstyler reads local style files from the project styles folder"
    )]
    pub fn load_file(&mut self, filename: &str, target_line: Option<usize>) {
        self.flush_save();
        let Some(dir) = &self.styles_dir else {
            return;
        };
        let path = dir.join(filename);
        let Ok(content) = fs::read_to_string(&path) else {
            return;
        };
        self.current_file = filename.to_owned();
        self.body.set_text(&content);
        if let Some(line_num) = target_line
            && line_num > 0
        {
            let target_idx = line_num.saturating_sub(1);
            let mut offset = 0usize;
            for (i, line) in content.split('\n').enumerate() {
                if i == target_idx {
                    break;
                }
                offset += line.len() + 1;
            }
            let pos = offset.min(content.len());
            self.body.set_caret(pos, false);
        } else {
            self.body.set_caret(0, false);
        }
        self.last_saved = content;
        self.save_due = None;
        self.drawer_open = false;
        self.search_open = false;
    }

    /// Create a new `.sass` (or explicit extension) file in `self.styles_dir`.
    #[allow(
        clippy::disallowed_methods,
        reason = "Fractalstyler creates new style files inside the project styles folder"
    )]
    pub fn create_file(&mut self, raw: &str) -> Option<String> {
        let Some(dir) = self.styles_dir.clone() else {
            return Some("Fractalstyler: pick a styles folder first".to_owned());
        };
        let mut name = raw.trim().to_owned();
        if name.is_empty()
            || name
                .chars()
                .any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        {
            return Some("Fractalstyler: invalid filename".to_owned());
        }
        if !name.contains('.') {
            name.push_str(".sass");
        }
        let path = dir.join(&name);
        if path.exists() {
            self.load_file(&name, None);
            return Some(format!("Fractalstyler: opened existing {name}"));
        }
        let initial = "@use '00_config' as *\n@use '00_tokens' as *\n\n";
        if fs::write(&path, initial).is_ok() {
            self.refresh_files();
            self.load_file(&name, Some(3));
            Some(format!("Fractalstyler: created {name}"))
        } else {
            Some(format!("Fractalstyler: failed to create {name}"))
        }
    }

    /// Toggle pin state for `filename`.
    pub fn toggle_pin(&mut self, filename: &str) {
        if filename.is_empty() {
            return;
        }
        if let Some(pos) = self.pinned.iter().position(|f| f == filename) {
            self.pinned.remove(pos);
        } else {
            self.pinned.push(filename.to_owned());
        }
    }

    /// Return whether `filename` is currently pinned.
    pub fn is_pinned(&self, filename: &str) -> bool {
        self.pinned.iter().any(|f| f == filename)
    }

    /// Pinned files that actually exist in the current styles folder.
    pub fn existing_pinned(&self) -> Vec<&str> {
        self.pinned
            .iter()
            .filter(|p| self.files.iter().any(|f| &f.filename == *p))
            .map(String::as_str)
            .collect()
    }

    /// Run a case-insensitive substring search across all style files in `self.styles_dir`.
    #[allow(
        clippy::disallowed_methods,
        reason = "Fractalstyler searches local style files in the project styles folder"
    )]
    pub fn run_search(&mut self) {
        self.search_results.clear();
        self.search_selected = 0;
        self.search_scroll = 0.0;
        let q = self.search_query.text().trim().to_ascii_lowercase();
        if q.is_empty() {
            return;
        }
        let Some(dir) = &self.styles_dir else {
            return;
        };
        for item in &self.files {
            let content = if item.filename == self.current_file {
                self.body.text().to_owned()
            } else {
                let Ok(s) = fs::read_to_string(dir.join(&item.filename)) else {
                    continue;
                };
                s
            };
            for (idx, line) in content.lines().enumerate() {
                if line.to_ascii_lowercase().contains(&q) {
                    self.search_results.push(StyleSearchMatch {
                        filename: item.filename.clone(),
                        line: idx + 1,
                        line_text: line.trim().to_owned(),
                    });
                    if self.search_results.len() >= 100 {
                        return;
                    }
                }
            }
        }
    }

    /// Schedule a debounced save after editing the Sass body.
    pub fn mark_dirty(&mut self) {
        self.save_due = Some(Instant::now() + SAVE_DEBOUNCE);
    }

    /// Flush pending edits to disk immediately.
    #[allow(
        clippy::disallowed_methods,
        reason = "Fractalstyler auto-saves edited style files to the local styles folder"
    )]
    pub fn flush_save(&mut self) {
        self.save_due = None;
        let Some(dir) = &self.styles_dir else {
            return;
        };
        if self.current_file.is_empty() {
            return;
        }
        let text = self.body.text();
        if text == self.last_saved {
            return;
        }
        if fs::write(dir.join(&self.current_file), text).is_ok() {
            self.last_saved = text.to_owned();
        }
    }

    /// Full path of the currently open style file, if any.
    pub fn current_path(&self) -> Option<PathBuf> {
        let dir = self.styles_dir.as_ref()?;
        (!self.current_file.is_empty()).then(|| dir.join(&self.current_file))
    }

    /// 1-based line number of the caret inside `self.body`.
    pub fn caret_line(&self) -> usize {
        let caret = self.body.caret().min(self.body.text().len());
        self.body.text()[..caret].bytes().filter(|&b| b == b'\n').count() + 1
    }
}

impl App {
    /// Handle pointer press inside Fractalstyler.
    pub(super) fn press_fractalstyler_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        match hit {
            ToolHit::FractalOpenInEditor => {
                self.tools.fractalstyler.flush_save();
                let line = self.tools.fractalstyler.caret_line();
                if let Some(path) = self.tools.fractalstyler.current_path() {
                    self.open_path(&path);
                    self.go_to_line(line);
                }
            }
            ToolHit::FractalNewFileToggle => {
                self.tools.fractalstyler.new_file_open = !self.tools.fractalstyler.new_file_open;
                if self.tools.fractalstyler.new_file_open {
                    self.tools.fractalstyler.new_file_input.set_text("");
                    self.tools.fractalstyler.search_open = false;
                    self.tools.fractalstyler.drawer_open = false;
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerNewFile));
                } else {
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
            }
            ToolHit::FractalTogglePin => {
                let current = self.tools.fractalstyler.current_file.clone();
                self.tools.fractalstyler.toggle_pin(&current);
                self.save_fractalstyler_pins();
            }
            ToolHit::FractalToggleSearch => {
                self.tools.fractalstyler.search_open = !self.tools.fractalstyler.search_open;
                if self.tools.fractalstyler.search_open {
                    self.tools.fractalstyler.drawer_open = false;
                    self.tools.fractalstyler.new_file_open = false;
                    self.tools.fractalstyler.refresh_files();
                    self.tools.fractalstyler.run_search();
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerSearch));
                } else {
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
            }
            ToolHit::FractalToggleDrawer => {
                self.tools.fractalstyler.drawer_open = !self.tools.fractalstyler.drawer_open;
                if self.tools.fractalstyler.drawer_open {
                    self.tools.fractalstyler.search_open = false;
                    self.tools.fractalstyler.new_file_open = false;
                    self.tools.fractalstyler.refresh_files();
                    self.tools.fractalstyler.drawer_scroll = 0.0;
                }
            }
            ToolHit::FractalPickFolder => {
                self.pick(Pick::FractalstylerFolder);
            }
            ToolHit::FractalPinnedTab(idx) => {
                let name = self
                    .tools
                    .fractalstyler
                    .existing_pinned()
                    .get(idx)
                    .map(|s| (*s).to_owned());
                if let Some(name) = name {
                    self.tools.fractalstyler.load_file(&name, None);
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
            }
            ToolHit::FractalSearchField => {
                self.set_focus(Focus::Tool(ToolFocus::FractalstylerSearch));
                let pos = self.tools.fractalstyler.search_query.view.position_at(x);
                self.tools.fractalstyler.search_query.set_caret(pos, false);
                self.pointer.drag = crate::app::Drag::Field;
            }
            ToolHit::FractalSearchItem(idx) => {
                if let Some(item) = self.tools.fractalstyler.search_results.get(idx).cloned() {
                    self.tools
                        .fractalstyler
                        .load_file(&item.filename, Some(item.line));
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
            }
            ToolHit::FractalNewFileField => {
                self.set_focus(Focus::Tool(ToolFocus::FractalstylerNewFile));
                let pos = self.tools.fractalstyler.new_file_input.view.position_at(x);
                self.tools.fractalstyler.new_file_input.set_caret(pos, false);
                self.pointer.drag = crate::app::Drag::Field;
            }
            ToolHit::FractalDrawerItem(idx) => {
                if let Some(file) = self.tools.fractalstyler.files.get(idx).cloned() {
                    self.tools.fractalstyler.load_file(&file.filename, None);
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
            }
            ToolHit::FractalDrawerPin(idx) => {
                if let Some(file) = self.tools.fractalstyler.files.get(idx).cloned() {
                    self.tools.fractalstyler.toggle_pin(&file.filename);
                    self.save_fractalstyler_pins();
                }
            }
            ToolHit::FractalBodyField => {
                self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                let pos = self
                    .tools
                    .fractalstyler
                    .body
                    .view
                    .position_at_point(x, y);
                if clicks >= 3 {
                    self.tools.fractalstyler.body.select_all();
                } else if clicks == 2 {
                    self.tools.fractalstyler.body.select_word_at(pos);
                } else {
                    self.tools
                        .fractalstyler
                        .body
                        .set_caret(pos, self.pointer.modifiers.shift_key());
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::FractalPanel => {
                self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
            }
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// Read the saved styles folder and pins from `state.json` once, before the tool first starts.
    pub(in crate::app) fn load_saved_fractalstyler(&mut self) {
        let fs = &mut self.tools.fractalstyler;
        if fs.saved_loaded {
            return;
        }
        fs.saved_loaded = true;
        if fs.override_dir.is_none() {
            fs.override_dir = self.state.fractalstyler_dir.clone();
        }
        if let Some(pinned) = &self.state.fractalstyler_pinned {
            fs.pinned = pinned.clone();
        }
    }

    /// Use `dir` as the styles folder in every project, and save it in `state.json`.
    pub(in crate::app) fn set_fractalstyler_dir(&mut self, dir: PathBuf) {
        self.load_saved_fractalstyler();
        self.tools.fractalstyler.set_styles_dir(dir.clone());
        self.update_state(move |state| state.fractalstyler_dir = Some(dir));
    }

    /// Save the pinned style files in `state.json`.
    pub(in crate::app) fn save_fractalstyler_pins(&mut self) {
        let pinned = self.tools.fractalstyler.pinned.clone();
        self.update_state(move |state| state.fractalstyler_pinned = Some(pinned));
    }

    /// Navigate to a 1-based line in the active main editor document (helper for Open in Editor).
    fn go_to_line(&mut self, line: usize) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let total = doc.text().line_count();
        let target = line.saturating_sub(1).min(total.saturating_sub(1));
        let ch = doc.text().line_start(target);
        doc.set_selections(vec![winc_core::Selection::point(ch)], 0);
        self.ensure_caret_visible();
    }
}
