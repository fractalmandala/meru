//! Panel shortcuts, fixed tool tabs, and the saved Fractalstyler folder (sprint 004).

use super::*;
use crate::app::StatusItem;
use crate::app::terminal::{Dock, HeaderHit};
use crate::app::tools::{ToolFocus, ToolHit, ToolKind};
use crate::keymap::Action;

/// `terminal.position`: the default terminal panel on the right (`true`) or at the bottom.
fn with_position(app: &mut App, right: bool) {
    app.config.terminal_right = Some(right);
}

fn right_dock(app: &App) -> Dock {
    app.side_dock(true)
}

fn bottom_dock(app: &App) -> Dock {
    app.side_dock(false)
}

/// The tabs that the header of `dock` draws, as hits, left to right.
fn strip_tabs(app: &mut App, dock: Dock) -> Vec<(Rect, AuxTab)> {
    let group = app.ensure_terminal_dock_group(dock);
    app.focus_terminal_group(group);
    paint(app);
    let mut tabs: Vec<(Rect, AuxTab)> = (app.hits.terminal.iter())
        .filter_map(|&(rect, hit)| match hit {
            HeaderHit::AuxTab(tab) => Some((rect, tab)),
            _ => None,
        })
        .collect();
    tabs.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    tabs
}

#[test]
fn right_and_bottom_shortcuts_act_on_a_side_b2_b4() {
    for position_right in [false, true] {
        let dir = sample_folder(&format!("side-panels-b2-{position_right}"));
        let mut app = app_with(&dir, false);
        with_position(&mut app, position_right);
        let right = right_dock(&app);
        let bottom = bottom_dock(&app);
        assert_ne!(right, bottom);
        assert!(app.dock_right(right));
        assert!(!app.dock_right(bottom));

        // ⌘⌥B shows the right panel and shows the Agent tab first (B5).
        app.run_action(Action::ToggleRightPanel);
        assert!(
            app.terminal.dock(right).open,
            "position_right={position_right}"
        );
        assert!(!app.terminal.dock(bottom).open);
        assert!(app.tool_tab_shown(ToolKind::Roam));
        assert_eq!(app.focus, Focus::Tool(ToolFocus::RoamPanel));

        // ⌘⌥B again hides it, and the focus goes back to the editor (B8).
        app.run_action(Action::ToggleRightPanel);
        assert!(!app.terminal.dock(right).open);
        assert_eq!(app.focus, Focus::Editor);

        // ⌘J acts on the bottom panel only.
        app.run_action(Action::ToggleBottomPanel);
        assert!(app.terminal.dock(bottom).open);
        assert!(!app.terminal.dock(right).open);
        app.run_action(Action::ToggleBottomPanel);
        assert!(!app.terminal.dock(bottom).open);
    }
}

#[test]
fn right_panel_comes_back_with_its_last_tab_b5() {
    let dir = sample_folder("side-panels-b5");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Hungnotes);
    let right = right_dock(&app);
    assert!(app.tool_tab_shown(ToolKind::Hungnotes));
    app.run_action(Action::ToggleRightPanel);
    assert!(!app.terminal.dock(right).open);
    assert!(!app.tool_tab_shown(ToolKind::Hungnotes));
    app.run_action(Action::ToggleRightPanel);
    assert!(app.terminal.dock(right).open);
    assert!(app.tool_tab_shown(ToolKind::Hungnotes));
    assert!(!app.tool_tab_shown(ToolKind::Roam));
    assert_eq!(app.focus, Focus::Tool(ToolFocus::HungnotesBody));
}

#[test]
fn bottom_panel_with_nothing_shown_starts_a_terminal_b6() {
    let dir = sample_folder("side-panels-b6");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    let bottom = bottom_dock(&app);
    app.run_action(Action::ToggleBottomPanel);
    assert!(app.terminal.dock(bottom).open);
    assert!(
        app.terminal.dock_has_tabs(bottom),
        "⌘J queues a terminal in the bottom panel"
    );
    assert!(app.shown_aux_tab_in(bottom).is_none());
    assert_eq!(app.focus, Focus::Terminal);
}

