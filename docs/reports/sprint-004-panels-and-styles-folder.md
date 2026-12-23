---
title: Panel shortcuts, tool tabs in the panels, and a saved styles folder
type: report
sprint: "004"
backlog: E-03, E-04, E-05
status: verified
created: 2026-12-24
updated: 2026-12-24
---

# Panel shortcuts, tool tabs in the panels, and a saved styles folder

This report records the implementation of the spec at `docs/specs/sprint-004-panels-and-styles-folder/spec.md`. The orchestrator (the svelter agent) did the work by hand, in the order of the program: implement, test, verify, close, live check. The workflow tool of the earlier sprints is not available in this session. A separate subagent did the verification.

Work started at commit `607a0bf`. The `target` folder was 1.1 GB at the start.

## Setup

The user approved the spec with two decisions on 2026-12-24:

1. Problems is a fixed tab in the bottom panel (B15).
2. The binding `"toggleTerminalPanel": ["alt+cmd+b"]` goes out of the user's `~/Library/Application Support/meru/config.json`. A user binding wins over the preset, so ⌘⌥B kept its old meaning. The orchestrator removed only the `shortcuts` entry from the `keyboard` section. The copy of the old file is at `/tmp/meru-config.json.bak`.

## Part A: one shortcut for each side (E-03)

### Files changed

- `keymap/action.rs`, `action/list.rs`, `action/title.rs`, `action/english.rs`, `action/group.rs`: the new actions `ToggleRightPanel` and `ToggleBottomPanel`, in the View group. They are not in the terminal module, so they work when the terminal module is off.
- `winc-i18n/locales/*/commands.ftl`: the titles "View: Toggle Right Panel" and "View: Toggle Bottom Panel" in three languages.
- `keymap/presets.rs`: in `VSCODE`, `cmd+j` goes to `ToggleBottomPanel` and `alt+cmd+b` to `ToggleRightPanel`. `ToggleTerminalPanel` and `ToggleOtherTerminalPanel` have no default key now. `MarkdownMathBlock` moves from `alt+cmd+b` to `ctrl+cmd+m` (B11).
- `keymap/import/ids.rs`: the VS Code commands `workbench.action.togglePanel` and `workbench.action.toggleAuxiliaryBar` import as the two new actions.
- `app/terminal/docks.rs`: `toggle_side_panel` and `show_side_panel`. The side, not `Dock::Primary`, decides the panel (B4).
- `app/terminal/shortcuts.rs`: the two actions work in a terminal, also with "terminal application first".
- `app/input/actions.rs`, `app/lifecycle/command_menus.rs`: the commands run, and the View menu lists them (B10).
- `app/status/status_bar.rs`, `view/workspace/panel.rs`, `view/workspace/panel/terminal_tips.rs`: the status bar button of the other panel and the hide button of a panel header show the side shortcut in the tooltip (B13).

### How a hidden panel comes back (B5, B6)

A tool, the outline, or a result tab keeps its "shown" mark while its panel is hidden. When the panel opens again, that tab shows, and the focus goes into it. When no such mark exists, a panel with terminals shows its terminal. When the panel has neither, the right panel shows the Agent tab and the bottom panel starts a terminal.

## Part B: tool tabs in the panels (E-04)

### Files changed

