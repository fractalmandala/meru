//! Unit and painted tests for the dockable Problems panel and invariants BF-001..BF-006.

use winc_config::{AuxKind, AuxPanel, AuxSession};
use winc_lsp::{Diagnostic, Position, Range, Severity};
use winit::event::{MouseScrollDelta, TouchPhase};

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::app::terminal::Dock;
use crate::app::tools::problems::{MAX_DISPLAY_PROBLEMS, PROBLEMS_ROW_H, ProblemRow, ProblemScope};
use crate::app::tools::{ToolFocus, ToolHit, ToolKind};
use crate::keymap::Action;

fn center_of(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn diag(line: usize, col: usize, severity: Severity, msg: &str) -> Diagnostic {
    Diagnostic {
        range: Range {
            start: Position {
                line,
                character: col,
            },
            end: Position {
                line,
                character: col + 1,
            },
        },
        severity: Some(severity),
        code: None,
        source: Some("test".into()),
        message: msg.into(),
        tags: Default::default(),
    }
}

#[test]
fn dock_defaults_move_pin_and_restore_without_overlap_bf001() {
    let dir = search_folder("problems-dock-bf001");
    let mut app = app_with(&dir, false);

    // Default dock for Problems is Bottom (`right == false`).
    assert!(!app.aux_tab_right(AuxTab::Problems));
    app.show_tool_tab(ToolKind::Problems);
    assert!(app.tool_tab_shown(ToolKind::Problems));
    let bottom_dock = app.aux_tab_dock(AuxTab::Problems);
    assert!(!app.dock_right(bottom_dock));

    // Move cleanly to Right and back to Bottom.
    app.move_aux_tab(AuxTab::Problems, true);
    assert!(app.aux_tab_right(AuxTab::Problems));
    assert!(app.tool_tab_shown(ToolKind::Problems));
    app.move_aux_tab(AuxTab::Problems, false);
    assert!(!app.aux_tab_right(AuxTab::Problems));
    assert!(app.tool_tab_shown(ToolKind::Problems));

    // Sprint 004: tool tabs are fixed tabs. They cannot be pinned, an old `pinnedTools` list is
    // ignored, and both tabs are always in their panels.
    app.set_aux_tab_pinned(AuxTab::Problems, true);
    assert!(!app.is_aux_tab_pinned(AuxTab::Problems));
    assert!(app.state.pinned_tools.is_empty());
    app.state.pinned_tools = vec!["problems".to_owned(), "oklch".to_owned()];
    app.tools = crate::app::tools::ToolsState::default();
    app.restore_pinned_tools();
    assert!(app.tool_open(ToolKind::Problems));
    assert!(app.tool_open(ToolKind::OklchLab));
    assert!(!app.tools.dock(ToolKind::Problems).in_panel);
    assert!(!app.tools.dock(ToolKind::OklchLab).in_panel);

    // BF-001: restore_aux_session() hides Problems before activating Outline in Bottom dock.
    app.config.outline_position = Some(winc_config::OutlinePosition::Bottom);
    let session = AuxSession {
        search: None,
        bookmarks: None,
        bottom: AuxPanel {
            open: true,
            maximized: false,
            shown: Some(AuxKind::Outline),
        },
        right: AuxPanel {
            open: true,
            maximized: false,
            shown: None,
        },
        height: 220.0,
        width: 320.0,
        tabs: Vec::new(),
    };
    app.restore_aux_session(Some(&session));
    assert!(app.outline_tab_shown());
    assert!(
        !app.tool_tab_shown(ToolKind::Problems),
        "Problems must not overlap restored Outline in Bottom dock"
    );

    // BF-001: reveal_result_tab() via dock_search_results() hides open Problems in same dock.
    app.show_tool_tab(ToolKind::Problems);
    assert!(app.tool_tab_shown(ToolKind::Problems));
    app.search_dialog.sides = vec![(None, false)];
    app.dock_search_results();
    assert!(app.docked_search_shown());
    assert!(
        !app.tool_tab_shown(ToolKind::Problems),
        "Problems must not overlap newly docked Search Results"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn live_diagnostics_filter_before_cap_and_click_jumps_bf004() {
    let dir = search_folder("problems-live-bf004");
    let alpha = dir.join("src/alpha.rs");
    let beta = dir.join("src/beta.rs");
    std::fs::write(&alpha, "fn alpha() {}\n").unwrap();
    std::fs::write(&beta, "fn beta() {\n    let x = 1;\n}\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&alpha);
    app.open_path(&beta);

    // Exceed MAX_DISPLAY_PROBLEMS in alpha.rs, plus 2 diagnostics in beta.rs.
    let mut alpha_diags = Vec::with_capacity(MAX_DISPLAY_PROBLEMS + 50);
    for i in 0..(MAX_DISPLAY_PROBLEMS + 50) {
        alpha_diags.push(diag(0, 0, Severity::Warning, &format!("alpha warn {i}")));
    }
    const SOURCE: u64 = 0x7777;
    for doc in &mut app.editor.documents {
        if doc.path.as_deref() == Some(alpha.as_path()) {
            doc.set_plugin_diagnostics(SOURCE, &alpha_diags);
        } else if doc.path.as_deref() == Some(beta.as_path()) {
            doc.set_plugin_diagnostics(
                SOURCE,
                &[
                    diag(1, 4, Severity::Error, "beta error on line 2"),
                    diag(0, 3, Severity::Information, "beta info on line 1"),
                ],
            );
        }
    }
    app.plugin_diagnostics_changed();

    app.show_tool_tab(ToolKind::Problems);
    paint(&mut app);

    // Total unfiltered count covers both files.
    assert_eq!(app.problems_total_count(), MAX_DISPLAY_PROBLEMS + 52);

    // BF-004: Switching to Current File (beta.rs) applies scope filter BEFORE capping at 2000,
    // so beta.rs diagnostics are never truncated away by alpha.rs.
    let current_chip = app
        .hits
        .tools
        .iter()
        .find(|(_, h)| *h == ToolHit::ProblemsScopeCurrent)
        .expect("Current File chip rect")
        .0;
    click(&mut app, center_of(current_chip));
    paint(&mut app);

    assert_eq!(app.tools.problems.scope, ProblemScope::CurrentFile);
    {
        let snap = app.tools.problems.snapshot();
        assert_eq!(snap.scope_errors, 1);
        assert_eq!(snap.scope_warnings, 0);
        assert_eq!(snap.scope_info, 1);
        // 1 FileHeader + 2 items = 3 rows.
        assert_eq!(snap.rows.len(), 3);
        assert!(matches!(
            snap.rows[0],
            ProblemRow::FileHeader { count: 2, .. }
        ));
    }

    // Filter out Info, leaving only the Error on line 1 (1-based line 2) col 4.
    let info_chip = app
        .hits
        .tools
        .iter()
        .find(|(_, h)| *h == ToolHit::ProblemsFilterInfo)
        .expect("Info chip rect")
        .0;
    click(&mut app, center_of(info_chip));
    paint(&mut app);
    assert_eq!(app.tools.problems.row_count(), 2);

    // Switch active tab to alpha.rs, then click beta.rs item row (index 1) to verify file + line jump.
    app.open_path(&alpha);
    // Keep scope All so beta.rs is visible even when alpha.rs is active.
    let all_chip = app
        .hits
        .tools
        .iter()
        .find(|(_, h)| *h == ToolHit::ProblemsScopeAll)
        .expect("All chip rect")
        .0;
    click(&mut app, center_of(all_chip));
    // Turn info back on and errors only? Keep only errors so beta.rs has 1 row right after alpha (0 errors).
    let warn_chip = app
        .hits
        .tools
        .iter()
        .find(|(_, h)| *h == ToolHit::ProblemsFilterWarnings)
        .expect("Warnings chip rect")
        .0;
    click(&mut app, center_of(warn_chip));
    paint(&mut app);

    // Only beta.rs Error remains: row 0 = FileHeader(beta.rs), row 1 = Item(line 1, col 4).
    assert_eq!(app.tools.problems.row_count(), 2);
    let list = app.tools.problems.list_rect;
    let row1_y = list.y + PROBLEMS_ROW_H * 1.5;
    click(&mut app, (list.x + 40.0, row1_y));

    let active_doc = app.editor.active().expect("active doc");
    assert_eq!(active_doc.path.as_deref(), Some(beta.as_path()));
    let (line, col) = active_doc.text().pos_to_line_col(active_doc.selection.head);
    assert_eq!((line, col), (1, 4));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn dock_collapse_resets_focus_and_non_field_actions_bf002_bf005() {
    let dir = search_folder("problems-focus-bf002-bf005");
    let main_rs = dir.join("src/main.rs");
    let mut app = app_with(&dir, false);
    app.open_path(&main_rs);

    // BF-005: ProblemsPanel is NOT a text field.
    assert!(!Focus::Tool(ToolFocus::ProblemsPanel).is_field());

    for doc in &mut app.editor.documents {
        if doc.path.as_deref() == Some(main_rs.as_path()) {
            doc.set_plugin_diagnostics(0x8888, &[diag(1, 4, Severity::Error, "sample error")]);
        }
    }
    app.plugin_diagnostics_changed();

    // Set terminal_right = true so Problems (Bottom) lives in Dock::Other.
    app.config.terminal_right = Some(true);
    app.show_tool_tab(ToolKind::Problems);
    paint(&mut app);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ProblemsPanel));

    // BF-005: SelectAll is a no-op and does NOT steal focus to Focus::Editor.
    assert!(app.run_action(Action::SelectAll));
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ProblemsPanel));

    // BF-005: ArrowDown selects row, Copy copies without stealing focus, Escape returns to Editor.
    app.on_key_problems(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::ArrowDown,
    ));
    assert_eq!(app.tools.problems.selected, Some(0));
    app.on_key_problems(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::ArrowDown,
    ));
    assert_eq!(app.tools.problems.selected, Some(1));
    assert!(app.run_action(Action::Copy));
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ProblemsPanel));
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some("src/main.rs:2:5: sample error")
    );
    app.on_key_problems(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Escape,
    ));
    assert_eq!(app.focus, Focus::Editor);
    app.set_focus(Focus::Tool(ToolFocus::ProblemsPanel));

    // BF-002: Problems (Bottom) is in Dock::Other,
    // so ToggleOtherTerminalPanel must be available even with zero terminal tabs.
    let other_dock = app.aux_tab_dock(AuxTab::Problems);
    assert_eq!(other_dock, Dock::Other);
    assert!(!app.terminal.dock_has_tabs(Dock::Other));
    assert!(app.other_terminal_button());
    assert!(app.action_available(Action::ToggleOtherTerminalPanel));

    // BF-002: Collapsing the dock via set_dock_open(dock, false) resets Focus::Tool(ProblemsPanel) -> Focus::Editor.
    app.set_dock_open(other_dock, false);
    assert_eq!(app.focus, Focus::Editor);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn status_bar_problems_toggle_lsp_menu_and_scroll_hit_bf003_bf006() {
    let dir = search_folder("problems-status-bf003-bf006");
    let main_rs = dir.join("src/main.rs");
    let mut app = app_with(&main_rs, false);

    // Add enough diagnostics to enable scrolling (> 15 items).
    let items: Vec<Diagnostic> = (0..25)
        .map(|i| diag(0, 0, Severity::Error, &format!("err {i}")))
        .collect();
    for doc in &mut app.editor.documents {
        if doc.path.as_deref() == Some(main_rs.as_path()) {
            doc.set_plugin_diagnostics(0x9999, &items);
        }
    }
    app.plugin_diagnostics_changed();
    paint(&mut app);

    // BF-003: the problem count is in the status bar. Sprint 004 removed the separate Problems
    // button: Problems is a fixed tab in the bottom panel.
    let problems_rect = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Problems)
        .expect("StatusItem::Problems in status hits")
        .0;

    // Clicking StatusItem::Problems opens & focuses the Problems panel.
    assert!(!app.tool_tab_shown(ToolKind::Problems));
    click(&mut app, center_of(problems_rect));
    assert!(app.tool_tab_shown(ToolKind::Problems));
    assert_eq!(app.focus, Focus::Tool(ToolFocus::ProblemsPanel));

    // Clicking StatusItem::Problems again toggles it closed.
    paint(&mut app);
    let problems_rect = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Problems)
        .unwrap()
        .0;
    click(&mut app, center_of(problems_rect));
    assert!(!app.tool_tab_shown(ToolKind::Problems));

    // MenuCommand::LspProblems opens the docked Problems panel.
    let doc_id = app.editor.active().unwrap().id;
    assert!(app.run_lsp_command(MenuCommand::LspProblems, doc_id));
    assert!(app.tool_tab_shown(ToolKind::Problems));

    // BF-006: Wheel scroll updates hovered row immediately before the next paint.
    paint(&mut app);
    let list = app.tools.problems.list_rect;
    let probe = (list.x + 40.0, list.y + PROBLEMS_ROW_H * 0.5);
    app.on_mouse_move(probe.0, probe.1);
    assert_eq!(
        app.tool_hit_at(probe.0, probe.1),
        Some(ToolHit::ProblemsRow(0))
    );
    assert_eq!(app.pointer.hover, Hover::Tool(ToolHit::ProblemsRow(0)));

    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(
            0.0,
            -f64::from(PROBLEMS_ROW_H * 3.0 * SCALE),
        )),
        TouchPhase::Moved,
    );
    assert!(app.tools.problems.scroll >= PROBLEMS_ROW_H * 2.5);
    assert!(
        matches!(app.pointer.hover, Hover::Tool(ToolHit::ProblemsRow(idx)) if idx >= 2),
        "Hover must update immediately on scroll without waiting for next frame, got {:?}",
        app.pointer.hover
    );

    // BF-004 (post-impl): collapsing the file group clamps scroll & max_scroll immediately.
    let list_top_row = app.tools.problems.list_rect;
    app.tools.problems.scroll = app.tools.problems.max_scroll;
    assert!(app.tools.problems.scroll > 0.0);
    // Collapse file header at index 0 directly via Enter on row 0.
    app.tools.problems.selected = Some(0);
    app.on_key_problems(&winit::keyboard::Key::Named(
        winit::keyboard::NamedKey::Enter,
    ));
    assert_eq!(app.tools.problems.row_count(), 1);
    assert_eq!(app.tools.problems.max_scroll, 0.0);
    assert_eq!(app.tools.problems.scroll, 0.0);
    let _ = list_top_row;

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tool_dock_side_persists_and_cmd_c_copies_in_problems_panel() {
    let dir = search_folder("problems-persist-cmd-c");
    let main_rs = dir.join("src/main.rs");
    let mut app = app_with(&dir, false);
    app.open_path(&main_rs);

    // BF-001 (post-impl): moving Problems to Right persists in state.tool_docks even when unpinned,
    // and restores right-side docking on a fresh App.
    app.show_tool_tab(ToolKind::Problems);
    app.move_aux_tab(AuxTab::Problems, true);
    assert_eq!(app.state.tool_docks.get("problems"), Some(&true));

    let saved_state = app.state.clone();
    let mut restored = blank_app(false);
    restored.state = saved_state;
    restored.restore_pinned_tools();
    assert!(restored.aux_tab_right(AuxTab::Problems));
    restored.show_tool_tab(ToolKind::Problems);
    assert!(restored.dock_right(restored.aux_tab_dock(AuxTab::Problems)));

    // BF-002 (post-impl): Cmd+C handled inside on_key_tool_key for ProblemsPanel copies selected row.
    for doc in &mut app.editor.documents {
        if doc.path.as_deref() == Some(main_rs.as_path()) {
            doc.set_plugin_diagnostics(0x1234, &[diag(0, 1, Severity::Warning, "unused var")]);
        }
    }
    app.plugin_diagnostics_changed();
    app.show_tool_tab(ToolKind::Problems);
    app.refresh_problems();
    app.tools.problems.selected = Some(1);
    app.set_clipboard(String::new(), false);
    assert!(app.on_key_tool_key(
        ToolFocus::ProblemsPanel,
        &winit::keyboard::Key::Character("c".into()),
        "c",
        true,
    ));
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some("src/main.rs:1:2: unused var")
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn problems_context_menu_copies_message_and_file_paths() {
    use crate::app::input::context_menu::MenuCommand;

    let dir = search_folder("problems-context-copy");
    let main_rs = dir.join("src/main.rs");
    let mut app = app_with(&dir, false);
    app.open_path(&main_rs);
    for doc in &mut app.editor.documents {
        if doc.path.as_deref() == Some(main_rs.as_path()) {
            doc.set_plugin_diagnostics(
                0x7777,
                &[
                    diag(1, 4, Severity::Error, "sample error"),
                    diag(0, 1, Severity::Warning, "unused var"),
                ],
            );
        }
    }
    app.plugin_diagnostics_changed();
    app.show_tool_tab(ToolKind::Problems);
    paint(&mut app);
    app.set_clipboard(String::new(), false);

    // Row 0 is the file header, row 1 the first diagnostic (see the BF-005 test above).
    assert_eq!(app.tools.problems.row_count(), 3);
    let list = app.tools.problems.list_rect;

    // Right-click the diagnostic row: copy its line, all lines, and its file's paths.
    right_click(&mut app, (list.x + 40.0, list.y + PROBLEMS_ROW_H * 1.5));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        commands,
        [
            MenuCommand::CopyProblemLine,
            MenuCommand::CopyAllProblems,
            MenuCommand::CopyFileName,
            MenuCommand::CopyPath,
            MenuCommand::CopyRelativePath,
        ]
    );
    app.run_menu_command(MenuCommand::CopyProblemLine);
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some("src/main.rs:1:2: unused var")
    );
    right_click(&mut app, (list.x + 40.0, list.y + PROBLEMS_ROW_H * 1.5));
    app.run_menu_command(MenuCommand::CopyAllProblems);
    let all = app.clipboard_text().expect("all messages copied");
    assert!(
        all.contains("sample error") && all.contains("unused var"),
        "{all}"
    );
    assert_eq!(all.lines().count(), 2, "{all}");

    // Right-click the file header: file name, full path, relative path.
    right_click(&mut app, (list.x + 40.0, list.y + PROBLEMS_ROW_H * 0.5));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        commands,
        [
            MenuCommand::CopyFileName,
            MenuCommand::CopyPath,
            MenuCommand::CopyRelativePath,
        ]
    );
    app.run_menu_command(MenuCommand::CopyFileName);
    assert_eq!(app.clipboard_text().as_deref(), Some("main.rs"));
    right_click(&mut app, (list.x + 40.0, list.y + PROBLEMS_ROW_H * 0.5));
    app.run_menu_command(MenuCommand::CopyRelativePath);
    assert_eq!(app.clipboard_text().as_deref(), Some("src/main.rs"));
    right_click(&mut app, (list.x + 40.0, list.y + PROBLEMS_ROW_H * 0.5));
    app.run_menu_command(MenuCommand::CopyPath);
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some(main_rs.to_string_lossy().as_ref())
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
