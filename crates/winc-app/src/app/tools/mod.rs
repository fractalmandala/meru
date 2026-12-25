//! Built-in right-side panel tools: OKLCH Lab, Hungnotes, Fractalstyler, Problems, and Agent chat.
//!
//! Each tool is a fixed tab in Winc's auxiliary panel system (`AuxTab`): always present in the tab
//! strip of its panel (the right panel by default, Problems in the bottom panel), never closed,
//! and movable to the other panel. Command Palette actions show a tool's tab.

pub mod browser;
pub mod chat;
pub mod fractalstyler;
pub mod hungnotes;
pub mod livethemer;
pub mod oklch_lab;
pub mod problems;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use self::browser::BrowserState;
use self::chat::ChatState;
use self::fractalstyler::FractalstylerState;
use self::hungnotes::HungnotesState;
use self::livethemer::LiveThemerState;
use self::oklch_lab::OklchLabState;
use self::problems::ProblemsState;
use crate::app::terminal::{Dock, header_height};
use crate::app::{App, AuxTab, Focus};
use crate::field::{TextField, Unit};

/// Built-in dockable panel tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolKind {
    /// OKLCH Lab color converter and gamut explorer.
    OklchLab,
    /// Hungnotes distraction-free Markdown scratchpad (`~/.hungnotes`).
    Hungnotes,
    /// Fractalstyler Sass/SCSS/CSS sidebar editor.
    Fractalstyler,
    /// Dockable live workspace Problems panel.
    Problems,
    /// Agent chat with the pi coding agent.
    Chat,
    /// Live Themer: live-edit the active theme's colors.
    LiveThemer,
    /// Browser: view a dev server in a panel.
    Browser,
}

impl ToolKind {
    /// All built-in tools in display order.
    pub const ALL: [Self; 7] = [
        Self::OklchLab,
        Self::Hungnotes,
        Self::Fractalstyler,
        Self::Problems,
        Self::Chat,
        Self::LiveThemer,
        Self::Browser,
    ];

    /// Order of the fixed tool tabs in a panel's tab strip.
    pub const TAB_ORDER: [Self; 7] = [
        Self::Chat,
        Self::LiveThemer,
        Self::Browser,
        Self::Fractalstyler,
        Self::Hungnotes,
        Self::OklchLab,
        Self::Problems,
    ];

    /// Corresponding [`AuxTab`] variant.
    pub const fn aux_tab(self) -> AuxTab {
        match self {
            Self::OklchLab => AuxTab::OklchLab,
            Self::Hungnotes => AuxTab::Hungnotes,
            Self::Fractalstyler => AuxTab::Fractalstyler,
            Self::Problems => AuxTab::Problems,
            Self::Chat => AuxTab::Chat,
            Self::LiveThemer => AuxTab::LiveThemer,
            Self::Browser => AuxTab::Browser,
        }
    }

    /// Default focus target when this tool panel becomes active.
    pub const fn default_focus(self) -> Focus {
        match self {
            Self::OklchLab => Focus::Tool(ToolFocus::OklchPanel),
            Self::Hungnotes => Focus::Tool(ToolFocus::HungnotesBody),
            Self::Fractalstyler => Focus::Tool(ToolFocus::FractalstylerBody),
            Self::Problems => Focus::Tool(ToolFocus::ProblemsPanel),
            Self::Chat => Focus::Tool(ToolFocus::ChatComposer),
            Self::LiveThemer => Focus::Tool(ToolFocus::LiveThemerPanel),
            Self::Browser => Focus::Tool(ToolFocus::BrowserPanel),
        }
    }

    /// Stable persisted identifier for `state.json`.
    pub const fn id(self) -> &'static str {
        match self {
            Self::OklchLab => "oklch",
            Self::Hungnotes => "hungnotes",
            Self::Fractalstyler => "fractalstyler",
            Self::Problems => "problems",
            Self::Chat => "chat",
            Self::LiveThemer => "livethemer",
            Self::Browser => "browser",
        }
    }

    /// Parse from a persisted identifier in `state.json`.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "oklch" => Some(Self::OklchLab),
            "hungnotes" => Some(Self::Hungnotes),
            "fractalstyler" => Some(Self::Fractalstyler),
            "problems" => Some(Self::Problems),
            "chat" => Some(Self::Chat),
            "livethemer" => Some(Self::LiveThemer),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }

    /// Extract the tool kind from an [`AuxTab`], if it is one of the built-in tools.
    pub const fn from_aux_tab(tab: AuxTab) -> Option<Self> {
        match tab {
            AuxTab::OklchLab => Some(Self::OklchLab),
            AuxTab::Hungnotes => Some(Self::Hungnotes),
            AuxTab::Fractalstyler => Some(Self::Fractalstyler),
            AuxTab::Problems => Some(Self::Problems),
            AuxTab::Chat => Some(Self::Chat),
            AuxTab::LiveThemer => Some(Self::LiveThemer),
            AuxTab::Browser => Some(Self::Browser),
            AuxTab::Outline | AuxTab::Result(_) => None,
        }
    }
}

/// Dock/tab bookkeeping for a single built-in tool.
#[derive(Debug, Clone, Copy)]
pub struct ToolDock {
    /// Whether this tool's tab is present in its dock. Tool tabs are fixed, so this stays `true`.
    pub open: bool,
    /// Whether this tool is the currently visible tab in its dock.
    pub in_panel: bool,
    /// `true` = right side panel (default); `false` = bottom panel.
    pub right: bool,
}

impl Default for ToolDock {
    fn default() -> Self {
        Self {
            open: true,
            in_panel: false,
            right: true,
        }
    }
}