- `app/tools/mod.rs`: `ToolKind::TAB_ORDER` (Agent, Fractalstyler, Hungnotes, OKLCH Lab, Problems). A `ToolDock` starts with `open: true`. `is_fixed_aux_tab` names the tool tabs. A tool tab cannot be pinned, and the `ToolDock.pinned` field and `close_tool_tab` are gone. `restore_pinned_tools` restores only the side of each tool, and it removes an old `pinnedTools` list from the state. The tool commands hide the panel when the tool shows, and show the tool when it does not (B23).
- `app/workspace/aux_tabs.rs`: `aux_tabs_in` lists the tool tabs first, in `TAB_ORDER`. `close_aux_tab` does nothing for a tool tab. `after_aux_tab_closed` shows the last other outline or result tab, else the terminal. Only a panel without a terminal shows a tool tab then, and the focus does not move into it (B22a).
- `app/input/context_menu/present.rs`: the menu of a tool tab has only the move to the other panel.
- `app/terminal/area.rs`: `select_fixed_tab_if_blank`. It marks a tool tab as shown without a move of the focus. If the last terminal of an open panel closes, the panel shows a tool tab and does not close (B22). The focus does not move.
- `view/terminal/tabs.rs`: a tool tab has the icon of its tool before its name and no close button. If all names do not fit, only the shown tool keeps its name. If that does not fit, every tool tab shows only its icon (B19).
- `view/status.rs`, `app/status/status_bar.rs`, `app/hover.rs`, `view/workspace/panel.rs`: the five tool buttons and their `StatusItem` variants are gone. The problem count stays, and a click on it shows the Problems tab (B14).

### Spec changes

B7, B22, and the new B22a changed after the first verification round. See "Verification record (round 1)".

B19 changed during the work. With the default width of the right panel (480 pixels), the four names do not fit next to the header buttons. The first version showed only icons for all tabs at that width, and then no tab had a name. The new rule keeps the name of the shown tool. B6 and B13 also got clearer words. The spec has the new text.

## Part C: the saved styles folder (E-05)

### Files changed

- `winc-config/src/state.rs`: `fractalstyler_dir` (`fractalstylerDir`) and `fractalstyler_pinned` (`fractalstylerPinned`). `fractalstyler_pinned` is an `Option`, so "the user unpinned every file" and "the user never changed the pins" are different.
- `app/tools/fractalstyler.rs`: `load_saved_fractalstyler` reads the state once, before the tool starts. `set_fractalstyler_dir` and `save_fractalstyler_pins` write the state. If the saved folder is gone, the tool uses the folder of the project and keeps the saved path (B29).
- `app/tools/mod.rs`, `app/workspace/files/pick.rs`: the tool start and the folder picker use the new functions.

## Tests

- `app/snapshot/side_panels.rs` (new, 15 tests): B2 to B9 with both values of `terminal.position`, B7 with the terminal module off and on, B14, B15 to B17 with the context menu, B19 at three widths with pictures, B21 and B25, B22 (the last terminal closes, in the right and in the bottom panel), B22a (a closed result tab, and the focus), B23, and B26 to B31 through the folder picker answer (`on_picked`) and the pin button (`press_tool_hit`), with real folders and a state that goes through JSON.
- `keymap/tests.rs`: B10 to B12. The VS Code keys `cmd+j` and `alt+cmd+b` belong only to the two panel actions, and the math block key is `ctrl+cmd+m`.
- `winc-config/src/state/tests.rs`: `fractalstyler_folder_roundtrip_and_omit_empty`.
- Changed on purpose: `snapshot/chat.rs` (`chat_tool_toggles_from_action_status_and_tab`, `chat_close_keeps_state`) and `snapshot/problems.rs` (BF-003). They checked the removed status bar buttons, and that a close removes a tool tab.

## Checks

The orchestrator ran these checks after the fix round, on the final code:

| Check | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 651 passed, 1 failed (`chat_model_chip_scroll`, see below), 14 ignored |
| `nice -n 10 cargo test -j 2 -p winc-config` | 71 passed, 0 failed |
| `nice -n 10 cargo clippy -j 2 -p winc-app -p winc-config --all-targets -- -D warnings` | No warnings |
| Format counts (`rustfmt --edition 2024 --check`, stdin) | No changed file has more `Diff in` lines than at `607a0bf`. The new file has 0. |
| `nice -n 10 cargo build -j 2 -p winc -p winc-pty` | The live-check copy is in `/tmp/meru-live` (`meru` and `winc-pty`). |

`chat_model_chip_scroll` starts the real `pi` and asserts that pi reports models of at least two providers. It passed in three full runs of this sprint and failed in others: then pi reported only the `anthropic` models, after 0.8 seconds. The sprint does not change the chat code (`git diff 607a0bf -- crates/winc-app/src/app/tools/chat.rs crates/winc-app/src/view/tools crates/pi_chat_core` is empty). The test depends on how fast pi loads the models of the other providers. It is in the parking lot of the backlog.

