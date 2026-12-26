//! Notes mode: a virtual tree of markdown folders, not one vault.
//!
//! The scan follows the Yuj discipline (`apps/yuj`, `MarkedScanner`):
//!
//! - A persisted index (`notes-index.txt` beside the config file) records every
//!   visited folder's mtime stamp, its subfolder names, and the roots found.
//!   Opening Notes shows the indexed roots at once; a background pass confirms.
//! - A pass stats each known folder and reads only those whose stamp changed
//!   (plus anything new under them). Unchanged folders are never re-read.
//!   The first pass (or a damaged index) reads everything.
//! - A folder holding `.fdesign-md.yaml` is one tree: the walk never descends
//!   past it, and nothing inside it becomes a root of its own. What shows inside
//!   is governed by that folder's spec alone: `files`, `include`, `exclude`.
//! - One pass at a time. A rescan requested while busy is dropped; the pass in
//!   flight already sees the latest disk state.
//!
//! The groups (Fdesign, Projects, Wiki, Archive, Notes, Other) are labels, not
//! folders, and they start collapsed.
#![allow(
    clippy::disallowed_methods,
    reason = "notes mode only reads and writes markdown on this machine, under the home folder"
)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use cpui_render::Rect;

use super::super::App;
use crate::field::TextField;

const MARKER: &str = ".fdesign-md.yaml";
const INDEX_HEADER: &str = "!yuj-marked 1";
const INDEX_NAME: &str = "notes-index.txt";
/// Folder names never entered, as in Yuj's scanner.
const SKIP: &[&str] = &[
    "node_modules",
    "Library",
    "target",
    "dist",
    "build",
    "out",
    "vendor",
    "Pods",
    "DerivedData",
    "__pycache__",
    "Applications",
];
/// Deepest level below a search root the walk looks for a marker. Real markers
/// sit within three levels of their root; six leaves room to spare.
const MAX_DEPTH: u8 = 6;
const MAX_DIRS: usize = 400_000;

/// Group labels that start collapsed.
const GROUPS: [&str; 6] = ["Fdesign", "Projects", "Wiki", "Archive", "Notes", "Other"];

/// File order in the notes tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NotesSort {
    /// Alphabetical by name (the file tree's default).
    #[default]
    Name,
    /// Most recently modified first.
    Modified,
}

impl NotesSort {
    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("modified") => NotesSort::Modified,
            _ => NotesSort::Name,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            NotesSort::Name => "name",
            NotesSort::Modified => "modified",
        }
    }

    /// Short label for the header toggle.
    pub fn label(self) -> &'static str {
        match self {
            NotesSort::Name => "A-Z",
            NotesSort::Modified => "Recent",
        }
    }
}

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

/// One indexed folder: mtime stamp, subfolder names, and whether it is marked.
#[derive(Clone)]
struct IndexNode {
    stamp: u64,
    subs: Vec<String>,
    marked: bool,
}

/// The persisted scan index, in Yuj's `marked.txt` format.
#[derive(Clone, Default)]
struct IndexData {
    dirs: HashMap<PathBuf, IndexNode>,
    roots: HashSet<PathBuf>,
}

/// The scanned notes tree, its fold state, filter, and scroll position.
pub struct NotesIndex {
    /// Visible rows: the model tree with collapsed branches and the filter applied.
    pub rows: Vec<NotesRow>,
    /// Collapsed group keys. Groups start collapsed, like the tree root is its
    /// only expanded level (see below).
    pub collapsed: HashSet<String>,
    /// Expanded folder keys. Folders start collapsed, exactly like subfolders
    /// in the file tree: only the root level is open by default.
    pub expanded: HashSet<String>,
    /// Name filter text.
    pub filter: TextField,
    /// Vertical scroll offset (logical pixels).
    pub scroll: f32,
    /// Maximum scroll computed during the last frame.
    pub max_scroll: f32,
    pub(crate) scanned: bool,
    scanning: bool,
    receiver: Option<mpsc::Receiver<(Vec<NotesRow>, IndexData)>>,
    last_poll: Option<Instant>,
    pub(crate) model: Vec<NotesRow>,
    index: IndexData,
    index_loaded: bool,
    /// A note to reveal under Notes > Quick notes (or its folder) and scroll into view.
    pending_reveal: Option<PathBuf>,
    /// A `--notes` request received at launch, applied once the first window exists.
    startup_notes: Option<Option<PathBuf>>,
}