#[test]
fn panel_shortcuts_are_always_available_b9() {
    let dir = sample_folder("side-panels-b9");
    let app = app_with(&dir, false);
    assert!(app.action_available(Action::ToggleRightPanel));
    assert!(app.action_available(Action::ToggleBottomPanel));
}

#[test]
fn status_bar_has_no_tool_buttons_b14() {
    let dir = sample_folder("side-panels-b14");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let items: Vec<StatusItem> = app.hits.status.iter().map(|&(_, item)| item).collect();
    // The panel switch for the right panel is there; no button per tool is.
    assert!(items.contains(&StatusItem::OtherTerminal), "{items:?}");
    assert_eq!(
        items
            .iter()
            .filter(|item| **item == StatusItem::OtherTerminal)
            .count(),
        1
    );
}

#[test]
fn tool_tabs_are_fixed_in_order_with_no_close_b15_b17() {
    let dir = sample_folder("side-panels-b15");
    let mut app = app_with(&dir, false);
    let right = right_dock(&app);
    let bottom = bottom_dock(&app);
    assert_eq!(
        app.aux_tabs_in(right),
        [
            AuxTab::Roam,
            AuxTab::LiveThemer,
            AuxTab::Browser,
            AuxTab::Fractalstyler,
            AuxTab::Hungnotes,
            AuxTab::OklchLab
        ]
    );
    assert_eq!(app.aux_tabs_in(bottom), [AuxTab::Problems]);

    app.run_action(Action::ToggleRightPanel);
    let tabs = strip_tabs(&mut app, right);
    let order: Vec<AuxTab> = tabs.iter().map(|&(_, tab)| tab).collect();
    assert_eq!(
        order,
        [
            AuxTab::Roam,
            AuxTab::LiveThemer,
            AuxTab::Browser,
            AuxTab::Fractalstyler,
            AuxTab::Hungnotes,
            AuxTab::OklchLab
        ]
    );
    let closes = (app.hits.terminal.iter())
        .filter(|(_, hit)| matches!(hit, HeaderHit::AuxClose(tab) if App::is_fixed_aux_tab(*tab)))
        .count();
    assert_eq!(closes, 0, "a tool tab has no close button");

    // Closing a tool tab (menu, ⌘W path) keeps the tab in the strip.
    app.close_aux_tab(AuxTab::Hungnotes);
    assert!(app.aux_tabs_in(right).contains(&AuxTab::Hungnotes));
    // The context menu of a tool tab offers only the move.
    app.show_aux_tab(AuxTab::Hungnotes);
    let tabs = strip_tabs(&mut app, right);
    let hung = tabs
        .iter()
        .find(|(_, tab)| *tab == AuxTab::Hungnotes)
        .unwrap()
        .0;
    right_click(&mut app, (hung.x + hung.w / 2.0, hung.y + hung.h / 2.0));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert_eq!(commands, [MenuCommand::MoveAuxTabs(false)]);
    shoot_if_asked(&mut app, "side-panels-tool-tabs");
}

#[test]
fn narrow_strip_shows_icons_only_b19() {
    use crate::view::fixed_tab_icon_only;
    let dir = sample_folder("side-panels-b19");
    let mut app = app_with(&dir, false);
    app.run_action(Action::ToggleRightPanel);
    let right = right_dock(&app);
    // Live Themer is a sixth fixed tab. This check is about the five-tab strip fitting names,
    // so the extra tab sits in the other panel for the measurement.
    app.move_aux_tab(AuxTab::LiveThemer, false);
    app.move_aux_tab(AuxTab::Browser, false);
    // A wide right panel: every tool tab shows its icon and its name.
    app.terminal.width = 900.0;
    app.relayout();
    let wide = strip_tabs(&mut app, right);
    assert_eq!(wide.len(), 4);
    assert!(
        wide.iter().all(|(rect, _)| !fixed_tab_icon_only(rect.w)),
        "wide panel: names show, {wide:?}"
    );
    shoot_if_asked(&mut app, "side-panels-wide");
    // The default width: the shown tab (Agent) keeps its name, the others show icons.
    app.terminal.width = crate::app::terminal::DEFAULT_WIDTH;
    app.relayout();
    let default = strip_tabs(&mut app, right);
    for (rect, tab) in &default {
        if *tab != AuxTab::Roam {
            assert!(fixed_tab_icon_only(rect.w), "default panel: {default:?}");
        }
    }
    shoot_if_asked(&mut app, "side-panels-default");
    // The narrowest right panel that the divider allows: icons only.
    app.terminal.width = 1.0;
    app.relayout();
    let narrow = strip_tabs(&mut app, right);
    assert_eq!(narrow.len(), 4);
    assert!(
        narrow.iter().all(|(rect, _)| fixed_tab_icon_only(rect.w)),
        "narrow panel: every tab shows only its icon, {narrow:?}"
    );
    shoot_if_asked(&mut app, "side-panels-narrow");
}

