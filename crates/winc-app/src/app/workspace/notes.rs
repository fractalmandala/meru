//! Notes mode: a virtual tree of markdown folders, not one vault.
//!
//! A folder counts when it has `.fdesign-md.yaml` at its root. The groups are
//! labels, not folders. Quick notes live in one directory, shared with Hungnotes.
#![allow(
    clippy::disallowed_methods,
    reason = "notes mode only reads and writes markdown on this machine, under the home folder"
)]

use std::fs;
use std::path::{Path, PathBuf};


use cpui_render::Rect;

use super::super::App;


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

/// The scanned notes tree and its scroll position.
#[derive(Debug, Default)]
pub struct NotesIndex {
    pub rows: Vec<NotesRow>,
    pub scroll: f32,
    pub max_scroll: f32,
    pub(crate) scanned: bool,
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

    pub(crate) fn rescan_notes(&mut self) {
        self.notes.rows = scan(&home(), &self.notes_dir());
        self.notes.scanned = true;
        self.notes.scroll = 0.0;
    }

    pub(crate) fn ensure_notes(&mut self) {
        if !self.notes.scanned {
            self.rescan_notes();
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
    push_group(&mut rows, "Fdesign", &found, home, |path| {
        under(path, &home.join(".fdesign")) || under(path, &home.join("ars-docs"))
    });
    push_group(&mut rows, "Projects", &found, home, |path| {
        under(path, &home.join("fractaldesign")) || under(path, &home.join("projectguppy"))
    });
    push_group(&mut rows, "Wiki", &found, home, |path| {
        under(path, &home.join("wiki"))
    });
    push_group(&mut rows, "Archive", &found, home, |path| {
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
    home: &Path,
    keep: impl Fn(&Path) -> bool,
) {
    rows.push(NotesRow::Group(label));
    let mut items: Vec<_> = found.iter().filter(|item| keep(&item.path)).collect();
    items.sort_by(|a, b| a.title.cmp(&b.title));
    // A folder under ars-docs is Fdesign, not also something else. Callers pass
    // disjoint roots except Archive, which is inside fractalmandala only.
    let _ = home;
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

fn walk_markers(dir: &Path, depth: u8, out: &mut Vec<Applicable>) {
    if depth > 8 || !dir.is_dir() {
        return;
    }
    let marker = dir.join(MARKER);
    if marker.is_file()
        && let Some(item) = read_marker(dir, &marker)
    {
        out.push(item);
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if SKIP.contains(&name) || name.starts_with('.') && name != ".fdesign" {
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
    for entry in rd.flatten() {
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

    #[test]
    fn a_marker_lists_its_title_and_included_folders() {
        let dir = std::env::temp_dir().join(format!("meru-notes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(MARKER),
            "title: FDesign\nfiles: true\ninclude:\n  - workstamps\n  - phase01\n",
        )
        .unwrap();
        let item = read_marker(&dir, &dir.join(MARKER)).unwrap();
        assert_eq!(item.title, "FDesign");
        assert!(item.files_here);
        assert_eq!(item.include, ["workstamps", "phase01"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
