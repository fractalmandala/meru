//! Dockable Problems panel state, live diagnostics collection, filtering, and keyboard/mouse logic.

use std::cell::{Ref, RefCell};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use cpui_render::Rect;
use winc_lsp::Severity;
use winit::keyboard::{Key, NamedKey};

use super::{ToolFocus, ToolHit};
use crate::app::lsp::commands::{Problem, severity_rank};
use crate::app::{App, Focus};

/// Logical pixel height of a single row in the Problems list.
pub(crate) const PROBLEMS_ROW_H: f32 = 24.0;

/// Maximum number of filtered diagnostic items rendered in the Problems list.
pub(crate) const MAX_DISPLAY_PROBLEMS: usize = 2000;

/// Scope filter for the Problems panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProblemScope {
    /// Show diagnostics across all files in the workspace / open documents.
    #[default]
    All,
    /// Show diagnostics only for the currently active editor file.
    CurrentFile,
}

/// Flattened row inside the virtualized Problems list.
#[derive(Debug, Clone)]
pub(crate) enum ProblemRow {
    /// Collapsible file header row.
    FileHeader {
        /// Full file path (also used as key in [`ProblemsState::collapsed_files`]).
        path: PathBuf,
        /// Workspace-relative display path.
        display: String,
        /// Number of matching diagnostics in this file.
        count: usize,
        /// Highest severity in this file (`Error` > `Warning` > `Info/Hint`).
        severity: Option<Severity>,
        /// Whether the file group is currently collapsed.
        collapsed: bool,
    },
    /// Individual diagnostic item row.
    Item(Problem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheKey {
    hub_rev: u64,
    local_rev: u64,
    docs_sig: u64,
    active_path: Option<PathBuf>,
    root: Option<PathBuf>,
    scope: ProblemScope,
    show_errors: bool,
    show_warnings: bool,
    show_info: bool,
    filter_rev: u64,
}

#[derive(Default)]
pub(crate) struct ProblemsCache {
    key: Option<CacheKey>,
    pub(crate) rows: Vec<ProblemRow>,
    pub(crate) total_errors: usize,
    pub(crate) total_warnings: usize,
    pub(crate) total_info: usize,
    pub(crate) scope_errors: usize,
    pub(crate) scope_warnings: usize,
    pub(crate) scope_info: usize,
    pub(crate) truncated: usize,
}

/// Persistent UI & cached model state for the dockable Problems panel.
pub struct ProblemsState {
    /// Current scope filter (`All` vs `Current File`).
    pub scope: ProblemScope,
    /// Whether error (and unlabelled) diagnostics are shown.
    pub show_errors: bool,
    /// Whether warning diagnostics are shown.
    pub show_warnings: bool,
    /// Whether information and hint diagnostics are shown.
    pub show_info: bool,
    /// File paths whose collapsible headers are currently collapsed.
    pub collapsed_files: HashSet<PathBuf>,
    /// Currently selected row index in the flattened `rows` list.
    pub selected: Option<usize>,
    /// Vertical scroll offset in logical pixels.
    pub scroll: f32,
    /// Maximum vertical scroll offset in logical pixels.
    pub max_scroll: f32,
    /// Last drawn list viewport rect, used for mathematical scroll-aware row hit-testing.
    pub list_rect: Rect,
    filter_rev: u64,
    cache: RefCell<ProblemsCache>,
}

impl Default for ProblemsState {
    fn default() -> Self {
        Self {
            scope: ProblemScope::All,
            show_errors: true,
            show_warnings: true,
            show_info: true,
            collapsed_files: HashSet::new(),
            selected: None,
            scroll: 0.0,
            max_scroll: 0.0,
            list_rect: Rect::default(),
            filter_rev: 0,
            cache: RefCell::new(ProblemsCache::default()),
        }
    }
}

impl ProblemsState {
    /// Number of flattened rows in the latest cached snapshot.
    pub(crate) fn row_count(&self) -> usize {
        self.cache.borrow().rows.len()
    }

    /// Borrow the latest cached snapshot.
    pub(crate) fn snapshot(&self) -> Ref<'_, ProblemsCache> {
        self.cache.borrow()
    }

    fn bump_filter(&mut self) {
        self.filter_rev = self.filter_rev.wrapping_add(1);
    }

    fn toggle_collapsed(&mut self, path: PathBuf) {
        if !self.collapsed_files.remove(&path) {
            self.collapsed_files.insert(path);
        }
        self.bump_filter();
    }
}

impl App {
    /// Compute the cache signature for the current window's diagnostics and Problems filters.
    fn problems_cache_key(&self) -> CacheKey {
        let (hub_rev, local_rev) = self.diagnostics_revisions();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.editor.documents.len().hash(&mut hasher);
        for doc in &self.editor.documents {
            doc.id.hash(&mut hasher);
            doc.revision.hash(&mut hasher);
            doc.is_pending().hash(&mut hasher);
            doc.path.hash(&mut hasher);
        }
        let s = &self.tools.problems;
        CacheKey {
            hub_rev,
            local_rev,
            docs_sig: hasher.finish(),
            active_path: self.editor.active().and_then(|d| d.path.clone()),
            root: self.editor.root().map(PathBuf::from),
            scope: s.scope,
            show_errors: s.show_errors,
            show_warnings: s.show_warnings,
            show_info: s.show_info,
            filter_rev: s.filter_rev,
        }
    }

