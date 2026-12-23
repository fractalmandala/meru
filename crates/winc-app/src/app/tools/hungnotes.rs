//! Hungnotes right-panel tool: distraction-free Markdown scratchpad stored in `~/.hungnotes`.
//!
//! Ported from `hungnotes/src/extension.ts`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpui_render::Rect;

use super::{ToolFocus, ToolHit};
use crate::app::{App, Focus};
use crate::field::TextField;

/// Default template written to every freshly created note.
const DEFAULT_TEMPLATE: &str = "## raw notes\n\n";
/// Debounce delay before auto-saving note edits to disk.
const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);

/// Metadata for a single Markdown note in `~/.hungnotes`.
#[derive(Debug, Clone)]
pub struct NoteEntry {
    /// Filename including `.md` extension.
    pub filename: String,
    /// Display title (filename without `.md`).
    pub title: String,
    /// Modification time in milliseconds since UNIX epoch.
    pub mtime_ms: u64,
    /// File size in bytes.
    pub size: u64,
}

/// Persistent state for the Hungnotes right-side panel.
pub struct HungnotesState {
    /// Whether the panel has run its first-open session initialization.
    pub initialized: bool,
    /// Directory storing `.md` notes (defaults to `~/.hungnotes`).
    pub dir: PathBuf,
    /// Active note filename (e.g. `2026-12-20.md`).
    pub current_file: String,
    /// Editable note title (without `.md`).
    pub title: TextField,
    /// Editable Markdown note body.
    pub body: TextField,
    /// Whether the previous-docs drawer is open.
    pub drawer_open: bool,
    /// Cached list of `.md` notes sorted newest-first.
    pub notes: Vec<NoteEntry>,
    /// Scroll offset inside the previous-docs drawer.
    pub drawer_scroll: f32,
    /// Maximum scroll inside the previous-docs drawer.
    pub drawer_max_scroll: f32,
    /// Pending debounced save deadline, if modified.
    pub save_due: Option<Instant>,
    /// Last saved body text (avoids redundant writes).
    last_saved: String,
    /// Last drawn body viewport rect.
    pub body_rect: Rect,
    /// Last drawn drawer viewport rect.
    pub drawer_rect: Rect,
}

impl Default for HungnotesState {
    fn default() -> Self {
        Self {
            initialized: false,
            dir: default_notes_dir(),
            current_file: String::new(),
            title: TextField::default(),
            body: TextField::multiline().keeping_tabs(),
            drawer_open: false,
            notes: Vec::new(),
            drawer_scroll: 0.0,
            drawer_max_scroll: 0.0,
            save_due: None,
            last_saved: String::new(),
            body_rect: Rect::default(),
            drawer_rect: Rect::default(),
        }
    }
}

fn default_notes_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(".hungnotes");
    }
    PathBuf::from(".hungnotes")
}

/// Format today's local (or UTC fallback) date as `YYYY-MM-DD` without external crates.
fn today_date_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    // Civil date from Unix days (Howard Hinnant's algorithm, UTC).
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn sanitize_note_title(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(".md");
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() {
            out.push('-');
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

#[allow(
    clippy::disallowed_methods,
    reason = "Hungnotes stores user scratchpad notes locally in ~/.hungnotes"
)]
fn ensure_dir(dir: &Path) {
    let _ = fs::create_dir_all(dir);
}

#[allow(
    clippy::disallowed_methods,
    reason = "Hungnotes reads local ~/.hungnotes directory entries"
)]
fn list_notes(dir: &Path) -> Vec<NoteEntry> {
    ensure_dir(dir);
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".md") || name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64);
        entries.push(NoteEntry {
            title: name.trim_end_matches(".md").to_owned(),
            filename: name.to_owned(),
            mtime_ms,
            size: meta.len(),
        });
    }
    entries.sort_by(|a, b| {
        b.mtime_ms
            .cmp(&a.mtime_ms)
            .then_with(|| b.filename.cmp(&a.filename))
    });
    entries
}

