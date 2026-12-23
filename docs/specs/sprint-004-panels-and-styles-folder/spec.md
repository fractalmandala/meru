---
title: Panel shortcuts, tool tabs in the panels, and a saved styles folder
type: spec
sprint: "004"
backlog: E-03, E-04, E-05
status: approved
created: 2026-12-24
updated: 2026-12-24
---

# Panel shortcuts, tool tabs in the panels, and a saved styles folder

## Product

### Summary

This sprint has three parts. Part A gives each side of the window its own shortcut: ⌘B for the left sidebar, ⌘⌥B for the right panel, and ⌘J for the bottom panel. Part B moves the built-in tools (OKLCH Lab, Hungnotes, Fractalstyler, Agent, Problems) out of the status bar and makes them fixed tabs in the panels. Part C makes Meru remember the styles folder of the Fractalstyler tool after a restart.

### Terms

- Left sidebar: the file tree area on the left of the editor.
- Right panel: the dock on the right of the editor. It can hold tool tabs, terminals, the outline, and result tabs.
- Bottom panel: the dock under the editor. It can hold the same kinds of tabs as the right panel.
- Tool: one of the five built-in tools: OKLCH Lab, Hungnotes, Fractalstyler, Agent, and Problems.
- Tool tab: the tab of a tool in the tab strip of a panel.

### Behavior

#### Part A: one shortcut for each side (E-03)

1. ⌘B shows or hides the left sidebar. This is the current behavior, and it must not change.
2. ⌘⌥B shows or hides the right panel. The command acts on the right panel, whatever the panel holds: tool tabs, terminals, the outline, result tabs, or a mix.
3. ⌘J shows or hides the bottom panel. The command acts on the bottom panel, whatever the panel holds.
4. B2 and B3 act on a side, not on the "default terminal panel". The `terminal.position` setting does not change which panel ⌘⌥B or ⌘J opens.
5. If the right panel is hidden, ⌘⌥B shows it with the tab that it showed last. If the panel never showed a tab in this window, it shows the Agent tab.
6. If the bottom panel is hidden and showed no tab before (no terminal, and no tool tab was shown), ⌘J shows it and starts a terminal in it. The Problems tab is always in the bottom panel (B15), so "holds no tab" is the wrong test here.
7. If the right panel holds no tab (the user moved every tool tab to the bottom panel), ⌘⌥B opens it with a new terminal. If the terminal module is off, the panel has nothing to show, and ⌘⌥B does nothing. Meru never shows an empty panel.
8. When a panel hides and the keyboard focus is inside it, the focus goes back to the editor. When a panel shows, the focus goes to the tab that it shows.
9. ⌘⌥B and ⌘J work from every place: the editor, the file tree, a terminal, a tool, Design mode, and a Markdown file.
10. The Command Palette lists "View: Toggle Right Panel" and "View: Toggle Bottom Panel", with the shortcuts beside them. The View menu lists the same two commands.
11. In the VS Code key preset, no other command uses ⌘⌥B or ⌘J. The Markdown math block command uses ⌘⌥B today. It gets a different free shortcut, and the shortcut list shows it.
12. The commands "Terminal: Toggle Panel" and the command for the other terminal panel stay in the Command Palette, without a default shortcut. A user shortcut in `config.json` still works for them.
13. The status bar buttons for the two panels stay. The button for the other panel shows or hides its panel as ⌘⌥B or ⌘J does, and its tooltip shows that shortcut. The terminal button keeps its current behavior: it opens a terminal. Its command, "Terminal: Toggle Panel", has no default shortcut now (B12).

**Decision (2026-12-24):** The user's `config.json` bound `toggleTerminalPanel` to `alt+cmd+b`. A user binding wins over the preset. With the user's approval, the binding was removed from `config.json`. The copy is at `/tmp/meru-config.json.bak`.

#### Part B: tools as tabs in the panels (E-04)

14. The status bar does not show the five tool buttons (Agent, Problems, Fractalstyler, Hungnotes, OKLCH Lab). The problem count in the status bar stays, and a click on it still shows the Problems tab.
15. Each tool has a fixed tab in one panel. By default, OKLCH Lab, Hungnotes, Fractalstyler, and Agent are in the right panel, and Problems is in the bottom panel.
16. A tool tab is always in its panel's tab strip. It has no close button. A tool does not start (for example, the Agent tab does not start pi) until its tab shows for the first time.
17. In the tab strip, tool tabs come first, in this order: Agent, Fractalstyler, Hungnotes, OKLCH Lab, Problems. Outline and result tabs come next. Terminal tabs come last.
18. A tool tab shows the tool's icon and its name. The icons are the icons that the status bar uses today.
19. If the tab strip is too narrow for all the names, only the shown tool tab keeps its name, and the other tool tabs show only their icons. If the strip is too narrow for that too, all tool tabs show only their icons. The tooltip of an icon-only tab gives the name. Terminal tabs keep their current narrowing rules.
20. A click on a tool tab shows that tool in the panel. The keyboard focus goes into the tool.
21. The user can drag a tool tab to the other panel. The tab then stays in that panel. After a restart, the tab is in the panel where the user put it. This uses the existing drag of panel tabs and the saved `toolDocks` state.
22. A panel that holds only tool tabs is never closed by Meru on its own. Only the user hides it, with the shortcut, the status bar button, or the hide button in the panel header. When the last terminal of a panel closes, the panel stays open and shows its first tool tab (Agent on the right, Problems at the bottom). The focus does not move into the tool.
22a. When the user closes an outline or result tab, the panel shows its last other outline or result tab. If none is left, the panel shows its terminal. Only a panel without a terminal shows a tool tab then.
23. The Command Palette commands that open each tool stay. Each command shows its panel if the panel is hidden, and shows the tool's tab.
24. Design mode and Code mode show the same panels with the same tabs.
25. The tool state (chat transcript, notes text, OKLCH values, open style file) does not change when the user switches tabs, hides a panel, or moves a tab to the other panel.