#[test]
fn moved_tool_tab_stays_and_its_state_stays_b21_b25() {
    let dir = sample_folder("side-panels-b21");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Hungnotes);
    app.tools.hungnotes.body.set_text("keep me");
    app.move_aux_tab(AuxTab::Hungnotes, false);
    let bottom = bottom_dock(&app);
    assert!(app.aux_tabs_in(bottom).contains(&AuxTab::Hungnotes));
    assert_eq!(app.state.tool_docks.get("hungnotes"), Some(&false));
    assert_eq!(app.tools.hungnotes.body.text(), "keep me");

    // A new window reads the saved side.
    let mut again = app_with(&dir, false);
    again.state.tool_docks = app.state.tool_docks.clone();
    again.restore_pinned_tools();
    assert!(
        again
            .aux_tabs_in(again.side_dock(false))
            .contains(&AuxTab::Hungnotes)
    );
    assert!(
        !again
            .aux_tabs_in(again.side_dock(true))
            .contains(&AuxTab::Hungnotes)
    );
}

#[test]
fn panel_stays_open_when_its_last_terminal_closes_b22() {
    // The terminal panel on the right (Agent first), then at the bottom (Problems).
    for (position_right, tool) in [(true, AuxTab::Roam), (false, AuxTab::Problems)] {
        let dir = sample_folder(&format!("side-panels-b22-{position_right}"));
        let mut app = app_with(&dir, false);
        with_position(&mut app, position_right);
        let _term = super::terminal::show_terminal(&mut app, "$ ");
        let dock = app.side_dock(position_right);
        assert_eq!(dock, Dock::Primary);
        assert!(app.terminal.dock(dock).open);
        let id = app.terminal.tabs[0].id;
        app.confirmed_terminal_close(id, true);
        paint(&mut app);
        assert!(!app.terminal.dock_has_tabs(dock));
        assert!(
            app.terminal.dock(dock).open,
            "position_right={position_right}"
        );
        assert_eq!(
            app.shown_aux_tab_in(dock),
            Some(tool),
            "the panel is not blank"
        );
        assert!(
            !matches!(app.focus, Focus::Tool(_)),
            "the focus does not jump into the tool"
        );
    }
}

#[test]
fn closing_a_result_tab_shows_the_terminal_not_a_tool() {
    let dir = search_folder("side-panels-result-close");
    let mut app = app_with(&dir, false);
    let _term = super::terminal::show_terminal(&mut app, "$ ");
    let bottom = app.side_dock(false);
    app.search_dialog.sides = vec![(None, false)];
    app.dock_search_results();
    assert!(app.docked_search_shown());
    app.close_aux_tab(AuxTab::Result(None));
    assert!(app.terminal.dock(bottom).open);
    assert_eq!(
        app.shown_aux_tab_in(bottom),
        None,
        "the terminal shows again"
    );
    assert!(app.terminal.dock_has_tabs(bottom));
}