/// Keyboard focus sub-target inside the right-panel tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolFocus {
    /// OKLCH Lab panel focused (no text input focused).
    OklchPanel,
    /// OKLCH Lab format field (`0=OKLCH, 1=HEX, 2=RGB, 3=HSL`).
    OklchFormat(usize),
    /// OKLCH Lab channel numeric input (`0=L, 1=C, 2=H, 3=A%`).
    OklchChannel(usize),
    /// Hungnotes editable title field.
    HungnotesTitle,
    /// Hungnotes Markdown editor body.
    HungnotesBody,
    /// Fractalstyler search input field.
    FractalstylerSearch,
    /// Fractalstyler inline new-file name input field.
    FractalstylerNewFile,
    /// Fractalstyler Sass code editor body.
    FractalstylerBody,
    /// Problems panel list/header focused (non-text interactive surface).
    ProblemsPanel,
    /// Agent chat message box.
    ChatComposer,
    /// Agent chat query field of the model picker.
    ChatModelQuery,
    /// Live Themer panel focused (no text input focused).
    LiveThemerPanel,
    /// Live Themer new-theme name input field.
    LiveThemerName,
    /// Browser panel focused (the page, not the address field).
    BrowserPanel,
    /// Browser address field.
    BrowserUrl,
}

impl ToolFocus {
    /// Which tool owns this focus target.
    pub const fn kind(self) -> ToolKind {
        match self {
            Self::OklchPanel | Self::OklchFormat(_) | Self::OklchChannel(_) => ToolKind::OklchLab,
            Self::HungnotesTitle | Self::HungnotesBody => ToolKind::Hungnotes,
            Self::FractalstylerSearch
            | Self::FractalstylerNewFile
            | Self::FractalstylerBody => ToolKind::Fractalstyler,
            Self::ProblemsPanel => ToolKind::Problems,
            Self::ChatComposer | Self::ChatModelQuery => ToolKind::Chat,
            Self::LiveThemerPanel | Self::LiveThemerName => ToolKind::LiveThemer,
            Self::BrowserPanel | Self::BrowserUrl => ToolKind::Browser,
        }
    }
}

/// Interactive hit targets inside the three right-panel tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolHit {
    /// Background of OKLCH Lab panel.
    OklchPanel,
    /// OKLCH random color button.
    OklchRandom,
    /// OKLCH load color from active editor selection/cursor.
    OklchLoadSelection,
    /// OKLCH toggle legacy vs modern CSS syntax.
    OklchToggleSyntax,
    /// OKLCH toggle uppercase HEX output.
    OklchToggleHexUpper,
    /// OKLCH toggle 2D gamut graphs.
    OklchToggleGraphs,
    /// OKLCH toggle Display P3 gamut layer.
    OklchToggleP3,
    /// OKLCH toggle Rec.2020 gamut layer.
    OklchToggleRec2020,
    /// OKLCH toggle 3D gamut solid view.
    OklchToggle3d,
    /// OKLCH copy button for format index `0..4`.
    OklchCopy(usize),
    /// OKLCH insert-into-editor button for format index `0..4`.
    OklchInsert(usize),
    /// OKLCH editable format text field `0..4`.
    OklchFormatField(usize),
    /// OKLCH editable channel numeric field `0..4`.
    OklchChannelField(usize),
    /// OKLCH interactive slider track `0..4` (`L, C, H, A`).
    OklchSlider(usize),
    /// OKLCH interactive 2D gamut cross-section graph `0..3`.
    OklchGraph(usize),
    /// OKLCH interactive 3D gamut solid canvas.
    OklchCloud,

    /// Background of Hungnotes panel.
    HungnotesPanel,
    /// Hungnotes "open in main editor" button.
    HungnotesOpenInEditor,
    /// Hungnotes "new note" button.
    HungnotesNewNote,
    /// Hungnotes "toggle previous notes drawer" button.
    HungnotesToggleDrawer,
    /// Hungnotes editable title input.
    HungnotesTitleField,
    /// Hungnotes Markdown editor body.
    HungnotesBodyField,
    /// Hungnotes previous-docs drawer item at index.
    HungnotesDrawerItem(usize),
    /// Hungnotes delete button on previous-docs drawer item at index.
    HungnotesDrawerDelete(usize),

    /// Background of Fractalstyler panel.
    FractalPanel,
    /// Fractalstyler "open current file in main editor" button/badge.
    FractalOpenInEditor,
    /// Fractalstyler "new file" toggle button.
    FractalNewFileToggle,
    /// Fractalstyler "pin/unpin current file" toggle button.
    FractalTogglePin,
    /// Fractalstyler "search styles" toggle button.
    FractalToggleSearch,
    /// Fractalstyler "file drawer" toggle button.
    FractalToggleDrawer,
    /// Fractalstyler "pick styles folder" button.
    FractalPickFolder,
    /// Fractalstyler pinned file strip item at index.
    FractalPinnedTab(usize),
    /// Fractalstyler search input field.
    FractalSearchField,
    /// Fractalstyler search result item at index.
    FractalSearchItem(usize),
    /// Fractalstyler inline new-file name input field.
    FractalNewFileField,
    /// Fractalstyler file drawer item at index.
    FractalDrawerItem(usize),
    /// Fractalstyler pin toggle on drawer item at index.
    FractalDrawerPin(usize),
    /// Fractalstyler Sass editor body.
    FractalBodyField,

    /// Background of Problems panel.
    ProblemsPanel,
    /// Problems scope chip: All Files.
    ProblemsScopeAll,
    /// Problems scope chip: Current File.
    ProblemsScopeCurrent,
    /// Problems severity filter chip: Errors.
    ProblemsFilterErrors,
    /// Problems severity filter chip: Warnings.
    ProblemsFilterWarnings,
    /// Problems severity filter chip: Info.
    ProblemsFilterInfo,
    /// Virtualized row in the Problems list (file header or diagnostic item).
    ProblemsRow(usize),

    /// Background of the Agent chat panel.
    ChatPanel,
    /// Agent chat "New" session button.
    ChatNew,
    /// Agent chat "Stop" button.
    ChatStop,
    /// Agent chat "Restart" button.
    ChatRestart,
    /// Agent chat access mode picker button.
    ChatAccess,
    /// Agent chat access mode picker row (index into `AccessMode::ALL`).
    ChatAccessRow(usize),
    /// Agent chat model picker button.
    ChatModel,
    /// Agent chat model picker row (index into the rows for the query and the chip).
    ChatModelRow(usize),
    /// Agent chat query field of the model picker.
    ChatModelQuery,
    /// Agent chat star of a model row (index into the rows for the query and the chip).
    ChatModelStar(usize),
    /// Agent chat chip of the model popover (index into the chips).
    ChatModelChip(usize),
    /// Agent chat background of the model popover.
    ChatModelPopover,
    /// Agent chat thinking level button.
    ChatThinking,
    /// Agent chat thinking level row (index into the rows of the list).
    ChatThinkingRow(usize),
    /// Agent chat dialog button at index.
    ChatDialogButton(usize),
    /// Agent chat mention list row (index into the matches).
    ChatMentionRow(usize),
    /// Agent chat transcript.
    ChatTranscript,
    /// Agent chat message box.
    ChatComposer,

    /// Background of the Live Themer panel.
    LiveThemerPanel,
    /// Live Themer live-mode switch.
    LiveThemerToggle,
    /// Live Themer design-probe switch.
    LiveThemerProbe,
    /// Live Themer color box of the variable row at index.
    LiveThemerVar(usize),
    /// Live Themer save-over-the-active-theme-file button.
    LiveThemerSave,
    /// Live Themer new-theme name input field.
    LiveThemerNewField,
    /// Live Themer save-as-a-new-theme button.
    LiveThemerNewSave,
    /// Background of the Browser panel (the page area).
    BrowserPanel,
    /// Browser address field.
    BrowserUrl,
    /// Browser Go button.
    BrowserGo,
    /// Browser Reload button.
    BrowserReload,
    /// Browser Pop Out button (system browser window).
    BrowserPopOut,
}

