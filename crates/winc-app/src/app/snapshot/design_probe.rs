//! The design probe names the same kind of widget in the editor, Design mode, and Canvas.

use super::*;
use crate::app::design::DesignHit;
use crate::app::design::AppMode;
use crate::app::design_probe::{self, of_canvas, of_hover};
use crate::app::tools::ToolHit;
use crate::keymap::Action;

#[test]
fn the_probe_names_editor_design_and_canvas_from_one_map() {
    let status = of_hover(Hover::Status(crate::app::StatusItem::GitPanel)).unwrap();
    assert!(status.file.contains("view/status.rs"));
    assert!(status.tokens.contains("text"));

    let design = of_hover(Hover::Design(DesignHit::Mode(AppMode::Design))).unwrap();
    assert!(design.file.contains("view/design"));
    assert_eq!(design.font, "ui_small");

    let tool = of_hover(Hover::Tool(ToolHit::LiveThemerToggle)).unwrap();
    assert!(tool.file.contains("view/tools/livethemer.rs"));

    let mut ui = crate::app::canvas_ui::CanvasUi::new();
    ui.canvas_rect = cpui_render::Rect::new(0.0, 0.0, 400.0, 300.0);
    ui.export_rect = Some(cpui_render::Rect::new(420.0, 40.0, 80.0, 24.0));
    let page = of_canvas(&ui, 20.0, 20.0).unwrap();
    let button = of_canvas(&ui, 430.0, 50.0).unwrap();
    assert!(page.file.contains("view/canvas.rs"));
    assert!(button.file.contains("view/canvas.rs"));
    assert_ne!(page.name, button.name);

    let dir = sample_folder("design-probe");
    let mut app = app_with(&dir, false);
    app.run_action(Action::ToggleDesignProbe);
    assert!(app.design_probe);
    let look = app.canvas_look();
    assert!(look.probe);
    assert_eq!(look.ui, app.fonts.ui);
    assert_eq!(look.ui_small, app.fonts.ui_small);
    let _ = design_probe::card_rect(10.0, 10.0, app.layout.window);
}
