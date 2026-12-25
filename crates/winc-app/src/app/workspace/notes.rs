//! Notes mode: a virtual tree of markdown folders, not one vault.
//!
//! A folder counts when it has `.fdesign-md.yaml` at its root. That folder's own
//! markdown files show only when `files: true`. Subfolders show only when the
//! marker lists them in `include`. Removing a folder from `include` hides it and
//! everything in it. The groups (Fdesign, Projects, Wiki, Archive, Notes, Other)
//! are labels, not folders.
//!
//! The scan runs on a background thread. The previous tree stays on screen while
//! a fresh scan runs, so opening Notes never blocks the window.
#![allow(
    clippy::disallowed_methods,
    reason = "notes mode only reads and writes markdown on this machine, under the home folder"
)]

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use cpui_render::Rect;

use super::super::App;
use crate::field::TextField;

const MARKER: &str = ".fdesign-md.yaml";
const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".build",
    "Library",
    ".Trash",
];

/// One row in the notes sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesRow {
    /// A virtual group. Not a folder.
    Group(&'static str),
    /// An applicable folder, or the quick-notes directory.
    Folder { title: String, path: PathBuf, depth: u8 },
    /// A markdown file.
    File { name: String, path: PathBuf, depth: u8 },
}

impl NotesRow {
    fn depth(&self) -> u8 {
        match self {
            NotesRow::Group(_) => 0,
            NotesRow::Folder { depth, .. } | NotesRow::File { depth, .. } => *depth,
        }
    }

    /// Collapse key for a group or folder row.
    fn key(&self) -> Option<String> {
        match self {
            NotesRow::Group(label) => Some(format!("G:{label}")),
            NotesRow::Folder { path, .. } => Some(format!("F:{}", path.display())),
            NotesRow::File { .. } => None,
        }
    }
}

/// The scanned notes tree, its fold state, filter, and scroll position.
#[derive(Default)]
pub struct NotesIndex {
    /// Visible rows: the model tree with collapsed branches and the filter applied.
    pub rows: Vec<NotesRow>,
    /// Collapsed group and folder keys.
    pub collapsed: HashSet<String>,
    /// Name filter text.
    pub filter: TextField,
    /// Vertical scroll offset (logical pixels).
    pub scroll: f32,
    /// Maximum scroll computed during the last frame.
    pub max_scroll: f32,
    pub(crate) scanned: bool,
    scanning: bool,
    receiver: Option<mpsc::Receiver<Vec<NotesRow>>>,
    last_poll: Option<Instant>,
    pub(crate) model: Vec<NotesRow>,
}

impl NotesIndex {
    /// Rebuild the visible rows from the model, the folds, and the filter.
    pub fn rebuild_visible(&mut self) {
        let query = self.filter.text().trim().to_ascii_lowercase();
        let filtering = !query.is_empty();
        let mut keep: HashSet<usize> = HashSet::new();
        if filtering {
            // A row stays when it matches, or when a later deeper row matches.
            for (i, row) in self.model.iter().enumerate() {
                let matched = match row {
                    NotesRow::File { name, .. } => name.to_ascii_lowercase().contains(&query),
                    _ => false,
                };
                if matched {
                    let mut j = i;
                    keep.insert(i);
                    while j > 0 {
                        j -= 1;
                        if self.model[j].depth() < row.depth() {
                            keep.insert(j);
                            if self.model[j].depth() == 0 {
                                break;
                            }
                        }
                    }
                }
            }
        }
        let mut rows = Vec::new();
        let mut skip_below: Option<u8> = None;
        for (i, row) in self.model.iter().enumerate() {
            if let Some(depth) = skip_below {
                if row.depth() > depth {
                    continue;
                }
                skip_below = None;
            }
            if filtering && !keep.contains(&i) {
                continue;
            }
            if !filtering
                && let Some(key) = row.key()
                && self.collapsed.contains(&key)
            {
                skip_below = Some(row.depth());
            }
            rows.push(row.clone());
        }
        self.rows = rows;
        self.scroll = 0.0;
    }

    /// Whether a background scan is running.
    pub fn scanning(&self) -> bool {
        self.scanning
    }
}

/// The folder new notes and Hungnotes share.
pub fn quicknotes_dir(configured: Option<&str>) -> PathBuf {
    if let Some(path) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(path);
    }
    home().join("ars-docs/alldocs/00quicknotes")
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

struct Applicable {
    title: String,
    path: PathBuf,
    files_here: bool,
    include: Vec<String>,
}