#[allow(
    clippy::disallowed_methods,
    reason = "Hungnotes creates and writes local scratchpad files in ~/.hungnotes"
)]
fn next_dated_filename(dir: &Path) -> String {
    ensure_dir(dir);
    let base = today_date_string();
    let mut candidate = format!("{base}.md");
    let mut n = 1usize;
    loop {
        let path = dir.join(&candidate);
        if !path.exists() {
            return candidate;
        }
        // Reuse an empty or untouched-template note from today.
        if let Ok(content) = fs::read_to_string(&path)
            && (content.trim().is_empty() || content.trim() == DEFAULT_TEMPLATE.trim())
        {
            return candidate;
        }
        candidate = format!("{base}-{n}.md");
        n += 1;
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "Hungnotes creates a new dated local scratchpad file in ~/.hungnotes"
)]
fn next_strictly_new_filename(dir: &Path) -> String {
    ensure_dir(dir);
    let base = today_date_string();
    let mut candidate = format!("{base}.md");
    let mut n = 1usize;
    while dir.join(&candidate).exists() {
        candidate = format!("{base}-{n}.md");
        n += 1;
    }
    candidate
}

impl HungnotesState {
    /// Initialize session on first open: ensure `~/.hungnotes` exists and open/create today's note.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes reads and initializes local scratchpad notes in ~/.hungnotes"
    )]
    pub fn ensure_initialized(&mut self) {
        if self.initialized {
            self.refresh_notes();
            return;
        }
        self.initialized = true;
        ensure_dir(&self.dir);
        let filename = next_dated_filename(&self.dir);
        let path = self.dir.join(&filename);
        if !path.exists() {
            let _ = fs::write(&path, DEFAULT_TEMPLATE);
        }
        self.load_file(&filename);
        self.refresh_notes();
    }

    /// Refresh the sorted list of `.md` notes in `~/.hungnotes`.
    pub fn refresh_notes(&mut self) {
        self.notes = list_notes(&self.dir);
    }

    /// Load `filename` from `~/.hungnotes` into the title and body fields.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes reads local scratchpad files from ~/.hungnotes"
    )]
    pub fn load_file(&mut self, filename: &str) {
        self.flush_save();
        let path = self.dir.join(filename);
        let content = fs::read_to_string(&path).unwrap_or_else(|_| DEFAULT_TEMPLATE.to_owned());
        self.current_file = filename.to_owned();
        let title = filename.trim_end_matches(".md");
        self.title.set_text(title);
        self.body.set_text(&content);
        self.body.set_caret(self.body.text().len(), false);
        self.last_saved = content;
        self.save_due = None;
        self.drawer_open = false;
    }

    /// Create a fresh dated `.md` file and switch to it.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes writes new local scratchpad files in ~/.hungnotes"
    )]
    pub fn create_new_note(&mut self) {
        self.flush_save();
        let filename = next_strictly_new_filename(&self.dir);
        let path = self.dir.join(&filename);
        let _ = fs::write(&path, DEFAULT_TEMPLATE);
        self.load_file(&filename);
        self.refresh_notes();
    }

    /// Delete a note from `~/.hungnotes`. If it was the current note, open the newest remaining note or a new one.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes deletes user-selected local scratchpad files from ~/.hungnotes"
    )]
    pub fn delete_note(&mut self, filename: &str) {
        let path = self.dir.join(filename);
        let _ = fs::remove_file(&path);
        self.refresh_notes();
        if self.current_file == filename {
            if let Some(first) = self.notes.first().cloned() {
                self.load_file(&first.filename);
            } else {
                self.create_new_note();
            }
        }
    }

    /// Schedule a debounced save after editing the body.
    pub fn mark_dirty(&mut self) {
        self.save_due = Some(Instant::now() + SAVE_DEBOUNCE);
    }

    /// Write current body to disk immediately if modified.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes auto-saves scratchpad edits locally to ~/.hungnotes"
    )]
    pub fn flush_save(&mut self) {
        self.save_due = None;
        if self.current_file.is_empty() {
            return;
        }
        let text = self.body.text();
        if text == self.last_saved {
            return;
        }
        ensure_dir(&self.dir);
        let path = self.dir.join(&self.current_file);
        if fs::write(&path, text).is_ok() {
            self.last_saved = text.to_owned();
        }
    }

    /// Rename the active `.md` file based on the title input field.
    #[allow(
        clippy::disallowed_methods,
        reason = "Hungnotes renames local scratchpad files inside ~/.hungnotes"
    )]
    pub fn commit_title_rename(&mut self) -> Option<String> {
        self.flush_save();
        let clean = sanitize_note_title(self.title.text());
        if clean.is_empty() || self.current_file.is_empty() {
            let current_title = self.current_file.trim_end_matches(".md").to_owned();
            self.title.set_text(&current_title);
            return None;
        }
        let next_file = format!("{clean}.md");
        if next_file == self.current_file {
            self.title.set_text(&clean);
            return None;
        }
        let old_path = self.dir.join(&self.current_file);
        let new_path = self.dir.join(&next_file);
        if new_path.exists() {
            let current_title = self.current_file.trim_end_matches(".md").to_owned();
            self.title.set_text(&current_title);
            return Some(format!("Hungnotes: {next_file} already exists"));
        }
        if fs::rename(&old_path, &new_path).is_ok() {
            self.current_file = next_file;
            self.title.set_text(&clean);
            self.refresh_notes();
            Some(format!("Hungnotes: renamed to {clean}.md"))
        } else {
            let current_title = self.current_file.trim_end_matches(".md").to_owned();
            self.title.set_text(&current_title);
            None
        }
    }

    /// Full path of the currently loaded note, if any.
    pub fn current_path(&self) -> Option<PathBuf> {
        (!self.current_file.is_empty()).then(|| self.dir.join(&self.current_file))
    }
}