#[test]
fn a_fixed_tab_that_fills_a_blank_panel_never_takes_the_focus() {
    // Move the shown tool to the other panel: the old panel shows Agent, the focus stays.
    let dir = sample_folder("side-panels-quiet-move");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Hungnotes);
    assert_eq!(app.focus, Focus::Tool(ToolFocus::HungnotesBody));
    app.move_aux_tab(AuxTab::Hungnotes, false);
    assert_eq!(
        app.shown_aux_tab_in(app.side_dock(true)),
        Some(AuxTab::Roam)
    );
    assert!(app.tool_tab_shown(ToolKind::Hungnotes));
    assert_eq!(app.focus, Focus::Tool(ToolFocus::HungnotesBody));

    // Close a result tab in a panel without a terminal: Problems shows, the focus goes to the
    // editor, not into Problems.
    let dir = search_folder("side-panels-quiet-close");
    let mut app = app_with(&dir, false);
    let bottom = app.side_dock(false);
    app.search_dialog.sides = vec![(None, false)];
    app.dock_search_results();
    app.set_focus(Focus::Editor);
    app.close_aux_tab(AuxTab::Result(None));
    assert_eq!(app.shown_aux_tab_in(bottom), Some(AuxTab::Problems));
    assert_eq!(app.focus, Focus::Editor);
}

#[test]
fn right_shortcut_with_nothing_to_show_changes_nothing_b7() {
    let dir = sample_folder("side-panels-b7");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(false);
    for tab in [
        AuxTab::Roam,
        AuxTab::LiveThemer,
        AuxTab::Browser,
        AuxTab::Fractalstyler,
        AuxTab::Hungnotes,
        AuxTab::OklchLab,
    ] {
        app.move_aux_tab(tab, false);
    }
    let right = app.side_dock(true);
    let bottom = app.side_dock(false);
    app.run_action(Action::ToggleBottomPanel);
    app.run_action(Action::MaximizeTerminal);
    let maximized = app.terminal.dock(bottom).maximized;
    app.run_action(Action::ToggleRightPanel);
    assert!(!app.terminal.dock(right).open);
    assert_eq!(
        app.terminal.dock(bottom).maximized,
        maximized,
        "B7: nothing changes"
    );
    // With the terminal module on, ⌘⌥B opens the right panel with a new terminal.
    app.config.terminal_enabled = Some(true);
    app.run_action(Action::ToggleRightPanel);
    assert!(app.terminal.dock(right).open);
    assert!(app.terminal.dock_has_tabs(right));
}

#[test]
fn tool_command_shows_hidden_panel_b23() {
    let dir = sample_folder("side-panels-b23");
    let mut app = app_with(&dir, false);
    let right = right_dock(&app);
    app.run_action(Action::ToggleOklchLab);
    assert!(app.terminal.dock(right).open);
    assert!(app.tool_tab_shown(ToolKind::OklchLab));
    // The command again hides the panel; the tab stays.
    app.run_action(Action::ToggleOklchLab);
    assert!(!app.terminal.dock(right).open);
    assert!(app.aux_tabs_in(right).contains(&AuxTab::OklchLab));
}

#[test]
fn fractalstyler_folder_and_pins_survive_a_restart_b26_b31() {
    let dir = sample_folder("side-panels-b26");
    let styles = sample_folder("side-panels-b26-styles");
    std::fs::write(styles.join("_00_tokens.sass"), "$a: 1\n").unwrap();
    std::fs::write(styles.join("_09_extra.sass"), "$b: 2\n").unwrap();

    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Fractalstyler);
    // The folder picker's answer, as the native dialog gives it.
    app.on_picked(crate::app::Pick::FractalstylerFolder, Some(styles.clone()));
    assert_eq!(
        app.state.fractalstyler_dir.as_deref(),
        Some(styles.as_path())
    );
    // The pin button of the open file, pressed as the user does.
    app.tools.fractalstyler.load_file("_09_extra.sass", None);
    app.press_tool_hit(crate::app::tools::ToolHit::FractalTogglePin, 0.0, 0.0, 1);
    let saved_pins = app.tools.fractalstyler.pinned.clone();
    assert!(saved_pins.contains(&"_09_extra.sass".to_owned()));

    // A restart: a new window with the state that the old one saved.
    let state = winc_config::State::parse(&app.state.to_json());
    let mut again = app_with(&dir, false);
    again.state = state;
    again.show_tool_tab(ToolKind::Fractalstyler);
    assert_eq!(
        again.tools.fractalstyler.styles_dir.as_deref(),
        Some(styles.as_path())
    );
    assert_eq!(again.tools.fractalstyler.pinned, saved_pins);

    // The saved folder is gone: the project's own folder is used, and the saved path stays (B29).
    let project_styles = dir.join("src/lib/styles");
    std::fs::create_dir_all(&project_styles).unwrap();
    std::fs::remove_dir_all(&styles).unwrap();
    let state = winc_config::State::parse(&app.state.to_json());
    let mut gone = app_with(&dir, false);
    gone.state = state;
    gone.show_tool_tab(ToolKind::Fractalstyler);
    assert_eq!(
        gone.tools.fractalstyler.styles_dir.as_deref(),
        Some(project_styles.as_path())
    );
    assert_eq!(
        gone.tools.fractalstyler.override_dir.as_deref(),
        Some(styles.as_path())
    );
    assert_eq!(
        gone.state.fractalstyler_dir.as_deref(),
        Some(styles.as_path())
    );
}