impl App {
    pub(crate) fn notes_dir(&self) -> PathBuf {
        quicknotes_dir(self.config.notes_dir.as_deref())
    }

    /// The add-note button, left of the sidebar view tabs.
    pub(crate) fn notes_add_rect(&self) -> Option<Rect> {
        let (rect, _) = self.sidebar_tabs().into_iter().next()?;
        let add = Rect::new(rect.x - 28.0, rect.y, 22.0, rect.h);
        (add.x > self.layout.sidebar_button.right()).then_some(add)
    }

    /// Show the notes tree. Clicking the notes tab again returns to files.
    /// Starts a background scan; the previous tree (or a loading line) shows at once.
    pub(in crate::app) fn toggle_notes_mode(&mut self) {
        use crate::layout::SidebarView;
        if self.panels.sidebar.view == SidebarView::Notes {
            self.show_files();
            return;
        }
        self.rescan_notes();
        self.set_sidebar_view(SidebarView::Notes);
        self.set_focus(crate::app::Focus::Tree);
        self.relayout();
        self.request_redraw();
    }

    /// Start a background scan unless one is already running.
    pub(crate) fn rescan_notes(&mut self) {
        if self.notes.scanning {
            return;
        }
        self.notes.scanning = true;
        self.notes.last_poll = None;
        let (tx, rx) = mpsc::channel();
        let root = home();
        let notes_dir = self.notes_dir();
        std::thread::spawn(move || {
            let _ = tx.send(scan(&root, &notes_dir));
        });
        self.notes.receiver = Some(rx);
    }

    /// Poll the background scan. Called every frame while Notes is drawn.
    pub(crate) fn ensure_notes(&mut self) {
        if !self.notes.scanning {
            return;
        }
        let now = Instant::now();
        if self
            .notes
            .last_poll
            .is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(150))
        {
            return;
        }
        self.notes.last_poll = Some(now);
        let done = match self.notes.receiver.as_ref() {
            Some(rx) => match rx.try_recv() {
                Ok(rows) => Some(rows),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Vec::new()),
            },
            None => None,
        };
        if let Some(rows) = done {
            self.notes.model = rows;
            self.notes.scanned = true;
            self.notes.scanning = false;
            self.notes.receiver = None;
            self.notes.rebuild_visible();
            self.request_redraw();
        } else {
            self.request_redraw();
        }
    }

    /// Toggle one group or folder row open or closed.
    pub(crate) fn toggle_notes_row(&mut self, index: usize) {
        let Some(key) = self.notes.rows.get(index).and_then(NotesRow::key) else {
            return;
        };
        if !self.notes.collapsed.remove(&key) {
            self.notes.collapsed.insert(key);
        }
        self.notes.rebuild_visible();
        self.request_redraw();
    }

    /// The filter field rectangle, shared by the view and the click handler.
    pub(crate) fn notes_filter_rect(&self) -> Rect {
        let header = self.layout.sidebar_header;
        Rect::new(
            self.layout.sidebar.x + 8.0,
            header.bottom() + 6.0,
            (self.layout.sidebar.w - 16.0).max(40.0),
            26.0,
        )
    }

    /// Keys in the notes filter field: Enter opens the first match, Escape clears
    /// the text first and then leaves the field. Everything else edits the field.
    pub(in crate::app) fn on_key_notes_filter(
        &mut self,
        event: &winit::event::KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        use winit::keyboard::{Key, NamedKey};
        match &event.logical_key {
            Key::Named(NamedKey::Escape) if !self.notes.filter.text().is_empty() => {
                self.edit_field(|f| {
                    f.set_text("");
                    true
                });
            }
            Key::Named(NamedKey::Escape) => {
                self.set_focus(crate::app::Focus::Tree);
            }
            Key::Named(NamedKey::Enter) => {
                self.open_first_notes_file();
            }
            _ => self.on_key_field(event, base, cmd),
        }
    }

    /// Open the first visible file (Enter in the filter field).
    pub(crate) fn open_first_notes_file(&mut self) {
        let path = self.notes.rows.iter().find_map(|row| match row {
            NotesRow::File { path, .. } => Some(path.clone()),
            _ => None,
        });
        if let Some(path) = path {
            self.open_path(&path);
        }
    }

    /// The group label under `(x, y)` in Notes mode, for its right-click menu.
    pub(crate) fn notes_group_context_target(&self, x: f32, y: f32) -> Option<String> {
        if self.panels.sidebar.view != crate::layout::SidebarView::Notes {
            return None;
        }
        let index = crate::layout::hit(&self.hits.notes, x, y)?;
        match self.notes.rows.get(index) {
            Some(NotesRow::Group(label)) => Some((*label).to_owned()),
            _ => None,
        }
    }

    /// Make `dir` an applicable notes folder: write its marker when it has none.
    pub(crate) fn add_existing_note_folder(&mut self, dir: &Path) {
        ensure_marker(dir);
        self.rescan_notes();
        self.flash("Added to Notes");
    }

    /// Make the file's folder applicable, then open the file.
    pub(crate) fn add_existing_note_file(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            ensure_marker(parent);
        }
        self.open_path(path);
        self.rescan_notes();
    }

    /// Create a timestamped markdown file in the quick-notes folder and open it.
    pub(in crate::app) fn new_quick_note(&mut self) {
        let dir = self.notes_dir();
        let _ = fs::create_dir_all(&dir);
        let name = next_note_name(&dir);
        let path = dir.join(&name);
        if fs::write(&path, "").is_err() {
            self.flash("Could not create the note");
            return;
        }
        self.open_path(&path);
        if self.tools.hungnotes.initialized {
            self.tools.hungnotes.dir = dir;
            self.tools.hungnotes.load_file(&name);
            self.tools.hungnotes.refresh_notes();
        }
        if self.panels.sidebar.view == crate::layout::SidebarView::Notes {
            self.rescan_notes();
        }
        self.request_redraw();
    }
}