## Visual check

The snapshot tests draw the real window off screen (`WINC_SNAPSHOT_DIR`). The orchestrator and the verifier looked at the pictures:

- Wide right panel: the Agent, Fractalstyler, Hungnotes, and OKLCH Lab tabs show icons and names, with no close buttons.
- Default width (480 pixels): Agent shows its icon and name, and the other three show their icons.
- Narrowest width (280 pixels): four icons. The Agent icon is in the accent color.
- Status bar: the bell, one panel switch, and the settings gear. There are no tool buttons.

## Verification record (round 1)

A separate subagent verified the work. It ran all checks fresh: 649 passed in `winc-app`, 71 in `winc-config`, and clippy was clean. Its red-green checks of the Fractalstyler test went red and green as expected. It found these problems:

1. The B22 test did not guard the fix: it never closed a terminal. Fixed: the new test closes the last terminal in the right panel and in the bottom panel.
2. B7 failed with the terminal module off and every tool tab in the bottom panel. Fixed in the spec: ⌘⌥B does nothing then, because Meru never shows an empty panel. With the terminal module on, ⌘⌥B opens the panel with a terminal.
3. A closed result or outline tab showed a tool tab instead of the terminal. Fixed in `after_aux_tab_closed` (B22a).
4. The Fractalstyler test did not go through the picker or the pin button. Fixed in round 2.
5. An old `pinnedTools` list could pin a tool for good. Fixed: tools ignore pins, and the list is removed from the state.
6. The B19 test did not check the narrowest width. Fixed.
7. A doc comment was on the wrong function. Fixed.

## Verification record (round 2)

A new subagent checked the fixes. The red-green checks of the B22 test and of the result-tab test went red without the fix and green with it. `git diff | shasum` was the same before and after. All checks passed (650 passed in `winc-app`). It found these problems:

1. Item 4 of round 1 was not done: the test still called the functions directly, and it stayed green without the save after the pin button. Fixed: the test now uses `on_picked` and `press_tool_hit`.
2. When the user moved the shown tool to the other panel, the old panel showed Agent and the focus went into the Agent composer. When the user closed a result tab in a panel without a terminal, the focus went into Problems. Fixed: `after_aux_tab_closed` uses `select_fixed_tab_if_blank`, which does not move the focus. The test `a_fixed_tab_that_fills_a_blank_panel_never_takes_the_focus` covers both.
3. In the "nothing to show" case of B7, ⌘⌥B still reset a maximized other panel. Fixed: the check comes before any change. The B7 test checks it.
4. An old `pinnedTools` list stayed in `state.json`. Fixed (see Part B).

The orchestrator ran the final checks above after these fixes.

## Behavior changes that the user can notice

- Typing `exit` in the only terminal of a panel no longer hides the panel. The panel stays open and shows its first tool tab (B22).
- The IDEA key preset has no keys for the two new commands. There, ⌘⌥B stays "Go To Implementation".

## User guide

### Show and hide the panels

- Press ⌘B to show or hide the file tree on the left.
- Press ⌘⌥B to show or hide the right panel.
- Press ⌘J to show or hide the bottom panel.

The panel comes back with the tab that it showed before. The Command Palette and the View menu also have "View: Toggle Right Panel" and "View: Toggle Bottom Panel".

### Use the tool tabs

The Agent, Fractalstyler, Hungnotes, and OKLCH Lab tabs are always at the top of the right panel. Problems is always in the bottom panel. Click a tab to show its tool. If the panel is narrow, the tabs show icons, and the tooltip gives the name. To move a tool to the other panel, drag its tab there, or right-click the tab and choose the move. The tab stays there after a restart.

### Keep the Fractalstyler styles folder

Pick the styles folder one time in the Fractalstyler tab. Meru saves it, and every project and every new build uses it. If the folder is gone, Meru uses the styles folder of the project until the folder exists again.