/// A terminal tab drops onto a panel that is showing a tool tab, and that terminal becomes
/// the shown tab. Problems stays in the strip and can move back, like any other tool tab.
#[test]
fn terminal_tab_drops_onto_a_panel_showing_a_tool() {
    let dir = sample_folder("side-panels-terminal-drop");
    let mut app = app_with(&dir, false);
    with_position(&mut app, true);
    app.show_tool_tab(ToolKind::Problems);
    super::terminal::show_terminal(&mut app, "");
    let bottom = bottom_dock(&app);
    let right = right_dock(&app);
    assert_ne!(bottom, right);
    if app.terminal.group_dock(app.terminal.group_at) != right {
        app.move_terminal_to_other_dock();
    }
    paint(&mut app);
    assert_eq!(app.terminal.group_dock(app.terminal.group_at), right);
    assert_eq!(app.shown_aux_tab_in(bottom), Some(AuxTab::Problems));
    let card = app.terminal_dock_card(bottom);
    let point = (card.x + card.w / 2.0, card.y + card.h / 2.0);
    let (drop, _) = app
        .terminal_panel_drop_at(point, Some(app.terminal.group_at))
        .expect("a terminal tab must drop onto the panel that shows Problems");
    let id = app.terminal.tab().expect("terminal tab").id;
    app.move_terminal_tab(id, drop);
    assert_eq!(app.terminal.group_dock(app.terminal.group_at), bottom);
    assert_eq!(app.shown_aux_tab_in(bottom), None);
    assert!(app.aux_tabs_in(bottom).contains(&AuxTab::Problems));
    app.move_aux_tab(AuxTab::Problems, true);
    assert!(app.aux_tab_right(AuxTab::Problems));
    app.move_aux_tab(AuxTab::Problems, false);
    assert!(!app.aux_tab_right(AuxTab::Problems));
}

/// Repro (owner live check): wheel over a tool in the right dock must scroll it, as in the
/// bottom dock.
#[test]
fn wheel_scrolls_a_tool_in_the_right_dock() {
    use winit::event::{MouseScrollDelta, TouchPhase};

    let dir = sample_folder("side-panels-scroll-right");
    let mut app = app_with(&dir, false);
    // The bottom panel open is the condition that used to steal the wheel (the fallback
    // header threshold came from the bottom card, so most of the right dock counted as
    // the tab strip).
    app.show_tool_tab(ToolKind::Problems);
    app.show_tool_tab(ToolKind::Hungnotes);
    app.tools.hungnotes.body.set_text(&(0..80).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"));
    paint(&mut app);
    let rect = app
        .tool_content_rect(ToolKind::Hungnotes)
        .expect("hungnotes content rect in the right dock");
    let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_move(x, y);
    let target = app.scroll_target_at(x, y);
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, 600.0)),
        TouchPhase::Moved,
    );
    paint(&mut app);
    assert!(
        app.tools.hungnotes.body.view.scroll > 0.0,
        "wheel at ({x},{y}) target={target:?} rect={rect:?} did not scroll the notes"
    );
}