impl Default for NotesIndex {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            collapsed: GROUPS.iter().map(|g| format!("G:{g}")).collect(),
            expanded: HashSet::new(),
            filter: TextField::default(),
            scroll: 0.0,
            max_scroll: 0.0,
            scanned: false,
            scanning: false,
            receiver: None,
            last_poll: None,
            model: Vec::new(),
            index: IndexData::default(),
            index_loaded: false,
            pending_reveal: None,
            startup_notes: None,
        }
    }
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
                    NotesRow::File { name, path, .. } => {
                        name.to_ascii_lowercase().contains(&query)
                            || path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .is_some_and(|n| n.to_ascii_lowercase().contains(&query))
                    }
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
            if !filtering {
                let shut = match row {
                    NotesRow::Group(_) => row
                        .key()
                        .is_some_and(|key| self.collapsed.contains(&key)),
                    NotesRow::Folder { .. } => row
                        .key()
                        .is_some_and(|key| !self.expanded.contains(&key)),
                    NotesRow::File { .. } => false,
                };
                if shut {
                    skip_below = Some(row.depth());
                }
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

/// The six search roots, one per group in the spec.
fn search_bases(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".fdesign"),
        home.join("ars-docs"),
        home.join("fractaldesign"),
        home.join("projectguppy"),
        home.join("wiki"),
        home.join("fractalmandala"),
    ]
}

fn index_path() -> Option<PathBuf> {
    winc_config::config_path().map(|p| p.with_file_name(INDEX_NAME))
}

/// Modification time in nanoseconds since the epoch; 0 when unreadable.
fn stamp(path: &Path) -> u64 {
    fs::symlink_metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
}

impl IndexData {
    fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&text)
    }

    fn parse(text: &str) -> Self {
        let mut idx = Self::default();
        if !text.starts_with(INDEX_HEADER) {
            return idx;
        }
        for line in text.lines().skip(1) {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 2 {
                continue;
            }
            match parts[0] {
                "dir" if parts.len() >= 3 => {
                    if let Ok(stamp) = parts[1].parse::<u64>() {
                        idx.dirs.insert(
                            PathBuf::from(parts[2]),
                            IndexNode {
                                stamp,
                                subs: parts[3..].iter().map(|s| (*s).to_owned()).collect(),
                                marked: false,
                            },
                        );
                    }
                }
                "root" => {
                    idx.roots.insert(PathBuf::from(parts[1]));
                }
                _ => {}
            }
        }
        for root in &idx.roots {
            if let Some(node) = idx.dirs.get_mut(root) {
                node.marked = true;
            }
        }
        idx
    }

    fn save_text(&self) -> String {
        let mut out = format!("{INDEX_HEADER}\n");
        let mut dirs: Vec<_> = self.dirs.iter().collect();
        dirs.sort_by(|a, b| a.0.cmp(b.0));
        for (dir, node) in dirs {
            out.push_str(&format!("dir\t{}\t{}", node.stamp, dir.display()));
            for sub in &node.subs {
                out.push('\t');
                out.push_str(sub);
            }
            out.push('\n');
        }
        let mut roots: Vec<_> = self.roots.iter().collect();
        roots.sort();
        for root in roots {
            out.push_str(&format!("root\t{}\n", root.display()));
        }
        out
    }

    fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("txt.tmp");
        if fs::write(&tmp, self.save_text()).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