impl ToolHit {
    /// Whether hovering this hit should display an I-beam text cursor.
    pub const fn is_text_cursor(self) -> bool {
        matches!(
            self,
            Self::OklchFormatField(_)
                | Self::OklchChannelField(_)
                | Self::HungnotesTitleField
                | Self::HungnotesBodyField
                | Self::FractalSearchField
                | Self::FractalNewFileField
                | Self::FractalBodyField
                | Self::ChatComposer
                | Self::ChatModelQuery
                | Self::LiveThemerNewField
                | Self::BrowserUrl
        )
    }

    /// Whether hovering this hit should display a pointer/clickable cue or tooltip.
    pub const fn is_button(self) -> bool {
        !matches!(
            self,
            Self::OklchPanel
                | Self::HungnotesPanel
                | Self::FractalPanel
                | Self::ProblemsPanel
                | Self::ChatPanel
                | Self::LiveThemerPanel
                | Self::BrowserPanel
                | Self::ChatTranscript
                | Self::ChatModelPopover
                | Self::OklchSlider(_)
                | Self::OklchGraph(_)
                | Self::OklchCloud
        ) && !self.is_text_cursor()
    }
}

/// Active pointer drag inside one of the tools.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ToolDrag {
    /// Dragging OKLCH slider `0..4`.
    Slider(usize),
    /// Dragging OKLCH 2D gamut graph `0..3`.
    Graph(usize),
    /// Rotating OKLCH 3D gamut solid.
    Cloud {
        /// Last pointer position.
        last: (f32, f32),
    },
}

/// Aggregate state for all built-in dockable tools.
pub struct ToolsState {
    /// Dock state for OKLCH Lab.
    pub oklch_dock: ToolDock,
    /// Dock state for Hungnotes.
    pub hungnotes_dock: ToolDock,
    /// Dock state for Fractalstyler.
    pub fractalstyler_dock: ToolDock,
    /// Dock state for Problems (defaults to bottom panel: `right: false`).
    pub problems_dock: ToolDock,
    /// Dock state for Agent chat.
    pub chat_dock: ToolDock,
    /// Dock state for Live Themer.
    pub livethemer_dock: ToolDock,
    /// Dock state for Browser.
    pub browser_dock: ToolDock,
    /// Other pinned aux tabs (Outline / Search / Bookmarks) in the current session.
    pub pinned_aux: Vec<AuxTab>,
    /// OKLCH Lab state.
    pub oklch: OklchLabState,
    /// Hungnotes state.
    pub hungnotes: HungnotesState,
    /// Fractalstyler state.
    pub fractalstyler: FractalstylerState,
    /// Problems panel state.
    pub problems: ProblemsState,
    /// Agent chat state.
    pub chat: ChatState,
    /// Live Themer state.
    pub livethemer: LiveThemerState,
    /// Browser state.
    pub browser: BrowserState,
}

impl Default for ToolsState {
    fn default() -> Self {
        Self {
            oklch_dock: ToolDock::default(),
            hungnotes_dock: ToolDock::default(),
            fractalstyler_dock: ToolDock::default(),
            problems_dock: ToolDock {
                right: false,
                ..ToolDock::default()
            },
            chat_dock: ToolDock::default(),
            livethemer_dock: ToolDock::default(),
            browser_dock: ToolDock::default(),
            pinned_aux: Vec::new(),
            oklch: OklchLabState::default(),
            hungnotes: HungnotesState::default(),
            fractalstyler: FractalstylerState::default(),
            problems: ProblemsState::default(),
            chat: ChatState::default(),
            livethemer: LiveThemerState::default(),
            browser: BrowserState::default(),
        }
    }
}

impl ToolsState {
    /// Read dock state for `kind`.
    pub fn dock(&self, kind: ToolKind) -> ToolDock {
        match kind {
            ToolKind::OklchLab => self.oklch_dock,
            ToolKind::Hungnotes => self.hungnotes_dock,
            ToolKind::Fractalstyler => self.fractalstyler_dock,
            ToolKind::Problems => self.problems_dock,
            ToolKind::Chat => self.chat_dock,
            ToolKind::LiveThemer => self.livethemer_dock,
            ToolKind::Browser => self.browser_dock,
        }
    }

