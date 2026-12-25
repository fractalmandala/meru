//! File timeline under the outline: recent commits that touched the open file.
//!
//! The list uses [`Git::log_stream`] with [`LogQuery::path`] (that path follows renames).
//! A row click opens the commit in the existing Git Log via [`App::git_show_log_at`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use winc_editor::git::{Git, LogQuery};

use super::*;
use crate::app::animation::{Clock, TREE_ANIMATION};
use crate::layout::{SidebarView, hit};
use crate::theme::TREE_ROW;

/// How many commits to keep, newest first.
pub(crate) const TIMELINE_LIMIT: usize = 30;
/// List height when the section is open (logical pixels): eight rows.
const TIMELINE_LIST: f32 = 8.0 * TREE_ROW;
/// Tree height left after the timeline takes its space (logical pixels): three rows.
const TIMELINE_TREE_MIN: f32 = 3.0 * TREE_ROW;

/// A click recorded while the timeline is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineTarget {
    /// The header: fold or unfold the list.
    Header,
    /// A commit row. The value is an index into [`TimelineState::rows`].
    Row(usize),
}

/// Why the list has no commit rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineEmpty {
    /// No editor file is open.
    NoFile,
    /// The open file is not inside a Git repository.
    Outside,
    /// `git log` for this file has not returned yet.
    Loading,
    /// The file is in a repository, and no commit touched it.
    NoCommits,
}

/// One commit that touched the open file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineRow {
    /// Full commit id.
    pub oid: String,
    /// First line of the message.
    pub subject: String,
    /// Short author: the first word of the name, or the mailbox name.
    pub author: String,
    /// Author time, Unix seconds.
    pub time: i64,
    /// Author time in the commit's own zone, `2026-10-26 14:32`.
    pub local: String,
}

/// Result of one background `git log` for a file.
struct TimelineLoaded {
    generation: u64,
    path: PathBuf,
    root: PathBuf,
    rows: Result<Vec<TimelineRow>, String>,
}

/// Fold, rows, and the in-flight log for the file timeline.
pub struct TimelineState {
    /// Whether the list is unfolded.
    pub open: bool,
    /// List height when unfolded (logical pixels).
    pub height: f32,
    /// Fold animation: height at the start, and the clock. `None` when still.
    pub motion: Option<(f32, Clock)>,
    /// Scroll of the list (logical pixels).
    pub scroll: f32,
    /// Commits for [`Self::shown`], newest first.
    pub rows: Vec<TimelineRow>,
    /// Why [`Self::rows`] is empty. `None` when there are rows.
    pub empty: Option<TimelineEmpty>,
    /// File the current rows belong to.
    pub shown: Option<PathBuf>,
    /// Repository root of [`Self::shown`].
    pub root: Option<PathBuf>,
    /// File the in-flight load is for. Used to ignore a second start for the same file.
    loading: Option<PathBuf>,
    /// Bumped each time a load starts. A late result from an older load is dropped.
    generation: u64,
    pending: Option<Receiver<TimelineLoaded>>,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            open: false,
            height: TIMELINE_LIST,
            motion: None,
            scroll: 0.0,
            rows: Vec::new(),
            empty: Some(TimelineEmpty::NoFile),
            shown: None,
            root: None,
            loading: None,
            generation: 0,
            pending: None,
        }
    }
}

impl TimelineState {
    /// Restore the fold from a session, with no animation.
    pub(in crate::app) fn restore(&mut self, open: bool) {
        self.open = open;
        self.motion = None;
    }
}

impl App {
    /// The timeline header and list are in the files sidebar.
    pub(crate) fn timeline_shown(&self) -> bool {
        self.layout.timeline.h > 0.0 && self.layout.timeline.w > 0.0
    }

    /// Header row of the timeline section.
    pub(crate) fn timeline_header(&self) -> Rect {
        let section = self.layout.timeline;
        Rect::new(
            section.x,
            section.y,
            section.w,
            crate::app::OUTLINE_HEADER.min(section.h),
        )
    }