/// One incremental pass over `bases`, Yuj-style. Returns the roots found and how
/// many folders were actually read. Unchanged folders (same stamp) are not read:
/// their recorded subfolders are walked instead.
fn run_pass(bases: &[PathBuf], index: &mut IndexData, full: bool) -> (Vec<PathBuf>, usize) {
    let full = full || index.dirs.is_empty();
    let mut found: HashSet<PathBuf> = if full {
        HashSet::new()
    } else {
        index.roots.clone()
    };
    let mut seen: HashSet<PathBuf> = HashSet::with_capacity(index.dirs.len());
    let mut visited = 0usize;
    let mut read = 0usize;
    let mut stack: Vec<(PathBuf, u8)> = bases.iter().map(|b| (b.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        if visited >= MAX_DIRS {
            break;
        }
        visited += 1;
        let now = stamp(&dir);
        if !full
            && now != 0
            && let Some(cached) = index.dirs.get(&dir)
            && cached.stamp == now
        {
            seen.insert(dir.clone());
            if depth < MAX_DEPTH {
                for sub in &cached.subs {
                    stack.push((dir.join(sub), depth + 1));
                }
            }
            continue;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        read += 1;
        let mut marked = false;
        let mut under: Vec<String> = Vec::new();
        for entry in rd.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if kind.is_file() && name == MARKER {
                marked = true;
                continue;
            }
            // Dot names and skipped names are never entered; symlinks to
            // directories are not followed (file_type does not follow).
            if kind.is_dir() && !name.starts_with('.') && !SKIP.contains(&name) {
                under.push(name.to_owned());
            }
        }
        seen.insert(dir.clone());
        index.dirs.insert(
            dir.clone(),
            IndexNode {
                stamp: now,
                subs: if marked { Vec::new() } else { under.clone() },
                marked,
            },
        );
        if marked {
            found.insert(dir);
            continue;
        }
        found.remove(&dir);
        if depth < MAX_DEPTH {
            for sub in under {
                stack.push((dir.join(sub), depth + 1));
            }
        }
    }
    // Gone from disk, lost its marker unseen, or nested inside another root.
    found.retain(|root| root.join(MARKER).is_file());
    let outer: Vec<PathBuf> = found.iter().cloned().collect();
    found.retain(|root| {
        !outer
            .iter()
            .any(|o| o != root && root.starts_with(o))
    });
    index.dirs.retain(|dir, _| seen.contains(dir));
    index.roots = found.iter().cloned().collect();
    let mut roots: Vec<PathBuf> = found.into_iter().collect();
    roots.sort();
    (roots, read)
}

struct Applicable {
    title: String,
    path: PathBuf,
    files: bool,
    include: Vec<String>,
    exclude: Vec<String>,
}

impl Applicable {
    /// The whole folder: the fallback when the spec cannot be read or parsed.
    fn whole(path: PathBuf) -> Self {
        Self {
            title: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Notes")
                .to_owned(),
            path,
            files: true,
            include: vec!["*".to_owned()],
            exclude: Vec::new(),
        }
    }

    fn excluded(&self, rel: &str) -> bool {
        self.exclude
            .iter()
            .any(|e| e != "*" && (rel == e || under_rel(rel, e)))
    }
}

/// Is `rel` strictly inside `path`? (`a/b` is under `a`.)
fn under_rel(rel: &str, path: &str) -> bool {
    rel.len() > path.len()
        && rel.starts_with(path)
        && rel.as_bytes().get(path.len()) == Some(&b'/')
}

/// Read a folder's spec. A missing marker means the whole folder; an unreadable
/// or invalid one does the same (a typo must never hide notes), as in Yuj.
fn read_spec(dir: &Path) -> Applicable {
    let marker = dir.join(MARKER);
    let whole = || Applicable::whole(dir.to_path_buf());
    let Ok(text) = fs::read_to_string(&marker) else {
        return whole();
    };
    let mut spec = Applicable {
        title: dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Notes")
            .to_owned(),
        path: dir.to_path_buf(),
        files: true,
        include: Vec::new(),
        exclude: Vec::new(),
    };
    let mut key = String::new();
    let mut invalid = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(item) = line.strip_prefix('-') {
            let item = item.trim().trim_matches('"').trim_matches('\'');
            match key.as_str() {
                "include" => spec.include.push(item.to_owned()),
                "exclude" => spec.exclude.push(item.to_owned()),
                _ => invalid = true,
            }
            continue;
        }
        let Some((k, v)) = line.split_once(':') else {
            invalid = true;
            continue;
        };
        key = k.trim().to_ascii_lowercase();
        let value = v.trim().trim_matches('"').trim_matches('\'');
        match key.as_str() {
            "version" => {
                if !value.is_empty() && value != "1" {
                    invalid = true;
                }
            }
            "title" => {
                if !value.is_empty() {
                    spec.title = value.to_owned();
                }
            }
            "files" => match value {
                "" | "true" | "yes" => spec.files = true,
                "false" | "no" => spec.files = false,
                _ => invalid = true,
            },
            "include" | "exclude" => {
                let items = parse_list(value);
                if key == "include" {
                    spec.include.extend(items);
                } else {
                    spec.exclude.extend(items);
                }
            }
            _ => invalid = true,
        }
    }
    if invalid {
        return whole();
    }
    spec
}

fn parse_list(value: &str) -> Vec<String> {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        inner
            .split(',')
            .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    } else if value.is_empty() {
        Vec::new()
    } else {
        vec![value.to_owned()]
    }
}

impl App {
    pub(crate) fn notes_dir(&self) -> PathBuf {
        quicknotes_dir(self.config.notes_dir.as_deref())
    }

    /// The configured notes file order.
    pub(crate) fn notes_sort(&self) -> NotesSort {
        NotesSort::parse(self.config.notes_sort.as_deref())
    }