    /// Mutable dock state for `kind`.
    pub fn dock_mut(&mut self, kind: ToolKind) -> &mut ToolDock {
        match kind {
            ToolKind::OklchLab => &mut self.oklch_dock,
            ToolKind::Hungnotes => &mut self.hungnotes_dock,
            ToolKind::Fractalstyler => &mut self.fractalstyler_dock,
            ToolKind::Problems => &mut self.problems_dock,
            ToolKind::Chat => &mut self.chat_dock,
            ToolKind::LiveThemer => &mut self.livethemer_dock,
            ToolKind::Browser => &mut self.browser_dock,
        }
    }
}

impl App {
    /// Whether tool `kind` is open in the panel tab strip.
    pub(crate) fn tool_open(&self, kind: ToolKind) -> bool {
        self.tools.dock(kind).open
    }

    /// Whether tool `kind` is docked on the right side (`true`) or bottom (`false`).
    pub(crate) fn tool_right(&self, kind: ToolKind) -> bool {
        self.tools.dock(kind).right
    }

    /// Whether auxiliary tab `tab` is currently pinned in the panel tab strip. Tool tabs are fixed
    /// tabs and are never pinned.
    pub(crate) fn is_aux_tab_pinned(&self, tab: AuxTab) -> bool {
        ToolKind::from_aux_tab(tab).is_none() && self.tools.pinned_aux.contains(&tab)
    }

    /// Whether `tab` is a fixed tab: a tool tab, which has no close button and is never removed.
    pub(crate) fn is_fixed_aux_tab(tab: AuxTab) -> bool {
        ToolKind::from_aux_tab(tab).is_some()
    }

    /// Pin or unpin auxiliary tab `tab`. Tool tabs are fixed tabs and cannot be pinned.
    pub(in crate::app) fn set_aux_tab_pinned(&mut self, tab: AuxTab, pinned: bool) {
        if ToolKind::from_aux_tab(tab).is_some() {
            return;
        }
        if pinned {
            if !self.tools.pinned_aux.contains(&tab) {
                self.tools.pinned_aux.push(tab);
            }
        } else {
            self.tools.pinned_aux.retain(|&t| t != tab);
        }
        self.request_redraw();
    }

    /// Initialize lazy state for tool `kind` when it becomes active.
    pub(in crate::app) fn init_tool_state(&mut self, kind: ToolKind) {
        match kind {
            ToolKind::OklchLab => {}
            ToolKind::Hungnotes => {
                let dir = self.notes_dir();
                let notes = &mut self.tools.hungnotes;
                if notes.dir != dir {
                    notes.dir = dir;
                    notes.initialized = false;
                }
                notes.ensure_initialized();
            }
            ToolKind::Fractalstyler => {
                self.load_saved_fractalstyler();
                let root = self.editor.root().map(PathBuf::from);
                self.tools.fractalstyler.ensure_initialized(root.as_deref());
            }
            ToolKind::Problems => self.refresh_problems(),
            ToolKind::Chat => {
                self.chat_load_access_mode();
                self.ensure_chat();
            }
            ToolKind::LiveThemer => self.live_themer_sync(),
            ToolKind::Browser => {}
        }
    }

    /// Restore the saved side of each tool tab from `state.json`. Tool tabs are fixed tabs, so the
    /// old `pinnedTools` list is ignored.
    pub(in crate::app) fn restore_pinned_tools(&mut self) {
        for (id, &right) in &self.state.tool_docks {
            if let Some(kind) = ToolKind::from_id(id) {
                self.tools.dock_mut(kind).right = right;
            }
        }
        if !self.state.pinned_tools.is_empty() {
            self.update_state(|state| state.pinned_tools.clear());
        }
    }

    /// Whether tool `kind` is currently visible on screen inside its dock.
    pub(crate) fn tool_tab_shown(&self, kind: ToolKind) -> bool {
        let d = self.tools.dock(kind);
        d.open && d.in_panel && self.terminal.dock_visible(self.aux_tab_dock(kind.aux_tab()))
    }