impl App {
    /// Handle pointer press inside Hungnotes.
    pub(super) fn press_hungnotes_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        match hit {
            ToolHit::HungnotesOpenInEditor => {
                self.tools.hungnotes.flush_save();
                if let Some(path) = self.tools.hungnotes.current_path() {
                    self.open_path(&path);
                }
            }
            ToolHit::HungnotesNewNote => {
                self.tools.hungnotes.create_new_note();
                self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
            }
            ToolHit::HungnotesToggleDrawer => {
                self.tools.hungnotes.flush_save();
                self.tools.hungnotes.drawer_open = !self.tools.hungnotes.drawer_open;
                if self.tools.hungnotes.drawer_open {
                    self.tools.hungnotes.refresh_notes();
                    self.tools.hungnotes.drawer_scroll = 0.0;
                }
            }
            ToolHit::HungnotesTitleField => {
                self.set_focus(Focus::Tool(ToolFocus::HungnotesTitle));
                if clicks >= 2 {
                    self.tools.hungnotes.title.select_all();
                } else {
                    let pos = self.tools.hungnotes.title.view.position_at(x);
                    self.tools.hungnotes.title.set_caret(pos, false);
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::HungnotesBodyField => {
                if self.focus == Focus::Tool(ToolFocus::HungnotesTitle)
                    && let Some(msg) = self.tools.hungnotes.commit_title_rename()
                {
                    self.flash(msg);
                }
                self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
                let pos = self.tools.hungnotes.body.view.position_at_point(x, y);
                if clicks >= 3 {
                    self.tools.hungnotes.body.select_all();
                } else if clicks == 2 {
                    self.tools.hungnotes.body.select_word_at(pos);
                } else {
                    self.tools
                        .hungnotes
                        .body
                        .set_caret(pos, self.pointer.modifiers.shift_key());
                    self.pointer.drag = crate::app::Drag::Field;
                }
            }
            ToolHit::HungnotesDrawerItem(idx) => {
                if let Some(note) = self.tools.hungnotes.notes.get(idx).cloned() {
                    self.tools.hungnotes.load_file(&note.filename);
                    self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
                }
            }
            ToolHit::HungnotesDrawerDelete(idx) => {
                if let Some(note) = self.tools.hungnotes.notes.get(idx).cloned() {
                    self.tools.hungnotes.delete_note(&note.filename);
                }
            }
            ToolHit::HungnotesPanel => {
                if self.focus == Focus::Tool(ToolFocus::HungnotesTitle)
                    && let Some(msg) = self.tools.hungnotes.commit_title_rename()
                {
                    self.flash(msg);
                }
                self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
            }
            _ => {}
        }
        self.reset_blink();
        self.request_redraw();
    }
}