    /// Flip the notes file order, remember it, and rescan with the new order.
    pub(crate) fn toggle_notes_sort(&mut self) {
        let next = match self.notes_sort() {
            NotesSort::Name => NotesSort::Modified,
            NotesSort::Modified => NotesSort::Name,
        };
        self.config.notes_sort = Some(next.as_str().to_owned());
        self.save_config();
        self.rescan_notes();
        self.request_redraw();
    }

    /// The add-note button, left of the sidebar view tabs.
    pub(crate) fn notes_add_rect(&self) -> Option<Rect> {
        let (rect, _) = self.sidebar_tabs().into_iter().next()?;
        let add = Rect::new(rect.x - 28.0, rect.y, 22.0, rect.h);
        (add.x > self.layout.sidebar_button.right()).then_some(add)
    }

    /// Show the notes tree. Clicking the notes tab again returns to files.
    /// The indexed roots show at once; a background pass confirms them.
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

    /// Start one background pass unless one is already running. On the first
    /// entry the persisted index is loaded and its roots are shown at once,
    /// the way Yuj shows the last pass's roots before confirming them.
    pub(crate) fn rescan_notes(&mut self) {
        if self.notes.receiver.is_some() {
            return;
        }
        if !self.notes.index_loaded {
            self.notes.index_loaded = true;
            if let Some(path) = index_path() {
                self.notes.index = IndexData::load(&path);
            }
            if !self.notes.index.roots.is_empty() {
                let roots: Vec<PathBuf> = self.notes.index.roots.iter().cloned().collect();
                self.notes.model = rows_for_roots(&roots, &self.notes_dir(), &home(), self.notes_sort());
                self.notes.scanned = true;
                self.notes.rebuild_visible();
            }
        }
        self.notes.scanning = true;
        self.notes.last_poll = None;
        let (tx, rx) = mpsc::channel();
        let bases = search_bases(&home());
        let notes_dir = self.notes_dir();
        let mut index = self.notes.index.clone();
        let home_dir = home();
        let sort = self.notes_sort();
        std::thread::spawn(move || {
            let bases: Vec<PathBuf> = bases;
            let (roots, read) = run_pass(&bases, &mut index, false);
            let changed = read > 0;
            if changed && let Some(path) = index_path() {
                index.save(&path);
            }
            let rows = rows_for_roots(&roots, &notes_dir, &home_dir, sort);
            let _ = tx.send((rows, index));
        });
        self.notes.receiver = Some(rx);
    }

    /// Remember a `--notes` request from launch until the first window is ready.
    pub(crate) fn request_startup_notes(&mut self, note: Option<PathBuf>) {
        self.notes.startup_notes = Some(note);
    }

    /// Apply a remembered launch request once the window exists (after its saved sidebar
    /// state is restored, which could otherwise hide the sidebar again).
    pub(crate) fn apply_startup_notes(&mut self) {
        if let Some(note) = self.notes.startup_notes.take() {
            self.show_notes_for(note.as_deref());
        }
    }