    /// Lazily rebuild the Problems panel cache if diagnostics, open docs, or filters changed.
    pub(crate) fn ensure_problems_fresh(&self) {
        let key = self.problems_cache_key();
        if self.tools.problems.cache.borrow().key.as_ref() == Some(&key) {
            return;
        }
        let all = self.collect_problems();
        let mut total_errors = 0usize;
        let mut total_warnings = 0usize;
        let mut total_info = 0usize;
        for problem in &all {
            match severity_bucket(problem.severity) {
                SeverityBucket::Error => total_errors += 1,
                SeverityBucket::Warning => total_warnings += 1,
                SeverityBucket::Info => total_info += 1,
            }
        }

        // Apply scope filter BEFORE severity counting & capping so Current File is never
        // truncated out by large workspace diagnostic counts.
        let s = &self.tools.problems;
        let mut scoped: Vec<Problem> = match s.scope {
            ProblemScope::All => all,
            ProblemScope::CurrentFile => {
                if let Some(active) = key.active_path.as_deref() {
                    all.into_iter().filter(|p| p.path == active).collect()
                } else {
                    Vec::new()
                }
            }
        };

        let mut scope_errors = 0usize;
        let mut scope_warnings = 0usize;
        let mut scope_info = 0usize;
        for problem in &scoped {
            match severity_bucket(problem.severity) {
                SeverityBucket::Error => scope_errors += 1,
                SeverityBucket::Warning => scope_warnings += 1,
                SeverityBucket::Info => scope_info += 1,
            }
        }

        // Apply severity toggles BEFORE capping.
        scoped.retain(|p| match severity_bucket(p.severity) {
            SeverityBucket::Error => s.show_errors,
            SeverityBucket::Warning => s.show_warnings,
            SeverityBucket::Info => s.show_info,
        });

        let truncated = scoped.len().saturating_sub(MAX_DISPLAY_PROBLEMS);
        if scoped.len() > MAX_DISPLAY_PROBLEMS {
            scoped.sort_by_key(|p| severity_rank(p.severity));
            scoped.truncate(MAX_DISPLAY_PROBLEMS);
        }
        scoped.sort_by(|a, b| {
            (
                &a.path,
                a.position.line,
                a.position.character,
                severity_rank(a.severity),
                &a.message,
            )
                .cmp(&(
                    &b.path,
                    b.position.line,
                    b.position.character,
                    severity_rank(b.severity),
                    &b.message,
                ))
        });

        let root = self.editor.root();
        let mut rows = Vec::with_capacity(scoped.len() + 16);
        for group in scoped.chunk_by(|a, b| a.path == b.path) {
            let path = group[0].path.clone();
            let display = winc_editor::display_path(&path, root);
            let collapsed = s.collapsed_files.contains(&path);
            let highest = group
                .iter()
                .map(|p| severity_rank(p.severity))
                .min()
                .map(rank_to_severity);
            rows.push(ProblemRow::FileHeader {
                path,
                display,
                count: group.len(),
                severity: highest,
                collapsed,
            });
            if !collapsed {
                rows.extend(group.iter().cloned().map(ProblemRow::Item));
            }
        }

        let mut cache = s.cache.borrow_mut();
        cache.key = Some(key);
        cache.rows = rows;
        cache.total_errors = total_errors;
        cache.total_warnings = total_warnings;
        cache.total_info = total_info;
        cache.scope_errors = scope_errors;
        cache.scope_warnings = scope_warnings;
        cache.scope_info = scope_info;
        cache.truncated = truncated;
    }