    /// Content area (below the panel tab header) for the dock containing `kind`, if visible.
    pub(crate) fn tool_content_rect(&self, kind: ToolKind) -> Option<Rect> {
        if !self.tool_tab_shown(kind) {
            return None;
        }
        let dock = self.aux_tab_dock(kind.aux_tab());
        let card = self.terminal_dock_card(dock);
        if card.w <= 0.0 || card.h <= 0.0 {
            return None;
        }
        let top = card.y + header_height(card);
        Some(Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0)))
    }

    /// Toggle tool `kind`: hides its panel if the tool is shown, otherwise shows and focuses it.
    pub(in crate::app) fn toggle_tool_tab(&mut self, kind: ToolKind) {
        if self.tool_tab_shown(kind) {
            // A tool tab is fixed: hiding the tool hides its panel.
            let dock = self.aux_tab_dock(kind.aux_tab());
            self.set_dock_open(dock, false);
            if let Focus::Tool(tf) = self.focus
                && tf.kind() == kind
            {
                self.set_focus(Focus::Editor);
            }
            self.relayout();
            self.request_redraw();
        } else {
            self.show_tool_tab(kind);
        }
    }

    /// Open (if needed) and focus tool `kind` in its dock.
    pub(in crate::app) fn show_tool_tab(&mut self, kind: ToolKind) {
        self.tools.dock_mut(kind).open = true;
        let dock = self.aux_tab_dock(kind.aux_tab());
        self.hide_aux_tab(dock);
        self.tools.dock_mut(kind).in_panel = true;
        self.reveal_aux_panel(dock);
        self.init_tool_state(kind);
        self.set_focus(kind.default_focus());
        self.relayout();
        self.request_redraw();
    }

    /// Hide any tool currently marked `in_panel` in `dock`.
    pub(in crate::app) fn hide_tools_in_dock(&mut self, dock: Dock) {
        for kind in ToolKind::ALL {
            if self.aux_tab_dock(kind.aux_tab()) == dock {
                self.tools.dock_mut(kind).in_panel = false;
            }
        }
    }

    /// Flush all pending tool auto-saves (called on window close / exit).
    pub(in crate::app) fn flush_tools_saves(&mut self) {
        self.tools.hungnotes.flush_save();
        self.tools.fractalstyler.flush_save();
    }

    /// Periodic tick for debounced tool auto-saves and copied-badge reset.
    pub(in crate::app) fn tools_tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut bump = |t: Instant| {
            next = Some(next.map_or(t, |cur| cur.min(t)));
        };

        if let Some(due) = self.tools.hungnotes.save_due {
            if now >= due {
                self.tools.hungnotes.flush_save();
                self.request_redraw();
            } else {
                bump(due);
            }
        }
        if let Some(due) = self.tools.fractalstyler.save_due {
            if now >= due {
                self.tools.fractalstyler.flush_save();
                self.request_redraw();
            } else {
                bump(due);
            }
        }
        self.chat_tick();
        if let Some((_, at)) = self.tools.oklch.copied {
            let clear_at = at + Duration::from_millis(900);
            if now >= clear_at {
                self.tools.oklch.copied = None;
                self.request_redraw();
            } else {
                bump(clear_at);
            }
        }
        next
    }

    /// Return the mutable [`TextField`] for a focused [`ToolFocus`], if any.
    pub(in crate::app) fn tool_focused_field(&mut self, tf: ToolFocus) -> Option<&mut TextField> {
        match tf {
            ToolFocus::OklchPanel | ToolFocus::ProblemsPanel => None,
            ToolFocus::ChatComposer => Some(&mut self.tools.chat.composer),
            ToolFocus::ChatModelQuery => Some(&mut self.tools.chat.model_query),
            ToolFocus::LiveThemerPanel => None,
            ToolFocus::LiveThemerName => Some(&mut self.tools.livethemer.name_field),
            ToolFocus::BrowserPanel => None,
            ToolFocus::BrowserUrl => Some(&mut self.tools.browser.url_field),
            ToolFocus::OklchFormat(i) => self.tools.oklch.format_fields.get_mut(i),
            ToolFocus::OklchChannel(i) => self.tools.oklch.channel_fields.get_mut(i),
            ToolFocus::HungnotesTitle => Some(&mut self.tools.hungnotes.title),
            ToolFocus::HungnotesBody => Some(&mut self.tools.hungnotes.body),
            ToolFocus::FractalstylerSearch => Some(&mut self.tools.fractalstyler.search_query),
            ToolFocus::FractalstylerNewFile => Some(&mut self.tools.fractalstyler.new_file_input),
            ToolFocus::FractalstylerBody => Some(&mut self.tools.fractalstyler.body),
        }
    }

    /// React after a focused tool [`TextField`] changed its text.
    pub(in crate::app) fn tool_field_changed(&mut self, tf: ToolFocus) {
        match tf {
            ToolFocus::OklchPanel | ToolFocus::ProblemsPanel => {}
            ToolFocus::OklchFormat(i) => self.oklch_format_field_changed(i),
            ToolFocus::OklchChannel(i) => self.oklch_channel_field_changed(i),
            ToolFocus::HungnotesTitle => {}
            ToolFocus::HungnotesBody => self.tools.hungnotes.mark_dirty(),
            ToolFocus::FractalstylerSearch => {
                self.tools.fractalstyler.run_search();
            }
            ToolFocus::FractalstylerNewFile => {}
            ToolFocus::FractalstylerBody => self.tools.fractalstyler.mark_dirty(),
            ToolFocus::ChatComposer => self.chat_composer_changed(),
            ToolFocus::ChatModelQuery => self.tools.chat.reset_model_selection(),
            ToolFocus::LiveThemerPanel | ToolFocus::LiveThemerName => {}
            ToolFocus::BrowserPanel | ToolFocus::BrowserUrl => {}
        }
    }

    /// Hit-test visible dockable tools at `(x, y)`.
    pub(in crate::app) fn tool_hit_at(&self, x: f32, y: f32) -> Option<ToolHit> {
        for &(rect, hit) in &self.hits.tools {
            if rect.contains(x, y) {
                return Some(hit);
            }
        }
        if self.tool_tab_shown(ToolKind::Problems)
            && let Some(idx) = self.problems_row_at(x, y)
        {
            return Some(ToolHit::ProblemsRow(idx));
        }
        for kind in ToolKind::ALL {
            if self.tool_content_rect(kind).is_some_and(|r| r.contains(x, y)) {
                return Some(match kind {
                    ToolKind::OklchLab => ToolHit::OklchPanel,
                    ToolKind::Hungnotes => ToolHit::HungnotesPanel,
                    ToolKind::Fractalstyler => ToolHit::FractalPanel,
                    ToolKind::Problems => ToolHit::ProblemsPanel,
                    ToolKind::Chat => ToolHit::ChatPanel,
                    ToolKind::LiveThemer => ToolHit::LiveThemerPanel,
                    ToolKind::Browser => ToolHit::BrowserPanel,
                });
            }
        }
        None
    }

    /// Return which tool panel contains `(x, y)` for wheel scrolling.
    pub(in crate::app) fn tool_scroll_at(&self, x: f32, y: f32) -> Option<ToolKind> {
        ToolKind::ALL
            .into_iter()
            .find(|&kind| self.tool_content_rect(kind).is_some_and(|r| r.contains(x, y)))
    }

    /// Scroll the active tool panel by vertical delta `dy` (logical pixels; positive scrolls down).
    /// `along` is the main axis of the wheel, for rows that scroll sideways.
    pub(in crate::app) fn scroll_tool_by(&mut self, kind: ToolKind, dy: f32, along: f32) {
        match kind {
            ToolKind::OklchLab => {
                let s = &mut self.tools.oklch;
                s.scroll = (s.scroll + dy).clamp(0.0, s.max_scroll);
            }
            ToolKind::Hungnotes => {
                let s = &mut self.tools.hungnotes;
                if s.drawer_open {
                    s.drawer_scroll = (s.drawer_scroll + dy).clamp(0.0, s.drawer_max_scroll);
                } else {
                    s.body.view.scroll = (s.body.view.scroll + dy).max(0.0);
                }
            }
            ToolKind::Fractalstyler => {
                let s = &mut self.tools.fractalstyler;
                if s.search_open {
                    s.search_scroll = (s.search_scroll + dy).clamp(0.0, s.search_max_scroll);
                } else if s.drawer_open {
                    s.drawer_scroll = (s.drawer_scroll + dy).clamp(0.0, s.drawer_max_scroll);
                } else {
                    s.body.view.scroll = (s.body.view.scroll + dy).max(0.0);
                }
            }
            ToolKind::Problems => {
                self.refresh_problems();
                let s = &mut self.tools.problems;
                let max_scroll = if s.list_rect.h > 0.0 {
                    (s.row_count() as f32 * problems::PROBLEMS_ROW_H - s.list_rect.h).max(0.0)
                } else {
                    s.max_scroll
                };
                s.max_scroll = max_scroll;
                s.scroll = (s.scroll + dy).clamp(0.0, max_scroll);
            }
            ToolKind::Chat => {
                let (x, y) = self.pointer.mouse;
                let s = &mut self.tools.chat;
                if s.model_open && s.model_rect.is_some_and(|r| r.contains(x, y)) {
                    // The wheel over the popover never scrolls the transcript under it.
                    if s.chip_rect.contains(x, y) {
                        s.chip_scroll = (s.chip_scroll + along).clamp(0.0, s.chip_max_scroll);
                    } else if s.model_list_rect.contains(x, y) {
                        s.model_scroll = (s.model_scroll + dy).clamp(0.0, s.model_max_scroll);
                    }
                } else if s.composer_rect.contains(x, y) {
                    s.composer.view.scroll = (s.composer.view.scroll + dy).max(0.0);
                } else if let Some(m) = s
                    .mention
                    .as_mut()
                    .filter(|_| s.mention_rect.is_some_and(|r| r.contains(x, y)))
                {
                    let max_first = m.matches.len().saturating_sub(chat::MENTION_VISIBLE);
                    let step = if dy > 0.0 { 1 } else { -1 };
                    m.first = m.first.saturating_add_signed(step).min(max_first);
                } else {
                    s.scroll_by(dy);
                }
            }
            ToolKind::Browser => {}
            ToolKind::LiveThemer => {
                let s = &mut self.tools.livethemer;
                s.scroll = (s.scroll + dy).clamp(0.0, s.max_scroll);
            }
        }
        self.request_redraw();
    }

    /// Handle pointer press on a [`ToolHit`].
    pub(in crate::app) fn press_tool_hit(&mut self, hit: ToolHit, x: f32, y: f32, clicks: u8) {
        match hit {
            ToolHit::OklchPanel
            | ToolHit::OklchRandom
            | ToolHit::OklchLoadSelection
            | ToolHit::OklchToggleSyntax
            | ToolHit::OklchToggleHexUpper
            | ToolHit::OklchToggleGraphs
            | ToolHit::OklchToggleP3
            | ToolHit::OklchToggleRec2020
            | ToolHit::OklchToggle3d
            | ToolHit::OklchCopy(_)
            | ToolHit::OklchInsert(_)
            | ToolHit::OklchFormatField(_)
            | ToolHit::OklchChannelField(_)
            | ToolHit::OklchSlider(_)
            | ToolHit::OklchGraph(_)
            | ToolHit::OklchCloud => self.press_oklch_hit(hit, x, y, clicks),

            ToolHit::HungnotesPanel
            | ToolHit::HungnotesOpenInEditor
            | ToolHit::HungnotesNewNote
            | ToolHit::HungnotesToggleDrawer
            | ToolHit::HungnotesTitleField
            | ToolHit::HungnotesBodyField
            | ToolHit::HungnotesDrawerItem(_)
            | ToolHit::HungnotesDrawerDelete(_) => self.press_hungnotes_hit(hit, x, y, clicks),

            ToolHit::FractalPanel
            | ToolHit::FractalOpenInEditor
            | ToolHit::FractalNewFileToggle
            | ToolHit::FractalTogglePin
            | ToolHit::FractalToggleSearch
            | ToolHit::FractalToggleDrawer
            | ToolHit::FractalPickFolder
            | ToolHit::FractalPinnedTab(_)
            | ToolHit::FractalSearchField
            | ToolHit::FractalSearchItem(_)
            | ToolHit::FractalNewFileField
            | ToolHit::FractalDrawerItem(_)
            | ToolHit::FractalDrawerPin(_)
            | ToolHit::FractalBodyField => self.press_fractalstyler_hit(hit, x, y, clicks),

            ToolHit::ProblemsPanel
            | ToolHit::ProblemsScopeAll
            | ToolHit::ProblemsScopeCurrent
            | ToolHit::ProblemsFilterErrors
            | ToolHit::ProblemsFilterWarnings
            | ToolHit::ProblemsFilterInfo
            | ToolHit::ProblemsRow(_) => self.press_problems_hit(hit),

            ToolHit::ChatPanel
            | ToolHit::ChatNew
            | ToolHit::ChatStop
            | ToolHit::ChatRestart
            | ToolHit::ChatAccess
            | ToolHit::ChatAccessRow(_)
            | ToolHit::ChatModel
            | ToolHit::ChatModelRow(_)
            | ToolHit::ChatModelQuery
            | ToolHit::ChatModelStar(_)
            | ToolHit::ChatModelChip(_)
            | ToolHit::ChatModelPopover
            | ToolHit::ChatThinking
            | ToolHit::ChatThinkingRow(_)
            | ToolHit::ChatDialogButton(_)
            | ToolHit::ChatMentionRow(_)
            | ToolHit::ChatTranscript
            | ToolHit::ChatComposer => self.press_chat_hit(hit, x, y, clicks),

            ToolHit::LiveThemerPanel
            | ToolHit::LiveThemerToggle
            | ToolHit::LiveThemerProbe
            | ToolHit::LiveThemerVar(_)
            | ToolHit::LiveThemerSave
            | ToolHit::LiveThemerNewField
            | ToolHit::LiveThemerNewSave => self.press_livethemer_hit(hit, x, y, clicks),

            ToolHit::BrowserPanel
            | ToolHit::BrowserUrl
            | ToolHit::BrowserGo
            | ToolHit::BrowserReload
            | ToolHit::BrowserPopOut => self.press_browser_hit(hit, x, y, clicks),
        }
    }

    /// Handle pointer drag movement for a [`ToolDrag`].
    pub(in crate::app) fn drag_tool(&mut self, drag: ToolDrag, x: f32, y: f32) {
        match drag {
            ToolDrag::Slider(idx) => self.oklch_update_slider(idx, x),
            ToolDrag::Graph(idx) => self.oklch_update_graph(idx, x, y),
            ToolDrag::Cloud { last } => {
                let dx = x - last.0;
                let dy = y - last.1;
                self.tools.oklch.cloud.yaw += dx * 0.012;
                self.tools.oklch.cloud.pitch =
                    (self.tools.oklch.cloud.pitch + dy * 0.012).clamp(-1.4, 1.4);
                self.pointer.drag = crate::app::Drag::Tool(ToolDrag::Cloud { last: (x, y) });
                self.request_redraw();
            }
        }
    }

    /// Handle keyboard input when `self.focus` is `Focus::Tool(tf)`.
    pub(in crate::app) fn on_key_tool(&mut self, tf: ToolFocus, event: &KeyEvent, base: &str, cmd: bool) {
        if !self.on_key_tool_key(tf, &event.logical_key, base, cmd) {
            self.on_key_field(event, base, cmd);
        }
        if tf == ToolFocus::ChatComposer {
            self.chat_sync_mention();
        }
    }

    /// Handle non-field and tool-specific shortcuts when `self.focus` is `Focus::Tool(tf)`.
    /// Returns `true` if handled without needing [`Self::on_key_field`].
    pub(in crate::app) fn on_key_tool_key(
        &mut self,
        tf: ToolFocus,
        key: &Key,
        base: &str,
        cmd: bool,
    ) -> bool {
        let shift = self.pointer.modifiers.shift_key();
        // Immediate save shortcut inside Hungnotes or Fractalstyler.
        if cmd && base == "s" {
            match tf.kind() {
                ToolKind::Hungnotes => {
                    self.tools.hungnotes.flush_save();
                    self.flash("Hungnotes: saved");
                }
                ToolKind::Fractalstyler => {
                    self.tools.fractalstyler.flush_save();
                    self.flash("Fractalstyler: saved");
                }
                ToolKind::OklchLab
                | ToolKind::Problems
                | ToolKind::Chat
                | ToolKind::LiveThemer
                | ToolKind::Browser => {}
            }
            self.request_redraw();
            return true;
        }
        // Quick search shortcut inside Fractalstyler.
        if cmd && base == "f" && tf.kind() == ToolKind::Fractalstyler {
            self.tools.fractalstyler.search_open = true;
            self.tools.fractalstyler.drawer_open = false;
            self.tools.fractalstyler.new_file_open = false;
            self.tools.fractalstyler.refresh_files();
            self.tools.fractalstyler.run_search();
            self.set_focus(Focus::Tool(ToolFocus::FractalstylerSearch));
            self.request_redraw();
            return true;
        }
        let mut handled = true;
        match tf {
            ToolFocus::OklchPanel => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    self.set_focus(Focus::Editor);
                }
            }
            ToolFocus::LiveThemerPanel => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    self.set_focus(Focus::Editor);
                }
            }
            ToolFocus::BrowserPanel => {
                if matches!(key, Key::Named(NamedKey::Escape)) {
                    self.set_focus(Focus::Editor);
                }
            }
            ToolFocus::BrowserUrl => match key {
                Key::Named(NamedKey::Enter) => {
                    self.browser_navigate();
                }
                Key::Named(NamedKey::Escape) => {
                    self.set_focus(Focus::Tool(ToolFocus::BrowserPanel));
                }
                _ => handled = false,
            },
            ToolFocus::LiveThemerName => match key {
                Key::Named(NamedKey::Enter) => {
                    self.live_themer_save_new();
                    self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
                }
                Key::Named(NamedKey::Escape) => {
                    self.set_focus(Focus::Tool(ToolFocus::LiveThemerPanel));
                }
                _ => handled = false,
            },
            ToolFocus::ProblemsPanel => {
                if cmd && base == "c" {
                    self.copy_selected_problem();
                    self.request_redraw();
                    return true;
                }
                self.on_key_problems(key);
            }
            ToolFocus::ChatComposer => handled = self.on_key_chat(key, cmd),
            ToolFocus::ChatModelQuery => handled = self.on_key_chat_model(key),
            ToolFocus::OklchFormat(_) | ToolFocus::OklchChannel(_) => match key {
                Key::Named(NamedKey::Enter | NamedKey::Escape) => {
                    self.oklch_normalize_fields();
                    self.set_focus(Focus::Tool(ToolFocus::OklchPanel));
                }
                _ => handled = false,
            },
            ToolFocus::HungnotesTitle => match key {
                Key::Named(NamedKey::Enter) => {
                    if let Some(msg) = self.tools.hungnotes.commit_title_rename() {
                        self.flash(msg);
                    }
                    self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
                }
                Key::Named(NamedKey::Escape) => {
                    let cur = self
                        .tools
                        .hungnotes
                        .current_file
                        .trim_end_matches(".md")
                        .to_owned();
                    self.tools.hungnotes.title.set_text(&cur);
                    self.set_focus(Focus::Tool(ToolFocus::HungnotesBody));
                }
                _ => handled = false,
            },
            ToolFocus::HungnotesBody | ToolFocus::FractalstylerBody => match key {
                Key::Named(NamedKey::Enter) => {
                    self.edit_field(|f| f.insert("\n"));
                }
                Key::Named(NamedKey::Tab) => {
                    if shift {
                        // Outdent: remove leading tab or 2 spaces on current line
                        self.edit_field(|f| {
                            let caret = f.caret();
                            let line_start = f.text()[..caret].rfind('\n').map_or(0, |i| i + 1);
                            let rest = &f.text()[line_start..];
                            let remove = if rest.starts_with('\t') {
                                1
                            } else if rest.starts_with("  ") {
                                2
                            } else if rest.starts_with(' ') {
                                1
                            } else {
                                0
                            };
                            if remove == 0 {
                                return false;
                            }
                            let mut next = String::with_capacity(f.text().len() - remove);
                            next.push_str(&f.text()[..line_start]);
                            next.push_str(&f.text()[line_start + remove..]);
                            let next_caret = if caret >= line_start + remove {
                                caret - remove
                            } else {
                                line_start
                            };
                            f.set_text(&next);
                            f.set_caret(next_caret, false);
                            true
                        });
                    } else if tf == ToolFocus::HungnotesBody {
                        self.edit_field(|f| f.insert("  "));
                    } else {
                        self.edit_field(|f| f.insert("\t"));
                    }
                }
                Key::Named(NamedKey::ArrowUp) if !cmd => {
                    self.edit_field(|f| {
                        f.move_vertical(false, shift);
                        false
                    });
                }
                Key::Named(NamedKey::ArrowDown) if !cmd => {
                    self.edit_field(|f| {
                        f.move_vertical(true, shift);
                        false
                    });
                }
                Key::Named(NamedKey::PageUp) => {
                    self.edit_field(|f| {
                        f.move_page(false, shift);
                        false
                    });
                }
                Key::Named(NamedKey::PageDown) => {
                    self.edit_field(|f| {
                        f.move_page(true, shift);
                        false
                    });
                }
                _ => handled = false,
            },
            ToolFocus::FractalstylerSearch => match key {
                Key::Named(NamedKey::Escape) => {
                    self.tools.fractalstyler.search_open = false;
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
                Key::Named(NamedKey::ArrowDown) => {
                    let n = self.tools.fractalstyler.search_results.len();
                    if n > 0 {
                        self.tools.fractalstyler.search_selected =
                            (self.tools.fractalstyler.search_selected + 1) % n;
                    }
                }
                Key::Named(NamedKey::ArrowUp) => {
                    let n = self.tools.fractalstyler.search_results.len();
                    if n > 0 {
                        self.tools.fractalstyler.search_selected =
                            (self.tools.fractalstyler.search_selected + n - 1) % n;
                    }
                }
                Key::Named(NamedKey::Enter) => {
                    let idx = self.tools.fractalstyler.search_selected;
                    if let Some(m) = self.tools.fractalstyler.search_results.get(idx).cloned() {
                        self.tools.fractalstyler.load_file(&m.filename, Some(m.line));
                        self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                    }
                }
                _ => handled = false,
            },
            ToolFocus::FractalstylerNewFile => match key {
                Key::Named(NamedKey::Enter) => {
                    let name = self.tools.fractalstyler.new_file_input.text().to_owned();
                    self.tools.fractalstyler.new_file_open = false;
                    if let Some(msg) = self.tools.fractalstyler.create_file(&name) {
                        self.flash(msg);
                    }
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
                Key::Named(NamedKey::Escape) => {
                    self.tools.fractalstyler.new_file_open = false;
                    self.set_focus(Focus::Tool(ToolFocus::FractalstylerBody));
                }
                _ => handled = false,
            },
        }
        let _ = Unit::Char;
        if handled {
            self.request_redraw();
        }
        handled
    }

    /// Tooltip text for hovering a tool button.
    pub(crate) fn tool_tooltip(&self, hit: ToolHit) -> Option<(Rect, String)> {
        let rect = self
            .hits
            .tools
            .iter()
            .find(|(_, h)| *h == hit)
            .map(|(r, _)| *r)?;
        let label = match hit {
            ToolHit::OklchRandom => "Random color",
            ToolHit::OklchLoadSelection => "Load color from active editor",
            ToolHit::OklchToggleSyntax => "Toggle modern vs legacy CSS syntax",
            ToolHit::OklchToggleHexUpper => "Toggle uppercase HEX",
            ToolHit::OklchCopy(_) => "Copy color",
            ToolHit::OklchInsert(_) => "Insert into active editor",
            ToolHit::HungnotesOpenInEditor => "Open note in main editor",
            ToolHit::HungnotesNewNote => "New dated note",
            ToolHit::HungnotesToggleDrawer => "Previous notes",
            ToolHit::HungnotesDrawerDelete(_) => "Delete note",
            ToolHit::FractalOpenInEditor => "Open style file in main editor",
            ToolHit::FractalNewFileToggle => "New style file",
            ToolHit::FractalTogglePin => "Pin or unpin current file",
            ToolHit::FractalToggleSearch => "Search across all style files",
            ToolHit::FractalToggleDrawer => "All style files",
            ToolHit::FractalPickFolder => "Choose styles folder",
            ToolHit::ProblemsScopeAll => "Show problems across all files",
            ToolHit::ProblemsScopeCurrent => "Show problems in current file only",
            ToolHit::ProblemsFilterErrors => "Toggle error diagnostics",
            ToolHit::ProblemsFilterWarnings => "Toggle warning diagnostics",
            ToolHit::ProblemsFilterInfo => "Toggle info and hint diagnostics",
            ToolHit::ChatNew => "Start a new pi session",
            ToolHit::ChatStop => "Stop the agent (Escape)",
            ToolHit::ChatRestart => "Start pi again",
            ToolHit::ChatAccess => "Access mode",
            ToolHit::ChatModel => "Model",
            ToolHit::ChatThinking => "Thinking level",
            ToolHit::LiveThemerToggle => "Live editing of the active theme",
            ToolHit::LiveThemerProbe => "Name the widget under the pointer",
            ToolHit::BrowserGo => "Load the address",
            ToolHit::BrowserReload => "Reload the page",
            ToolHit::BrowserPopOut => "Open in a browser window",
            ToolHit::BrowserUrl => "Address",
            ToolHit::LiveThemerSave => "Save over the active theme file",
            ToolHit::LiveThemerNewSave => "Save the live colors as a new theme",
            ToolHit::LiveThemerVar(_) => "Pick this color",
            _ => return None,
        };
        Some((rect, label.to_owned()))
    }
}