    /// Show Notes mode for a note opened from another app: the sidebar is visible, the
    /// Notes view is active, the note's group and folder are open, and its row is scrolled
    /// into view.
    pub(crate) fn show_notes_for(&mut self, note: Option<&Path>) {
        use crate::layout::SidebarView;
        self.rescan_notes();
        self.set_sidebar_view(SidebarView::Notes);
        if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }
        self.notes.filter.set_text("");
        if let Some(path) = note {
            self.notes.pending_reveal = Some(path.to_path_buf());
            self.apply_pending_note();
        }
        self.set_focus(crate::app::Focus::Tree);
        self.relayout();
        self.request_redraw();
    }

    /// Open every group and folder row on the way to the pending note, then scroll it into
    /// the middle of the list. The request stays until a background scan finishes, because
    /// that pass replaces the rows and resets the scroll position.
    fn apply_pending_note(&mut self) {
        let Some(path) = self.notes.pending_reveal.clone() else {
            return;
        };
        let found = self
            .notes
            .model
            .iter()
            .any(|row| matches!(row, NotesRow::File { path: p, .. } if p == &path));
        if !found {
            return;
        }
        self.expand_notes_ancestors(&path);
        self.reveal_notes_row(&path);
        if !self.notes.scanning {
            self.notes.pending_reveal = None;
        }
    }

    /// Expand the group and folders that contain `path` in the notes model.
    fn expand_notes_ancestors(&mut self, path: &Path) {
        let Some(pos) = self
            .notes
            .model
            .iter()
            .position(|row| matches!(row, NotesRow::File { path: p, .. } if p == path))
        else {
            return;
        };
        let mut depth = match &self.notes.model[pos] {
            NotesRow::File { depth, .. } => *depth,
            _ => return,
        };
        let mut keys: Vec<(bool, String)> = Vec::new();
        for row in self.notes.model[..pos].iter().rev() {
            if row.depth() < depth {
                if let Some(key) = row.key() {
                    keys.push((matches!(row, NotesRow::Group(_)), key));
                }
                depth = row.depth();
                if depth == 0 {
                    break;
                }
            }
        }
        for (group, key) in keys {
            if group {
                self.notes.collapsed.remove(&key);
            } else {
                self.notes.expanded.insert(key);
            }
        }
        self.notes.rebuild_visible();
    }

    /// Scroll the row of `path` into view in the notes list.
    fn reveal_notes_row(&mut self, path: &Path) {
        let Some(index) = self.notes.rows.iter().position(|row| {
            matches!(row, NotesRow::File { path: p, .. } if p == path)
        }) else {
            return;
        };
        let row_h = crate::theme::TREE_ROW;
        // The list starts under the header and the filter field (26px) with a 12px gap.
        let list_h = (self.layout.sidebar.bottom() - self.layout.sidebar_header.bottom()).max(0.0);
        let viewport = (list_h - 26.0 - 12.0).max(0.0);
        let content_h = self.notes.rows.len() as f32 * row_h;
        let max_scroll = (content_h - viewport).max(0.0);
        let top = index as f32 * row_h;
        self.notes.scroll = (top - (viewport - row_h).max(0.0) / 2.0).clamp(0.0, max_scroll);
    }

    /// Poll the background pass. Called every frame while Notes is drawn.
    pub(crate) fn ensure_notes(&mut self) {
        if self.notes.receiver.is_some() {
            let now = Instant::now();
            let due = !self
                .notes
                .last_poll
                .is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(120));
            if due {
                self.notes.last_poll = Some(now);
                let done = match self.notes.receiver.as_ref() {
                    Some(rx) => match rx.try_recv() {
                        Ok(pair) => Some(pair),
                        Err(mpsc::TryRecvError::Empty) => None,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            Some((Vec::new(), IndexData::default()))
                        }
                    },
                    None => None,
                };
                if let Some((rows, index)) = done {
                    self.notes.model = rows;
                    self.notes.index = index;
                    self.notes.scanned = true;
                    self.notes.scanning = false;
                    self.notes.receiver = None;
                    self.notes.rebuild_visible();
                }
                self.request_redraw();
            }
        }
        self.apply_pending_note();
    }

    /// Toggle one group or folder row open or closed. Groups live in
    /// `collapsed` (they start shut); folders live in `expanded` (they start
    /// shut too, like subfolders in the file tree).
    pub(crate) fn toggle_notes_row(&mut self, index: usize) {
        let Some(row) = self.notes.rows.get(index).cloned() else {
            return;
        };
        let Some(key) = row.key() else {
            return;
        };
        match row {
            NotesRow::Folder { .. } => {
                if !self.notes.expanded.remove(&key) {
                    self.notes.expanded.insert(key);
                }
            }
            _ => {
                if !self.notes.collapsed.remove(&key) {
                    self.notes.collapsed.insert(key);
                }
            }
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
    let _ = fs::write(
        marker,
        format!("version: 1\ntitle: {title}\nfiles: true\n"),
    );
}

/// Rows for all found roots, grouped. Notes and Other are appended last, in
/// the order the spec lists the groups.
fn rows_for_roots(roots: &[PathBuf], notes_dir: &Path, home_dir: &Path, sort: NotesSort) -> Vec<NotesRow> {
    let mut rows = Vec::new();
    let group = |rows: &mut Vec<NotesRow>, label: &'static str, keep: &dyn Fn(&Path) -> bool| {
        rows.push(NotesRow::Group(label));
        let mut theirs: Vec<&PathBuf> = roots.iter().filter(|r| keep(r)).collect();
        theirs.sort();
        for root in theirs {
            let spec = read_spec(root);
            rows.push(NotesRow::Folder {
                title: spec.title.clone(),
                path: root.clone(),
                depth: 1,
            });
            collection_rows(&spec, rows, sort);
        }
    };
    group(&mut rows, "Fdesign", &|p| {
        under(p, &home_dir.join(".fdesign")) || under(p, &home_dir.join("ars-docs"))
    });
    group(&mut rows, "Projects", &|p| {
        under(p, &home_dir.join("fractaldesign")) || under(p, &home_dir.join("projectguppy"))
    });
    group(&mut rows, "Wiki", &|p| under(p, &home_dir.join("wiki")));
    group(&mut rows, "Archive", &|p| {
        under(p, &home_dir.join("fractalmandala"))
    });
    rows.push(NotesRow::Group("Notes"));
    rows.push(NotesRow::Folder {
        title: "Quick notes".into(),
        path: notes_dir.to_path_buf(),
        depth: 1,
    });
    for file in markdown_in(notes_dir, false, sort) {
        rows.push(file_row(file, 2));
    }
    rows.push(NotesRow::Group("Other"));
    for dir in [home_dir.join("Downloads"), home_dir.join("Desktop")] {
        for file in markdown_in(&dir, false, sort) {
            rows.push(file_row(file, 1));
        }
    }
    rows
}