fn ensure_marker(dir: &Path) {
    let marker = dir.join(MARKER);
    if marker.exists() {
        return;
    }
    let _ = fs::create_dir_all(dir);
    let title = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Notes");
    let _ = fs::write(marker, format!("version: 1\ntitle: {title}\nfiles: true\n"));
}

fn scan(home: &Path, notes_dir: &Path) -> Vec<NotesRow> {
    let mut found = Vec::new();
    for root in [
        home.join(".fdesign"),
        home.join("ars-docs"),
        home.join("fractaldesign"),
        home.join("projectguppy"),
        home.join("wiki"),
        home.join("fractalmandala"),
    ] {
        walk_markers(&root, 0, &mut found);
    }
    let mut rows = Vec::new();
    push_group(&mut rows, "Fdesign", &found, |path| {
        under(path, &home.join(".fdesign")) || under(path, &home.join("ars-docs"))
    });
    push_group(&mut rows, "Projects", &found, |path| {
        under(path, &home.join("fractaldesign")) || under(path, &home.join("projectguppy"))
    });
    push_group(&mut rows, "Wiki", &found, |path| {
        under(path, &home.join("wiki"))
    });
    push_group(&mut rows, "Archive", &found, |path| {
        under(path, &home.join("fractalmandala"))
    });
    rows.push(NotesRow::Group("Notes"));
    rows.push(NotesRow::Folder {
        title: "Quick notes".into(),
        path: notes_dir.to_path_buf(),
        depth: 1,
    });
    for file in markdown_in(notes_dir, false) {
        rows.push(file_row(file, 2));
    }
    rows.push(NotesRow::Group("Other"));
    for dir in [home.join("Downloads"), home.join("Desktop")] {
        for file in markdown_in(&dir, false) {
            rows.push(file_row(file, 1));
        }
    }
    rows
}

fn push_group(
    rows: &mut Vec<NotesRow>,
    label: &'static str,
    found: &[Applicable],
    keep: impl Fn(&Path) -> bool,
) {
    rows.push(NotesRow::Group(label));
    let mut items: Vec<_> = found.iter().filter(|item| keep(&item.path)).collect();
    items.sort_by(|a, b| a.title.cmp(&b.title));
    for item in items {
        rows.push(NotesRow::Folder {
            title: item.title.clone(),
            path: item.path.clone(),
            depth: 1,
        });
        if item.files_here {
            for file in markdown_in(&item.path, false) {
                rows.push(file_row(file, 2));
            }
        }
        for name in &item.include {
            let child = item.path.join(name);
            if !child.is_dir() {
                continue;
            }
            rows.push(NotesRow::Folder {
                title: name.clone(),
                path: child.clone(),
                depth: 2,
            });
            for file in markdown_in(&child, true) {
                rows.push(file_row(file, 3));
            }
        }
    }
}