**Decision (2026-12-24):** The user approved B15. Problems is a fixed tab in the bottom panel.

#### Part C: the styles folder of Fractalstyler is saved (E-05)

26. When the user picks a styles folder in the Fractalstyler tab, Meru saves the folder in its state file (`~/Library/Application Support/meru/state.json`).
27. After a restart of Meru, or after the start of a new build, the Fractalstyler tab opens the saved folder. The user does not pick it again.
28. The saved folder applies in every project, as the picked folder does today in one run.
29. If the saved folder does not exist at the start, Meru uses the folder that it finds in the project (the current search order: `src/lib/styles`, then the Fractalstyler package folders, then `src/styles`, then `styles`). The tab then shows the folder picker as today. Meru keeps the saved path, so the folder comes back when it exists again.
30. The pinned style files of the Fractalstyler tab are also saved, and they come back after a restart.
31. When the user picks a different folder, the new folder replaces the saved one.

## Technicals

### Context

Commit `9de8ead`. All paths are under `crates/winc-app/src` unless the path says otherwise.

- Panels: `app/terminal/docks.rs` has two docks, `Dock::Primary` and `Dock::Other`. `terminal.position` puts `Primary` at the bottom or on the right, and `Other` on the opposite side (`dock_right`, line 167). `click_terminal_button` (line 322) toggles `Primary`. `toggle_other_terminal_dock` (line 334) toggles `Other`, and it does nothing when `Other` is empty.
- Shortcuts: `keymap/presets.rs`. In `VSCODE`, `ToggleTerminalPanel` is `cmd+j` (line 986) and `ToggleOtherTerminalPanel` is `alt+cmd+b` (line 990). In `COMMON`, `MarkdownMathBlock` is also `alt+cmd+b` (line 261). `ToggleSidebar` is `cmd+b` (line 938). `action_available` (`app/input/actions.rs`, line 928) disables `ToggleOtherTerminalPanel` when the other dock is empty.
- Tool tabs: `app/tools/mod.rs`. `ToolDock` has `open`, `in_panel`, `right`, and `pinned`. `aux_tabs_in` (`app/workspace/aux_tabs.rs`, line 90) lists only open tools. `close_tool_tab` and `after_aux_tab_closed` collapse a dock that becomes empty. `move_aux_tab` (line 259) moves a tab to the other side, and `state.tool_docks` saves the side.
- Tab strip: `view/terminal/tabs.rs`, `draw_search_tab`. Panel tabs get at most 40 percent of the strip when the panel also has terminals. A tab is never narrower than `TAB_SQUEEZED`.
- Status bar: `view/status.rs`, `draw_tool_toggles` (line 1091) draws the five tool buttons.
- Fractalstyler: `app/tools/fractalstyler.rs`. `override_dir` (line 56) and `pinned` live only in memory. `set_styles_dir` (line 262) sets the folder from the folder picker (`Pick::FractalstylerFolder` in `app/workspace/files/pick.rs`).
- State file: `crates/winc-config/src/state.rs` reads and writes `pinnedTools` and `toolDocks` (lines 651 to 926).

### Proposed changes

Part A:

1. Add two actions, `ToggleRightPanel` and `ToggleBottomPanel`, in `keymap/action.rs`, with titles, English names, groups, the list, and i18n strings, as for the other actions.
2. Add `App::toggle_side_panel(right: bool)` in `app/terminal/docks.rs`. It finds the dock with `dock_right(dock) == right`. If that dock is open, it hides it. If the dock is hidden, it opens it: the last shown tab, else the Agent tab on the right, else a new terminal at the bottom. It reuses `set_dock_open`, `reveal_aux_panel`, `show_aux_tab`, and `open_terminal_panel`.
3. In `VSCODE`, bind `ToggleBottomPanel` to `cmd+j` and `ToggleRightPanel` to `alt+cmd+b`. Remove the default keys of `ToggleTerminalPanel` and `ToggleOtherTerminalPanel`. Give `MarkdownMathBlock` a free key in `COMMON`. Do the same for `IDEA` and `VSCODE_LINUX` where the keys clash, and keep the Linux keys in the `ctrl` form.
4. `action_available` returns true for the two new actions at all times.
5. Add the two commands to the View menu (`app/lifecycle/command_menus.rs`) and to the status bar tooltips.