/// The files and included folders of one collection, under its folder row.
fn collection_rows(spec: &Applicable, rows: &mut Vec<NotesRow>, sort: NotesSort) {
    if spec.files {
        for file in markdown_in(&spec.path, false, sort) {
            if !spec.excluded(file_name(&file)) {
                rows.push(file_row(file, 2));
            }
        }
    } else if spec.path.join(MARKER).is_file() {
        // The marker itself always shows, so the folder stays editable even
        // when its own markdown files are hidden.
        rows.push(file_row(spec.path.join(MARKER), 2));
    }
    if spec.include.iter().any(|i| i == "*") {
        for child in subdirs(&spec.path) {
            let rel = child
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_owned();
            if spec.excluded(&rel) {
                continue;
            }
            rows.push(NotesRow::Folder {
                title: rel.clone(),
                path: child.clone(),
                depth: 2,
            });
            for file in markdown_in(&child, true, sort) {
                rows.push(file_row(file, 3));
            }
        }
        return;
    }
    for inc in &spec.include {
        if spec.excluded(inc) {
            continue;
        }
        // Walk the include path component by component (it may be nested, `a/b`):
        // intermediate folders show as folders, with their own files; the last
        // component carries everything inside it.
        let parts: Vec<&str> = inc.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
        let mut cur = spec.path.clone();
        let mut rel = String::new();
        for (i, part) in parts.iter().enumerate() {
            if !rel.is_empty() {
                rel.push('/');
            }
            rel.push_str(part);
            cur = cur.join(part);
            if !cur.is_dir() {
                break;
            }
            let depth = 2 + i as u8;
            rows.push(NotesRow::Folder {
                title: (*part).to_owned(),
                path: cur.clone(),
                depth,
            });
            let last = i + 1 == parts.len();
            if last {
                for file in markdown_in(&cur, true, sort) {
                    rows.push(file_row(file, depth + 1));
                }
            } else {
                for file in markdown_in(&cur, false, sort) {
                    rows.push(file_row(file, depth + 1));
                }
            }
        }
    }
}

fn file_row(path: PathBuf, depth: u8) -> NotesRow {
    let name = doc_title(&path);
    NotesRow::File { name, path, depth }
}

/// A note's display title: frontmatter `name`, else frontmatter `title`, else
/// the first `# ` heading, else the file name. Only the head of the file is
/// read, and the result is cached per path and modification stamp.
fn doc_title(path: &Path) -> String {
    let stamp = stamp(path);
    if let Ok(cache) = title_cache().lock()
        && let Some((s, title)) = cache.get(path)
        && *s == stamp
    {
        return title.clone();
    }
    let fallback = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note.md")
        .to_owned();
    let title = read_head_title(path).unwrap_or(fallback);
    if let Ok(mut cache) = title_cache().lock() {
        if cache.len() > 50_000 {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), (stamp, title.clone()));
    }
    title
}

static TITLE_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, (u64, String)>>,
> = std::sync::OnceLock::new();

fn title_cache() -> &'static std::sync::Mutex<std::collections::HashMap<PathBuf, (u64, String)>> {
    TITLE_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn read_head_title(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 8192];
    let mut n = 0;
    while n < buf.len() {
        match file.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => return None,
        }
    }
    buf.truncate(n);
    let text = String::from_utf8_lossy(&buf);
    title_from_text(&text)
}

/// The title in `text`, by the order above. `None` means use the file name.
fn title_from_text(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    if lines.first().is_some_and(|l| l.trim() == "---") {
        let close = lines[1..]
            .iter()
            .position(|l| l.trim() == "---" || l.trim() == "...")
            .map(|i| i + 1)?;
        let (name, title) = frontmatter_names(&lines[1..close]);
        if let Some(v) = name.filter(|v| !v.is_empty()) {
            return Some(v);
        }
        if let Some(v) = title.filter(|v| !v.is_empty()) {
            return Some(v);
        }
        lines = lines[close + 1..].to_vec();
    }
    let head = lines.iter().find(|l| !l.trim().is_empty())?;
    h1_title(head)
}