    /// Refresh the Problems panel cache and clamp selection/scroll bounds.
    pub(crate) fn refresh_problems(&mut self) {
        self.ensure_problems_fresh();
        let count = self.tools.problems.row_count();
        if count == 0 {
            self.tools.problems.selected = None;
            self.tools.problems.scroll = 0.0;
            self.tools.problems.max_scroll = 0.0;
        } else {
            if let Some(sel) = self.tools.problems.selected {
                self.tools.problems.selected = Some(sel.min(count - 1));
            }
            if self.tools.problems.list_rect.h > 0.0 {
                let max_scroll =
                    (count as f32 * PROBLEMS_ROW_H - self.tools.problems.list_rect.h).max(0.0);
                self.tools.problems.max_scroll = max_scroll;
                self.tools.problems.scroll = self.tools.problems.scroll.clamp(0.0, max_scroll);
            }
        }
    }

    /// Total number of unfiltered diagnostics across all sources (used for the `Problems (N)` tab title).
    pub(crate) fn problems_total_count(&self) -> usize {
        self.ensure_problems_fresh();
        let c = self.tools.problems.cache.borrow();
        c.total_errors + c.total_warnings + c.total_info
    }

    /// Total `(errors, warnings)` across all problem sources for the status bar indicator.
    pub(crate) fn problem_status_counts(&self) -> (usize, usize) {
        self.ensure_problems_fresh();
        let c = self.tools.problems.cache.borrow();
        (c.total_errors, c.total_warnings)
    }

    /// Mathematical hit-testing for virtualized rows inside the Problems list (`BF-006`).
    pub(super) fn problems_row_at(&self, x: f32, y: f32) -> Option<usize> {
        self.ensure_problems_fresh();
        let list = self.tools.problems.list_rect;
        if list.w <= 0.0 || list.h <= 0.0 || !list.contains(x, y) {
            return None;
        }
        let rel_y = y - list.y + self.tools.problems.scroll;
        if rel_y < 0.0 {
            return None;
        }
        let idx = (rel_y / PROBLEMS_ROW_H).floor() as usize;
        (idx < self.tools.problems.row_count()).then_some(idx)
    }

    /// Handle pointer press inside the Problems panel.
    pub(super) fn press_problems_hit(&mut self, hit: ToolHit) {
        self.set_focus(Focus::Tool(ToolFocus::ProblemsPanel));
        match hit {
            ToolHit::ProblemsPanel => {}
            ToolHit::ProblemsScopeAll => {
                if self.tools.problems.scope != ProblemScope::All {
                    self.tools.problems.scope = ProblemScope::All;
                    self.tools.problems.selected = None;
                    self.tools.problems.scroll = 0.0;
                    self.tools.problems.bump_filter();
                }
            }
            ToolHit::ProblemsScopeCurrent => {
                if self.tools.problems.scope != ProblemScope::CurrentFile {
                    self.tools.problems.scope = ProblemScope::CurrentFile;
                    self.tools.problems.selected = None;
                    self.tools.problems.scroll = 0.0;
                    self.tools.problems.bump_filter();
                }
            }
            ToolHit::ProblemsFilterErrors => {
                self.tools.problems.show_errors = !self.tools.problems.show_errors;
                self.tools.problems.scroll = 0.0;
                self.tools.problems.bump_filter();
            }
            ToolHit::ProblemsFilterWarnings => {
                self.tools.problems.show_warnings = !self.tools.problems.show_warnings;
                self.tools.problems.scroll = 0.0;
                self.tools.problems.bump_filter();
            }
            ToolHit::ProblemsFilterInfo => {
                self.tools.problems.show_info = !self.tools.problems.show_info;
                self.tools.problems.scroll = 0.0;
                self.tools.problems.bump_filter();
            }
            ToolHit::ProblemsRow(idx) => {
                self.refresh_problems();
                if idx < self.tools.problems.row_count() {
                    self.tools.problems.selected = Some(idx);
                    self.activate_problem_row(idx);
                }
            }
            _ => return,
        }
        self.refresh_problems();
        self.request_redraw();
    }

