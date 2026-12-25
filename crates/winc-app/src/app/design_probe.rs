//! Design probe: one card for the editor, Design mode, and the Canvas window.
//!
//! The card names the widget under the pointer, the file that draws it, and the
//! palette role and font role it uses. All three modes read the same `Palette`
//! and the same `ViewFonts`.

use super::{App, Hover};
use super::canvas_ui::CanvasUi;
use super::design::DesignHit;
use super::tools::ToolHit;
use cpui_render::Rect;

/// What the pointer is on, in words an agent can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    /// Short name of the widget.
    pub name: &'static str,
    /// Source file that draws it, relative to the Meru repo.
    pub file: &'static str,
    /// Palette fields this widget uses.
    pub tokens: &'static str,
    /// Font role: `ui`, `ui_small`, or `code`.
    pub font: &'static str,
}

impl Probe {
    const fn new(
        name: &'static str,
        file: &'static str,
        tokens: &'static str,
        font: &'static str,
    ) -> Self {
        Self {
            name,
            file,
            tokens,
            font,
        }
    }

    /// Three lines: name, file, tokens and font.
    pub fn text(self) -> String {
        format!(
            "{}\n{}\n{} · {}",
            self.name, self.file, self.tokens, self.font
        )
    }
}

/// The widget under `hover` in the editor window or in Design mode.
pub fn of_hover(hover: Hover) -> Option<Probe> {
    use Hover::*;
    Some(match hover {
        Hover::None => return Option::None,
        Status(_) => Probe::new(
            "Status bar",
            "crates/winc-app/src/view/status.rs",
            "frame_bg text text_muted",
            "ui_small",
        ),
        SidebarButton | NewTab | TabList | Tab(_, _) => Probe::new(
            "Tab bar",
            "crates/winc-app/src/view/workspace/top_bar.rs",
            "editor_bg tab_fill tab_edge text",
            "ui",
        ),
        TreeRow(_) => Probe::new(
            "File tree",
            "crates/winc-app/src/view/workspace/sidebar.rs",
            "sidebar_bg text text_muted hover",
            "ui",
        ),
        Outline(_) => Probe::new(
            "Outline",
            "crates/winc-app/src/view/workspace/outline.rs",
            "sidebar_bg text text_muted",
            "ui_small",
        ),
        Timeline(_) => Probe::new(
            "Timeline",
            "crates/winc-app/src/view/workspace/timeline.rs",
            "sidebar_bg text text_muted",
            "ui_small",
        ),
        Crumb(_) => Probe::new(
            "Breadcrumb bar",
            "crates/winc-app/src/view/editor/breadcrumbs.rs",
            "editor_bg text text_muted",
            "ui_small",
        ),
        Tool(hit) => tool_probe(hit),
        Design(hit) => design_probe(hit),
        DesignSplitter(_) => Probe::new(
            "Design splitter",
            "crates/winc-app/src/view/design/mod.rs",
            "border",
            "ui",
        ),
        _ => Probe::new(
            "Editor chrome",
            "crates/winc-app/src/view.rs",
            "editor_bg text text_muted accent",
            "ui",
        ),
    })
}

fn tool_probe(hit: ToolHit) -> Probe {
    let file = match hit {
        ToolHit::OklchPanel | ToolHit::OklchRandom | ToolHit::OklchGraph(_) => {
            "crates/winc-app/src/view/tools/oklch_lab.rs"
        }
        ToolHit::HungnotesPanel | ToolHit::HungnotesTitleField | ToolHit::HungnotesBodyField => {
            "crates/winc-app/src/view/tools/hungnotes.rs"
        }
        ToolHit::FractalPanel | ToolHit::FractalBodyField | ToolHit::FractalSearchField => {
            "crates/winc-app/src/view/tools/fractalstyler.rs"
        }
        ToolHit::ProblemsPanel | ToolHit::ProblemsRow(_) => "crates/winc-app/src/view/tools/problems.rs",
        ToolHit::ChatPanel | ToolHit::ChatComposer | ToolHit::ChatTranscript => {
            "crates/winc-app/src/view/tools/chat.rs"
        }
        ToolHit::BrowserPanel | ToolHit::BrowserUrl | ToolHit::BrowserGo => {
            "crates/winc-app/src/view/tools/browser.rs"
        }
        _ => "crates/winc-app/src/view/tools/livethemer.rs",
    };
    Probe::new("Tool panel", file, "editor_bg text accent border", "ui_small")
}

fn design_probe(hit: DesignHit) -> Probe {
    let (name, file) = match hit {
        DesignHit::Mode(_) | DesignHit::Canvas | DesignHit::SubMode(_) => (
            "Design toolbar",
            "crates/winc-app/src/view/design/mod.rs",
        ),
        DesignHit::LayerRow(_) | DesignHit::ToggleLayers => (
            "Layers",
            "crates/winc-app/src/view/design/layers.rs",
        ),
        _ => ("Design inspector", "crates/winc-app/src/view/design/inspector.rs"),
    };
    Probe::new(name, file, "editor_bg text text_muted accent border", "ui_small")
}

/// The widget under `(x, y)` in the Canvas window.
pub fn of_canvas(ui: &CanvasUi, x: f32, y: f32) -> Option<Probe> {
    let file = "crates/winc-app/src/view/canvas.rs";
    if ui.export_rect.is_some_and(|r| r.contains(x, y))
        || ui.new_frame_rect.is_some_and(|r| r.contains(x, y))
        || ui.retry_rect.is_some_and(|r| r.contains(x, y))
    {
        return Some(Probe::new(
            "Canvas button",
            file,
            "accent text_on_accent border",
            "ui",
        ));
    }
    if ui.field_rects.iter().any(|(_, r)| r.contains(x, y)) {
        return Some(Probe::new(
            "Canvas inspector",
            file,
            "frame_bg text text_muted border",
            "ui_small",
        ));
    }
    if ui.canvas_rect.contains(x, y) {
        return Some(Probe::new(
            "Canvas page",
            file,
            "frame_bg text accent border",
            "ui",
        ));
    }
    None
}

impl App {
    /// Turn the design probe on or off. The same flag reaches the Canvas window
    /// through [`App::canvas_look`](crate::app::App::canvas_look).
    pub(crate) fn toggle_design_probe(&mut self) {
        self.design_probe = !self.design_probe;
        self.request_redraw();
    }

    /// Remember `text` and write it next to the config file so an agent can read it.
    pub(crate) fn note_design_probe(&mut self, text: &str) {
        if self.design_probe_note == text {
            return;
        }
        self.design_probe_note = text.to_owned();
        let Some(path) = winc_config::config_path() else {
            return;
        };
        let path = path.with_file_name("design-probe.txt");
        let _ = write_probe(&path, text);
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "design-probe.txt is a local file next to this machine's config"
)]
fn write_probe(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)
}

/// A card rectangle near `(x, y)` that stays inside `window`.
pub fn card_rect(x: f32, y: f32, window: Rect) -> Rect {
    let w = 280.0;
    let h = 64.0;
    let left = (x + 12.0).min((window.right() - w - 8.0).max(window.x + 8.0));
    let top = (y + 16.0).min((window.bottom() - h - 8.0).max(window.y + 8.0));
    Rect::new(left, top, w, h)
}