/// `name` and `title` scalars from a frontmatter block.
fn frontmatter_names(lines: &[&str]) -> (Option<String>, Option<String>) {
    let mut name = None;
    let mut title = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some((key, raw)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        if key != "name" && key != "title" {
            continue;
        }
        let value = raw.trim();
        let scalar = if value == "|" || value == ">" {
            let mut parts: Vec<&str> = Vec::new();
            while i < lines.len() {
                let next = lines[i];
                if next.trim().is_empty() || next.starts_with(' ') || next.starts_with('\t') {
                    parts.push(next.trim());
                    i += 1;
                } else {
                    break;
                }
            }
            parts.join(" ")
        } else if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
            || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
        {
            value[1..value.len() - 1].to_owned()
        } else {
            match value.split_once(" #") {
                Some((plain, _)) => plain.trim().to_owned(),
                None => value.to_owned(),
            }
        };
        if key == "name" {
            name = Some(scalar);
        } else {
            title = Some(scalar);
        }
    }
    (name, title)
}

/// Text of a `# ` heading line (up to three leading spaces), trailing `#` run dropped.
fn h1_title(line: &str) -> Option<String> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    if spaces > 3 {
        return None;
    }
    let rest = &line[spaces..];
    let text = rest
        .strip_prefix("# ")
        .or_else(|| rest.strip_prefix("#\t"))?
        .trim();
    let text = match text.rfind(" #") {
        Some(at) if text[at + 2..].trim_matches('#').is_empty() => text[..at].trim_end(),
        _ => text,
    };
    (!text.is_empty()).then(|| text.to_owned())
}

fn file_name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|k| k.is_dir())
                && e.file_name()
                    .to_str()
                    .is_some_and(|n| !n.starts_with('.') && !SKIP.contains(&n))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

fn under(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

fn markdown_in(dir: &Path, nested: bool, sort: NotesSort) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_md(dir, nested, 0, &mut out);
    match sort {
        NotesSort::Name => out.sort_by(|a, b| {
            doc_title(a)
                .to_ascii_lowercase()
                .cmp(&doc_title(b).to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        }),
        NotesSort::Modified => out.sort_by(|a, b| {
            modified_stamp(b)
                .cmp(&modified_stamp(a))
                .then_with(|| a.cmp(b))
        }),
    }
    out
}

fn modified_stamp(path: &Path) -> u64 {
    stamp(path)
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
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if SKIP.contains(&name) {
            continue;
        }
        // YAML files show even when dot-named, so `.fdesign-md.yaml` itself is
        // visible and editable in the tree. Other dot names stay hidden.
        if kind.is_file() && (is_yaml(name) || (is_markdown(name) && !name.starts_with('.'))) {
            out.push(entry.path());
        } else if nested && kind.is_dir() && !name.starts_with('.') {
            collect_md(&entry.path(), true, depth + 1, out);
        }
    }
}

fn is_yaml(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".yaml") || lower.ends_with(".yml")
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