    /// Keyboard navigation inside the Problems panel (`BF-005`).
    pub(in crate::app) fn on_key_problems(&mut self, logical_key: &Key) {
        self.refresh_problems();
        let count = self.tools.problems.row_count();
        match logical_key {
            Key::Named(NamedKey::Escape) => {
                self.set_focus(Focus::Editor);
            }
            Key::Named(NamedKey::ArrowUp) if count > 0 => {
                let next = match self.tools.problems.selected {
                    Some(0) | None => 0,
                    Some(i) => i - 1,
                };
                self.tools.problems.selected = Some(next);
                self.ensure_problem_row_visible(next);
            }
            Key::Named(NamedKey::ArrowDown) if count > 0 => {
                let next = match self.tools.problems.selected {
                    None => 0,
                    Some(i) => (i + 1).min(count - 1),
                };
                self.tools.problems.selected = Some(next);
                self.ensure_problem_row_visible(next);
            }
            Key::Named(NamedKey::Home) if count > 0 => {
                self.tools.problems.selected = Some(0);
                self.ensure_problem_row_visible(0);
            }
            Key::Named(NamedKey::End) if count > 0 => {
                let last = count - 1;
                self.tools.problems.selected = Some(last);
                self.ensure_problem_row_visible(last);
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some(idx) = self.tools.problems.selected {
                    enum LeftAction {
                        Collapse(PathBuf),
                        JumpHeader(usize),
                    }
                    let act = {
                        let cache = self.tools.problems.cache.borrow();
                        match cache.rows.get(idx) {
                            Some(ProblemRow::FileHeader {
                                path,
                                collapsed: false,
                                ..
                            }) => Some(LeftAction::Collapse(path.clone())),
                            Some(ProblemRow::Item(_)) => cache.rows[..idx]
                                .iter()
                                .rposition(|r| matches!(r, ProblemRow::FileHeader { .. }))
                                .map(LeftAction::JumpHeader),
                            _ => None,
                        }
                    };
                    match act {
                        Some(LeftAction::Collapse(path)) => {
                            self.tools.problems.toggle_collapsed(path);
                            self.refresh_problems();
                        }
                        Some(LeftAction::JumpHeader(header_idx)) => {
                            self.tools.problems.selected = Some(header_idx);
                            self.ensure_problem_row_visible(header_idx);
                        }
                        None => {}
                    }
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(idx) = self.tools.problems.selected {
                    let expand_path = {
                        let cache = self.tools.problems.cache.borrow();
                        match cache.rows.get(idx) {
                            Some(ProblemRow::FileHeader {
                                path,
                                collapsed: true,
                                ..
                            }) => Some(path.clone()),
                            _ => None,
                        }
                    };
                    if let Some(path) = expand_path {
                        self.tools.problems.toggle_collapsed(path);
                        self.refresh_problems();
                    }
                }
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(idx) = self.tools.problems.selected {
                    self.activate_problem_row(idx);
                }
            }
            _ => {}
        }
    }

    /// One diagnostic as one copyable line: `relative/path:line:col: message`.
    pub(crate) fn problem_line(problem: &Problem, root: Option<&Path>) -> String {
        let display = winc_editor::display_path(&problem.path, root);
        format!(
            "{display}:{}:{}: {}",
            problem.position.line + 1,
            problem.position.character + 1,
            normalize_message(&problem.message)
        )
    }

    /// Copy the selected diagnostic (or file header path) to the clipboard without stealing focus (`BF-005`).
    pub(in crate::app) fn copy_selected_problem(&mut self) {
        self.refresh_problems();
        let Some(idx) = self.tools.problems.selected else {
            return;
        };
        let text = {
            let cache = self.tools.problems.cache.borrow();
            match cache.rows.get(idx) {
                Some(ProblemRow::Item(problem)) => Self::problem_line(problem, self.editor.root()),
                Some(ProblemRow::FileHeader { display, .. }) => display.clone(),
                None => return,
            }
        };
        self.set_clipboard(text, false);
    }

    /// Runs a Problems-panel context-menu command on the diagnostic at row `idx` (copies only;
    /// the row list is refreshed first, so `idx` is read against the rows now shown).
    pub(in crate::app) fn run_problem_item_command(
        &mut self,
        command: crate::app::input::context_menu::MenuCommand,
        idx: usize,
    ) {
        use crate::app::input::context_menu::MenuCommand;
        self.refresh_problems();
        let root = self.editor.root().map(PathBuf::from);
        let (problem, all) = {
            let cache = self.tools.problems.cache.borrow();
            let problem = match cache.rows.get(idx) {
                Some(ProblemRow::Item(problem)) => problem.clone(),
                _ => return,
            };
            let all: Vec<String> = cache
                .rows
                .iter()
                .filter_map(|row| match row {
                    ProblemRow::Item(p) => Some(Self::problem_line(p, root.as_deref())),
                    ProblemRow::FileHeader { .. } => None,
                })
                .collect();
            (problem, all)
        };
        match command {
            MenuCommand::CopyProblemLine => {
                self.set_clipboard(Self::problem_line(&problem, root.as_deref()), false);
            }
            MenuCommand::CopyAllProblems => {
                if !all.is_empty() {
                    self.set_clipboard(all.join("\n"), false);
                }
            }
            MenuCommand::CopyPath => self.copy_path(&problem.path, false),
            MenuCommand::CopyRelativePath => self.copy_path(&problem.path, true),
            MenuCommand::CopyFileName => self.copy_file_names(std::slice::from_ref(&problem.path)),
            _ => {}
        }
    }

    fn activate_problem_row(&mut self, idx: usize) {
        enum RowAction {
            Toggle(PathBuf),
            Open(Problem),
        }
        let action = {
            let cache = self.tools.problems.cache.borrow();
            match cache.rows.get(idx) {
                Some(ProblemRow::FileHeader { path, .. }) => Some(RowAction::Toggle(path.clone())),
                Some(ProblemRow::Item(problem)) => Some(RowAction::Open(problem.clone())),
                None => None,
            }
        };
        match action {
            Some(RowAction::Toggle(path)) => {
                self.tools.problems.toggle_collapsed(path);
                self.refresh_problems();
            }
            Some(RowAction::Open(problem)) => {
                self.open_problem(&problem);
            }
            None => {}
        }
    }

    fn ensure_problem_row_visible(&mut self, idx: usize) {
        let viewport_h = if self.tools.problems.list_rect.h > 0.0 {
            self.tools.problems.list_rect.h
        } else {
            PROBLEMS_ROW_H * 8.0
        };
        let content_h = self.tools.problems.row_count() as f32 * PROBLEMS_ROW_H;
        let max_scroll = (content_h - viewport_h).max(0.0);
        let row_top = idx as f32 * PROBLEMS_ROW_H;
        let row_bottom = row_top + PROBLEMS_ROW_H;
        let mut scroll = self.tools.problems.scroll;
        if row_top < scroll {
            scroll = row_top;
        } else if row_bottom > scroll + viewport_h {
            scroll = row_bottom - viewport_h;
        }
        self.tools.problems.max_scroll = max_scroll;
        self.tools.problems.scroll = scroll.clamp(0.0, max_scroll);
    }
}

/// Normalize a multi-line or whitespace-heavy diagnostic message to a single line.
pub(crate) fn normalize_message(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    for word in message.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SeverityBucket {
    Error,
    Warning,
    Info,
}

fn severity_bucket(severity: Option<Severity>) -> SeverityBucket {
    match severity {
        None | Some(Severity::Error) => SeverityBucket::Error,
        Some(Severity::Warning) => SeverityBucket::Warning,
        Some(Severity::Information | Severity::Hint) => SeverityBucket::Info,
    }
}

fn rank_to_severity(rank: u8) -> Severity {
    match rank {
        0 => Severity::Error,
        1 => Severity::Warning,
        2 => Severity::Information,
        _ => Severity::Hint,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_message_collapses_newlines_and_spaces() {
        assert_eq!(
            normalize_message("  expected `;`\n\tfound `}`  "),
            "expected `;` found `}`"
        );
    }

    #[test]
    fn severity_bucketing_treats_none_as_error() {
        assert!(severity_bucket(None) == SeverityBucket::Error);
        assert!(severity_bucket(Some(Severity::Error)) == SeverityBucket::Error);
        assert!(severity_bucket(Some(Severity::Warning)) == SeverityBucket::Warning);
        assert!(severity_bucket(Some(Severity::Information)) == SeverityBucket::Info);
        assert!(severity_bucket(Some(Severity::Hint)) == SeverityBucket::Info);
    }
}