/// A Notes group label offers Add, never Create in the group.
#[test]
fn notes_group_right_click_offers_add_not_create() {
    use crate::app::workspace::notes::NotesRow;

    let dir = sample_folder("notes-group-menu");
    let mut app = app_with(&dir, false);
    app.panels.sidebar.view = crate::layout::SidebarView::Notes;
    app.notes.rows = vec![NotesRow::Group("Notes")];
    app.notes.scanned = true;
    paint(&mut app);
    let rect = app.hits.notes[0].0;
    right_click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    let menu = app.overlays.context_menu.as_ref().expect("group menu opens");
    assert!(matches!(&menu.target, crate::app::input::context_menu::MenuTarget::NotesGroup(label) if label == "Notes"));
    let commands: Vec<MenuCommand> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert!(commands.contains(&MenuCommand::NotesAddFile), "{commands:?}");
    assert!(commands.contains(&MenuCommand::NotesAddFolder), "{commands:?}");
    assert!(commands.contains(&MenuCommand::NotesNewNote), "{commands:?}");
    assert!(!commands.contains(&MenuCommand::NewFile), "{commands:?}");
    assert!(!commands.contains(&MenuCommand::NewFolder), "{commands:?}");
}

/// Adding a folder makes it applicable: its marker file appears.
#[test]
fn adding_a_notes_folder_writes_its_marker() {
    let dir = sample_folder("notes-add-folder");
    let sub = dir.join("branch");
    std::fs::create_dir_all(&sub).unwrap();
    let mut app = app_with(&dir, false);
    app.add_existing_note_folder(&sub);
    let marker = sub.join(".fdesign-md.yaml");
    assert!(marker.is_file(), "marker written");
    let text = std::fs::read_to_string(&marker).unwrap();
    assert!(text.contains("files: true"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Browser tab shows, and Go loads the typed address.
#[test]
fn browser_tab_loads_the_typed_address() {
    let dir = sample_folder("browser-tool");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Browser);
    paint(&mut app);
    assert!(app.tool_tab_shown(ToolKind::Browser));
    assert!(app.hits.tools.iter().any(|(_, h)| *h == ToolHit::BrowserGo));
    app.tools.browser.url_field.set_text("localhost:3000");
    app.browser_navigate();
    assert_eq!(app.tools.browser.current_url, "http://localhost:3000");
}

/// Collapsing a group hides everything under it; the filter keeps only matches
/// and their ancestors.
#[test]
fn notes_groups_collapse_and_filter() {
    use crate::app::workspace::notes::NotesRow;

    let dir = sample_folder("notes-collapse");
    let mut app = app_with(&dir, false);
    let folder = dir.join("branch");
    app.notes.model = vec![
        NotesRow::Group("Fdesign"),
        NotesRow::Folder { title: "FDesign".into(), path: folder.clone(), depth: 1 },
        NotesRow::File { name: "keep.md".into(), path: folder.join("keep.md"), depth: 2 },
        NotesRow::File { name: "skip.md".into(), path: folder.join("skip.md"), depth: 2 },
    ];
    // Tree default: the group opens, its folder stays shut until clicked.
    app.notes.collapsed.clear();
    app.notes.rebuild_visible();
    assert_eq!(app.notes.rows.len(), 2, "group rows only: {:?}", app.notes.rows);
    app.toggle_notes_row(1);
    assert_eq!(app.notes.rows.len(), 4, "folder expanded shows its files");
    app.toggle_notes_row(0);
    assert_eq!(app.notes.rows.len(), 1, "collapsed group shows only its header");
    app.toggle_notes_row(0);
    assert_eq!(app.notes.rows.len(), 4);
    app.set_sidebar(true);
    app.panels.sidebar.view = crate::layout::SidebarView::Notes;
    shoot_if_asked(&mut app, "notes-tree");
    app.notes.filter.set_text("keep");
    app.notes.rebuild_visible();
    let names: Vec<&str> = app.notes.rows.iter().map(|r| match r {
        NotesRow::Group(g) => *g,
        NotesRow::Folder { title, .. } => title.as_str(),
        NotesRow::File { name, .. } => name.as_str(),
    }).collect();
    assert_eq!(names, ["Fdesign", "FDesign", "keep.md"], "{names:?}");
}

/// Typing (or pasting) a color into the picker value field applies it live.
#[test]
fn picker_value_field_applies_typed_color() {
    use cpui_render::Color;

    let dir = sample_folder("picker-value");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::LiveThemer);
    app.tools.livethemer.live = true;
    app.live_themer_sync();
    let row = app.tools.livethemer.rows[0];
    app.open_theme_color_picker(row.id, Color::hex(0x112233), cpui_render::Rect::new(0.0, 0.0, 10.0, 10.0));
    {
        let picker = app.overlays.color_picker.as_mut().unwrap();
        picker.value_field.set_text("#FF0000");
    }
    app.apply_picker_value_text();
    let tokens = app.tools.livethemer.working.expect("working tokens");
    assert_eq!(row.id.get(&tokens), Color::hex(0xFF0000));
    let picker = app.overlays.color_picker.as_ref().unwrap();
    assert_eq!(picker.rgba(), [255, 0, 0, 255]);
}

/// Right-clicking empty panel-header space offers Open Terminal for that panel,
/// and running it adds a terminal tab there.
#[test]
fn panel_header_menu_opens_a_terminal_in_that_panel() {
    let dir = sample_folder("panel-header-terminal");
    let mut app = app_with(&dir, false);
    app.config.terminal_enabled = Some(true);
    app.show_tool_tab(ToolKind::Problems);
    paint(&mut app);
    let bottom = app.side_dock(false);
    let card = app.terminal_dock_card(bottom);
    assert!(card.w > 0.0);
    let before = app.terminal.want.len();
    right_click(&mut app, (card.right() - 24.0, card.y + 10.0));
    let menu = app.overlays.context_menu.as_ref().expect("header menu opens");
    assert!(matches!(&menu.target, crate::app::input::context_menu::MenuTarget::PanelHeader(d) if *d == bottom));
    let commands: Vec<crate::app::input::context_menu::MenuCommand> =
        menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert!(commands.contains(&crate::app::input::context_menu::MenuCommand::OpenTerminalInPanel), "{commands:?}");
    app.run_menu_command(crate::app::input::context_menu::MenuCommand::OpenTerminalInPanel);
    assert_eq!(app.terminal.want.len(), before + 1, "a terminal tab was requested");
    assert_eq!(app.terminal.group_dock(app.terminal.group_at), bottom);
}

/// The project-name menu offers Open in Terminal.
#[test]
fn project_menu_offers_open_in_terminal() {
    let dir = sample_folder("project-menu-terminal");
    let mut app = app_with(&dir, false);
    app.open_context_menu(crate::app::input::context_menu::MenuTarget::Project, (10.0, 10.0));
    let commands: Vec<crate::app::input::context_menu::MenuCommand> =
        menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert!(commands.contains(&crate::app::input::context_menu::MenuCommand::OpenInTerminal), "{commands:?}");
}

/// The Roam tab replaces Agent: its switcher lists Pis and a row click selects one.
#[test]
fn roam_switcher_selects_a_pi() {
    use crate::app::tools::roam::PiInfo;

    let dir = sample_folder("roam-switcher");
    let mut app = app_with(&dir, false);
    app.show_tool_tab(ToolKind::Roam);
    app.tools.roam.pis = vec![
        PiInfo { name: "default".into(), state: "running".into(), port: Some(8799) },
        PiInfo { name: "dev".into(), state: "stopped".into(), port: None },
    ];
    paint(&mut app);
    let switcher = *app.hits.tools.iter().find(|(_, h)| *h == ToolHit::RoamSwitcher).map(|(r, _)| r).expect("switcher hit");
    click(&mut app, (switcher.x + switcher.w / 2.0, switcher.y + switcher.h / 2.0));
    assert!(app.tools.roam.picker_open);
    paint(&mut app);
    let row = *app.hits.tools.iter().find(|(_, h)| *h == ToolHit::RoamPi(1)).map(|(r, _)| r).expect("pi row hit");
    click(&mut app, (row.x + row.w / 2.0, row.y + row.h / 2.0));
    assert_eq!(app.tools.roam.selected.as_deref(), Some("dev"));
    assert!(!app.tools.roam.picker_open);
}