/// The synchronous full scan, kept for tests.
#[cfg(test)]
fn scan(home_dir: &Path, notes_dir: &Path) -> Vec<NotesRow> {
    let mut index = IndexData::default();
    let (roots, _) = run_pass(&search_bases(home_dir), &mut index, true);
    rows_for_roots(&roots, notes_dir, home_dir, NotesSort::Name)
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
        write(&base.join("config.yaml"), "x");
        write(&base.join(".hidden.yaml"), "x");
        write(&base.join(".hidden.md"), "x");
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
        assert!(names.iter().any(|n| n == "config.yaml"), "{names:?}");
        assert!(names.iter().any(|n| n == ".hidden.yaml"), "{names:?}");
        assert!(names.iter().any(|n| n == ".fdesign-md.yaml"), "{names:?}");
        assert!(!names.iter().any(|n| n == ".hidden.md"), "{names:?}");
        assert!(names.iter().any(|n| n == "sub.md"), "{names:?}");
        assert!(names.iter().any(|n| n == "kept"), "{names:?}");
        assert!(!names.iter().any(|n| n == "gone"), "{names:?}");
        assert!(!names.iter().any(|n| n == "Gone"), "{names:?}");
        let _ = fs::remove_dir_all(&home);
    }

    /// Display titles: frontmatter `name` beats `title`, which beats the first
    /// `# ` heading, which beats the file name. Name sort uses the display title.
    #[test]
    fn display_titles_follow_name_title_heading_filename() {
        let home = std::env::temp_dir().join(format!("meru-notes-title-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let base = home.join("wiki");
        write(
            &base.join("zzz.md"),
            "---\nname: Apple\ntitle: Banana\n---\n# Cherry\n",
        );
        write(&base.join("mid.md"), "---\ntitle: Mango\n---\n# Cherry\n");
        write(&base.join("head.md"), "\n# Kiwi ##\nbody\n");
        write(&base.join("plain.md"), "just text\n");
        write(
            &base.join(".fdesign-md.yaml"),
            "version: 1\ntitle: Wiki\nfiles: false\n",
        );
        let rows = rows_for_roots(&[base.clone()], &home.join("q"), &home, NotesSort::Name);
        let shown: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                NotesRow::File { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        // files:false hides the notes themselves; only the marker shows.
        assert_eq!(shown, [".fdesign-md.yaml"], "{shown:?}");
        write(
            &base.join(".fdesign-md.yaml"),
            "version: 1\ntitle: Wiki\nfiles: true\n",
        );
        let rows = rows_for_roots(&[base.clone()], &home.join("q"), &home, NotesSort::Name);
        let shown: Vec<String> = rows
            .iter()
            .filter_map(|r| match r {
                NotesRow::File { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            shown,
            [".fdesign-md.yaml", "Apple", "Kiwi", "Mango", "plain.md"],
            "{shown:?}"
        );
        let _ = fs::remove_dir_all(&home);
    }

    /// Modified order puts the newest file first; name order is alphabetical.
    #[test]
    fn modified_sort_is_newest_first() {
        use std::time::{Duration, SystemTime};

        let home = std::env::temp_dir().join(format!("meru-notes-sort-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let base = home.join("wiki");
        write(&base.join("aaa.md"), "old");
        write(&base.join("zzz.md"), "new");
        write(
            &base.join(".fdesign-md.yaml"),
            "version: 1\ntitle: Wiki\nfiles: true\n",
        );
        let set_old = |path: &Path| {
            let file = fs::OpenOptions::new().write(true).open(path).unwrap();
            file.set_times(
                fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(3600)),
            )
            .unwrap();
        };
        set_old(&base.join("aaa.md"));
        let names = |sort: NotesSort| -> Vec<String> {
            rows_for_roots(&[base.clone()], &home.join("q"), &home, sort)
                .iter()
                .filter_map(|r| match r {
                    NotesRow::File { name, .. } if name.ends_with(".md") => Some(name.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(names(NotesSort::Name), ["aaa.md", "zzz.md"]);
        assert_eq!(names(NotesSort::Modified), ["zzz.md", "aaa.md"]);
        let _ = fs::remove_dir_all(&home);
    }

    /// Groups start collapsed: a fresh index shows only the six group rows
    /// once the model is rebuilt from a scan.
    #[test]
    fn groups_start_collapsed() {
        let home = std::env::temp_dir().join(format!("meru-notes-fold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let base = home.join("ars-docs/alldocs/00fdesign");
        write(&base.join("own.md"), "x");
        write(
            &base.join(".fdesign-md.yaml"),
            "title: FDesign\nfiles: true\n",
        );
        let mut index = NotesIndex::default();
        index.model = scan(&home, &home.join("ars-docs/alldocs/00quicknotes"));
        index.rebuild_visible();
        let groups: Vec<&str> = index
            .rows
            .iter()
            .filter_map(|r| match r {
                NotesRow::Group(g) => Some(*g),
                _ => None,
            })
            .collect();
        assert_eq!(
            groups,
            ["Fdesign", "Projects", "Wiki", "Archive", "Notes", "Other"],
            "{groups:?}"
        );
        assert!(
            index.rows.iter().all(|r| matches!(r, NotesRow::Group(_))),
            "only collapsed group headers show: {:?}",
            index.rows
        );
        let _ = fs::remove_dir_all(&home);
    }

    /// A second pass over an unchanged tree reads nothing: the stamps match.
    #[test]
    fn second_pass_reads_nothing() {
        let home = std::env::temp_dir().join(format!("meru-notes-inc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let base = home.join("wiki");
        write(&base.join("a/note.md"), "x");
        write(
            &base.join(".fdesign-md.yaml"),
            "version: 1\ntitle: Wiki\nfiles: true\n",
        );
        let mut index = IndexData::default();
        let bases = search_bases(&home);
        let (roots, read) = run_pass(&bases, &mut index, true);
        assert_eq!(roots.len(), 1, "{roots:?}");
        assert!(read > 0);
        let (roots2, read2) = run_pass(&bases, &mut index, false);
        assert_eq!(roots2, roots);
        assert_eq!(read2, 0, "unchanged stamps must not re-read");
        let _ = fs::remove_dir_all(&home);
    }
}