    /// Commit list under the header. Empty when the section is folded.
    pub(crate) fn timeline_list(&self) -> Rect {
        let section = self.layout.timeline;
        let header = self.timeline_header().h;
        Rect::new(
            section.x,
            section.y + header,
            section.w,
            (section.h - header).max(0.0),
        )
    }

    /// Place the timeline under the outline, taking height from the file tree.
    ///
    /// Call this after [`App::place_outline`]. The tree keeps at least three rows.
    /// The outline, when it is in the sidebar, moves up so the timeline sits under it.
    pub(in crate::app) fn place_timeline(&mut self) {
        let docked = self.outline_docked();
        let l = &mut self.layout;
        l.timeline = Rect::default();
        if self.panels.sidebar.view != SidebarView::Files || l.tree.h <= 0.0 {
            return;
        }
        let room = (l.tree.h - crate::app::OUTLINE_HEADER - TIMELINE_TREE_MIN).max(0.0);
        let state = &self.panels.timeline;
        let target = if state.open {
            state.height.clamp(TIMELINE_TREE_MIN.min(room), room)
        } else {
            0.0
        };
        let body = state
            .motion
            .map_or(target, |(from, clock)| clock.between(from, target));
        let h = (crate::app::OUTLINE_HEADER + body.min(room)).min(l.tree.h);
        if h <= 0.0 {
            return;
        }
        let y = if !docked && l.outline.h > 0.0 {
            l.outline.y -= h;
            l.outline.bottom()
        } else {
            l.tree.bottom() - h
        };
        l.tree.h -= h;
        l.timeline = Rect::new(l.tree.x, y, l.tree.w, h);
    }

    /// Fold or unfold the timeline. The fold is stored with the folder session.
    pub(in crate::app) fn toggle_timeline_section(&mut self) {
        let from = self.timeline_list().h;
        self.panels.timeline.open = !self.panels.timeline.open;
        self.panels.timeline.motion = self.clock(TREE_ANIMATION).map(|clock| (from, clock));
        self.relayout();
        self.sync_timeline();
        self.remember_session();
        self.request_redraw();
    }

    /// Load or refresh the open file's commits when the section is in the sidebar.
    pub(crate) fn sync_timeline(&mut self) {
        if !self.timeline_shown() {
            return;
        }
        self.poll_timeline();
        let path = self.editor.active().and_then(|doc| doc.path.clone());
        let Some(path) = path else {
            self.clear_timeline(TimelineEmpty::NoFile);
            return;
        };
        let Some(root) = path.parent().and_then(winc_editor::git::find_root) else {
            self.clear_timeline(TimelineEmpty::Outside);
            return;
        };
        let state = &self.panels.timeline;
        if state.shown.as_deref() == Some(path.as_path()) && state.pending.is_none() {
            return;
        }
        if state.pending.is_some() && state.loading.as_deref() == Some(path.as_path()) {
            return;
        }
        self.start_timeline_load(root, path);
    }