fn file_row(path: PathBuf, depth: u8) -> NotesRow {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note.md")
        .to_owned();
    NotesRow::File { name, path, depth }
}

fn under(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

/// Find applicable folders under `dir`. A folder with a marker is recorded and
/// its subtree is not walked: what shows inside it is governed by its own
/// marker (`files` and `include`), never by a nested marker.
fn walk_markers(dir: &Path, depth: u8, out: &mut Vec<Applicable>) {
    if depth > 8 || !dir.is_dir() {
        return;
    }
    let marker = dir.join(MARKER);
    if marker.is_file() {
        if let Some(item) = read_marker(dir, &marker) {
            out.push(item);
        }
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if SKIP.contains(&name) || (name.starts_with('.') && name != ".fdesign") {
            continue;
        }
        if path.is_dir() {
            walk_markers(&path, depth + 1, out);
        }
    }
}

fn read_marker(dir: &Path, marker: &Path) -> Option<Applicable> {
    let text = fs::read_to_string(marker).ok()?;
    let mut title = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Notes")
        .to_owned();
    let mut files_here = false;
    let mut include = Vec::new();
    let mut in_include = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("title:") {
            title = rest.trim().trim_matches('"').to_owned();
            in_include = false;
        } else if let Some(rest) = line.strip_prefix("files:") {
            files_here = rest.trim() == "true";
            in_include = false;
        } else if line.starts_with("include:") {
            in_include = true;
        } else if in_include && let Some(item) = line.strip_prefix('-') {
            include.push(item.trim().trim_matches('"').to_owned());
        } else if !line.starts_with('-') {
            in_include = false;
        }
    }
    Some(Applicable {
        title,
        path: dir.to_path_buf(),
        files_here,
        include,
    })
}

fn markdown_in(dir: &Path, nested: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_md(dir, nested, 0, &mut out);
    out.sort();
    out
}

fn collect_md(dir: &Path, nested: bool, depth: u8, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if SKIP.contains(&name) || name.starts_with('.') {
            continue;
        }
        if path.is_file() && is_markdown(name) {
            out.push(path);
        } else if nested && path.is_dir() {
            collect_md(&path, true, depth + 1, out);
        }
    }
}

fn is_markdown(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

fn next_note_name(dir: &Path) -> String {
    let (y, mo, d, h, mi, s) = crate::system::local_time();
    let base = format!("{y:04}-{mo:02}-{d:02}-{h:02}{mi:02}{s:02}");
    let mut name = format!("{base}.md");
    let mut n = 2u32;
    while dir.join(&name).exists() {
        name = format!("{base}-{n}.md");
        n += 1;
    }
    name
}

pub fn row_rect(list: Rect, index: usize, scroll: f32, row_h: f32) -> Rect {
    Rect::new(
        list.x,
        list.y + index as f32 * row_h - scroll,
        list.w,
        row_h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A folder shows only its own files (when `files: true`) and the subfolders
    /// its marker lists. A nested marker never resurrects a removed subfolder.
    #[test]
    fn removed_include_entries_stay_hidden() {
        let home = std::env::temp_dir().join(format!("meru-notes-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let base = home.join("ars-docs/alldocs/00fdesign");
        write(&base.join("own.md"), "x");
        write(&base.join("kept/sub.md"), "x");
        write(&base.join("gone/sub.md"), "x");
        // The removed subfolder even has its own marker. It must stay hidden:
        // the parent marker governs its subtree.
        write(
            &base.join("gone/.fdesign-md.yaml"),
            "title: Gone\nfiles: true\n",
        );
        write(
            &base.join(".fdesign-md.yaml"),
            "title: FDesign\nfiles: true\ninclude:\n  - kept\n",
        );
        let rows = scan(&home, &home.join("ars-docs/alldocs/00quicknotes"));
        let names: Vec<String> = rows
            .iter()
            .map(|r| match r {
                NotesRow::Group(g) => (*g).into(),
                NotesRow::Folder { title, .. } => title.clone(),
                NotesRow::File { name, .. } => name.clone(),
            })
            .collect();
        assert!(names.iter().any(|n| n == "own.md"), "{names:?}");
        assert!(names.iter().any(|n| n == "sub.md"), "{names:?}");
        assert!(names.iter().any(|n| n == "kept"), "{names:?}");
        assert!(!names.iter().any(|n| n == "gone"), "{names:?}");
        assert!(!names.iter().any(|n| n == "Gone"), "{names:?}");
        let _ = fs::remove_dir_all(&home);
    }
}