Part B:

6. Tool tabs are always open. `aux_tabs_in` lists every tool, not only open tools. The `open` field and the close path for tools go away, or `open` stays true. `close_tool_tab` is no longer reachable from the tab strip.
7. `draw_search_tab` draws a tool tab with its icon before the name, and draws only the icon when the space for each tab is less than the width of the name. It draws no close button for a tool tab. The hit for an icon-only tab gives a tooltip with the name.
8. Sort the tool tabs in the order of B17. The `pinned` flag and `pinnedTools` stay for outline and result tabs, and tools ignore them.
9. `collapse_empty_docks` and `leave_dock` count tool tabs as content, so a panel with only tool tabs does not close on its own.
10. Remove `draw_tool_toggles` from the status bar, and the `StatusItem` entries that only it uses.
11. Keep the last shown tab of each dock in memory, so B5 can show it again.

Part C:

12. Add `fractalstyler_dir: Option<String>` and `fractalstyler_pinned: Vec<String>` to the state in `winc-config/src/state.rs`, as `fractalstylerDir` and `fractalstylerPinned` in JSON, with read and write and a round-trip test.
13. On start, set `tools.fractalstyler.override_dir` and `pinned` from the state. In `ensure_initialized`, use `override_dir` only when it is a folder, else use `discover_styles_dir`, and keep `override_dir` as it is.
14. After `set_styles_dir` and `toggle_pin`, write the state with `update_state`.

### Risks and mitigations

- A user binding in `config.json` wins over a preset key. The owner's `config.json` binds `toggleTerminalPanel` to `alt+cmd+b`. The live check removes that line, after a backup (see the open question in Part A).
- Five tool tabs and terminals in a narrow right panel can crowd the strip. B19 (icon-only tabs) covers this. The live check uses the narrowest right panel that the divider allows.
- Snapshot tests in `app/snapshot` draw the status bar and the panels. They change on purpose. The report must list each changed snapshot and the reason.

### Testing and validation

No test uses mocks. The tests use the real app state through the existing test harness in `app/snapshot` and `app/terminal`.

| Behavior | Check |
| --- | --- |
| B1 to B9 | Unit tests in `app/terminal`: `toggle_side_panel` with `terminal.position` set to `bottom` and then to `right`. Each test checks which dock opens, the shown tab, and the focus. One test covers an empty bottom panel (B6), and one covers the focus return (B8). |
| B10 to B12 | A keymap test in `keymap/tests.rs`: in `VSCODE` on macOS, `cmd+j` gives `ToggleBottomPanel`, `alt+cmd+b` gives `ToggleRightPanel` in the editor, terminal, and Markdown contexts, and no other action has these keys. |
| B14 to B19 | Snapshot tests: the status bar has no tool buttons, the right panel strip shows the four tools in order with icons, and a narrow strip shows icons only. |
| B21, B25 | A test moves the Agent tab to the bottom panel, saves the state, loads it again, and checks the side. The chat state stays the same. |
| B22 | A test closes the last terminal in a panel with only tool tabs, and checks that the panel stays open. |
| B26 to B31 | A state round-trip test in `winc-config`, and a test in `app/tools/fractalstyler.rs` with a real temporary folder: save, restart the state, open the folder, then delete the folder and check the fallback (B29). |
| All | `nice -n 10 cargo test -j 2 -p winc-app --lib`, `-p winc-config`, and clippy on both crates. The rustfmt count rule of the program applies. |

Live check L1, in the real Meru window, with the owner's real configuration:

1. Remove the `toggleTerminalPanel` line from `config.json`, after a copy to `/tmp`.
2. Start the build from `/tmp/meru-live` (`meru` and `winc-pty`) on `apps/fracta`.
3. The status bar shows no tool buttons. The right panel shows the Agent, Fractalstyler, Hungnotes, and OKLCH Lab tabs with icons, and no close buttons.
4. Press ⌘⌥B two times: the right panel hides and shows again with the same tab. Press ⌘J two times: the bottom panel shows (with Problems and a terminal) and hides. Press ⌘B: the left sidebar hides.
5. Open a terminal in the right panel. ⌘⌥B hides and shows the panel with the terminal and the tool tabs.
6. Drag the right panel divider to make the panel narrow. The tool tabs show icons only, and the tooltip gives each name.
7. Drag the Hungnotes tab to the bottom panel. Quit Meru and start it again. Hungnotes is in the bottom panel.
8. In the Fractalstyler tab, pick a styles folder. Quit Meru and start it again. The tab opens the same folder.
9. Open a Markdown file and press ⌘⌥B. The right panel toggles, and no math block is added.

### Parallelization

The three parts touch different files, except for `app/tools/mod.rs`, which Parts B and C both change. One implementation agent does A, then B, then C, in that order. This follows the grouped-sprint rule of the program.

### Follow-ups

- A command to reorder the tool tabs by drag inside one panel.
- A setting to hide a tool that the user never uses.