    /// Take a finished `git log`. A result for an older file is dropped.
    pub(in crate::app) fn poll_timeline(&mut self) {
        let Some(receiver) = self.panels.timeline.pending.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(loaded) if loaded.generation == self.panels.timeline.generation => {
                self.apply_timeline(loaded);
            }
            Ok(_) | Err(TryRecvError::Disconnected) => {}
            Err(TryRecvError::Empty) => self.panels.timeline.pending = Some(receiver),
        }
    }

    /// Text for an empty list.
    pub(crate) fn timeline_empty_message(&self) -> &'static str {
        match self.panels.timeline.empty.unwrap_or(TimelineEmpty::NoCommits) {
            TimelineEmpty::NoFile => "No file open",
            TimelineEmpty::Outside => "File is outside the repository",
            TimelineEmpty::Loading => "Loading…",
            TimelineEmpty::NoCommits => "No commits",
        }
    }

    /// Largest scroll of the commit list (logical pixels).
    pub(crate) fn timeline_max_scroll(&self) -> f32 {
        let rows = self.panels.timeline.rows.len() as f32 * TREE_ROW;
        (rows - self.timeline_list().h).max(0.0)
    }

    /// A click on the timeline header or a commit row.
    pub(in crate::app) fn click_timeline(&mut self, x: f32, y: f32) {
        if let Some(target) = hit(&self.hits.timeline, x, y) {
            match target {
                TimelineTarget::Header => self.toggle_timeline_section(),
                TimelineTarget::Row(index) => self.open_timeline_row(index),
            }
        }
        self.request_redraw();
    }

    /// Open commit `index` in the existing Git Log.
    pub(in crate::app) fn open_timeline_row(&mut self, index: usize) {
        let Some(row) = self.panels.timeline.rows.get(index) else {
            return;
        };
        let oid = row.oid.clone();
        if let Some(root) = self.panels.timeline.root.clone()
            && self.git.root.as_deref() != Some(root.as_path())
        {
            self.git_set_root(Some(root));
        }
        self.git_show_log_at(&oid);
    }

    fn clear_timeline(&mut self, empty: TimelineEmpty) {
        let state = &mut self.panels.timeline;
        state.rows.clear();
        state.shown = None;
        state.root = None;
        state.loading = None;
        state.pending = None;
        state.empty = Some(empty);
        state.scroll = 0.0;
        state.generation = state.generation.wrapping_add(1);
    }

    fn start_timeline_load(&mut self, root: PathBuf, path: PathBuf) {
        let state = &mut self.panels.timeline;
        state.generation = state.generation.wrapping_add(1);
        let generation = state.generation;
        state.loading = Some(path.clone());
        state.rows.clear();
        state.shown = None;
        state.root = Some(root.clone());
        state.empty = Some(TimelineEmpty::Loading);
        state.scroll = 0.0;
        let (sender, receiver) = mpsc::channel();
        state.pending = Some(receiver);
        self.spawn_git(UserEvent::Timeline, move |git| {
            let rows = match git {
                Ok(git) => read_file_log(&git, &root, &path),
                Err(err) => Err(err.to_string()),
            };
            let _ = sender.send(TimelineLoaded {
                generation,
                path,
                root,
                rows,
            });
        });
    }

    fn apply_timeline(&mut self, loaded: TimelineLoaded) {
        let state = &mut self.panels.timeline;
        state.loading = None;
        state.pending = None;
        state.shown = Some(loaded.path);
        state.root = Some(loaded.root);
        state.scroll = 0.0;
        match loaded.rows {
            Ok(rows) if rows.is_empty() => {
                state.rows.clear();
                state.empty = Some(TimelineEmpty::NoCommits);
            }
            Ok(rows) => {
                state.rows = rows;
                state.empty = None;
            }
            // A failed `git log` is not a successful empty history, but the list has no
            // other empty state for it. Show no commits rather than stay on Loading.
            Err(_) => {
                state.rows.clear();
                state.empty = Some(TimelineEmpty::NoCommits);
            }
        }
        self.request_redraw();
    }
}

/// Recent commits that touched `path`, newest first, via [`Git::log_stream`].
///
/// [`LogQuery::path`] follows renames (`git log --follow`).
fn read_file_log(git: &Git, root: &Path, path: &Path) -> Result<Vec<TimelineRow>, String> {
    let query = LogQuery {
        path: Some(path.to_path_buf()),
        ..LogQuery::default()
    };
    let mut stream = git.log_stream(root, &query)?;
    let commits = stream.next(TIMELINE_LIMIT)?;
    Ok(commits
        .into_iter()
        .map(|commit| TimelineRow {
            author: short_author(&commit.author, &commit.email),
            oid: commit.oid,
            subject: commit.subject,
            time: commit.time,
            local: commit.local,
        })
        .collect())
}

/// First word of the author name, or the part of the email before `@`.
fn short_author(name: &str, email: &str) -> String {
    let name = name.trim();
    if let Some(word) = name.split_whitespace().next() {
        return word.to_owned();
    }
    email.split('@').next().unwrap_or(email).to_owned()
}
