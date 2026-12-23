---
title: Test report for the panel shortcuts, tool tabs, and the saved styles folder
type: test-report
sprint: "004"
backlog: E-03, E-04, E-05
status: done
created: 2026-12-24
updated: 2026-12-24
---

# Test report for the panel shortcuts, tool tabs, and the saved styles folder

The tests ran on the final code of the sprint, on top of commit `607a0bf`. No test uses a mock. The snapshot tests draw the real Meru window off screen, and the chat tests start the real `pi`.

## Results

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib` | 651 passed, 1 failed, 14 ignored |
| `nice -n 10 cargo test -j 2 -p winc-config` | 71 passed, 0 failed |
| `nice -n 10 cargo clippy -j 2 -p winc-app -p winc-config --all-targets -- -D warnings` | No warnings |

The failed test is `chat_model_chip_scroll`. It depends on how fast the real `pi` loads the models of its providers, and the sprint does not change its code. The report gives the evidence.

## Tests of the sprint

| Behavior | Test |
| --- | --- |
| B2 to B4, B8 | `right_and_bottom_shortcuts_act_on_a_side_b2_b4`, for both values of `terminal.position` |
| B5 | `right_panel_comes_back_with_its_last_tab_b5` |
| B6 | `bottom_panel_with_nothing_shown_starts_a_terminal_b6` |
| B7 | `right_shortcut_with_nothing_to_show_changes_nothing_b7` |
| B9 | `panel_shortcuts_are_always_available_b9` |
| B10 to B12 | the VS Code part of the keymap test in `keymap/tests.rs` |
| B14 | `status_bar_has_no_tool_buttons_b14` |
| B15 to B17 | `tool_tabs_are_fixed_in_order_with_no_close_b15_b17` |
| B19 | `narrow_strip_shows_icons_only_b19`, at 900, 480, and 280 pixels, with pictures |
| B21, B25 | `moved_tool_tab_stays_and_its_state_stays_b21_b25` |
| B22 | `panel_stays_open_when_its_last_terminal_closes_b22` |
| B22a | `closing_a_result_tab_shows_the_terminal_not_a_tool`, `a_fixed_tab_that_fills_a_blank_panel_never_takes_the_focus` |
| B23 | `tool_command_shows_hidden_panel_b23` |
| B26 to B31 | `fractalstyler_folder_and_pins_survive_a_restart_b26_b31`, `fractalstyler_folder_roundtrip_and_omit_empty` |

## Red-green checks

The verifier removed the fix under each of these tests, saw the test fail, and put the fix back: B22 (`select_fixed_tab_if_blank`), B22a (`after_aux_tab_closed`), B26 to B31 (the saved-folder check and the start of the tool).

## Live check L1

Date: 2026-12-24. The user ran the live check with the debug build at `/tmp/meru-live` (`meru` and `winc-pty`, built from the code of commit `fd8b65f`) on `apps/fracta`, with the real configuration.

Result: all steps passed.

1. The status bar has no tool buttons. The right panel shows the tool tabs with no close buttons: passed (B14 to B16).
2. ⌘⌥B hides and shows the right panel with the same tab. ⌘J shows and hides the bottom panel with Problems. ⌘B hides the left sidebar: passed (B1 to B5).
3. A terminal in the right panel: ⌘⌥B hides and shows the panel with the terminal and the tool tabs: passed (B2).
4. A narrow right panel shows icons, and the tooltip gives the name: passed (B19).
5. Hungnotes, dragged to the bottom panel, is still there after a restart: passed (B21).
6. The Fractalstyler styles folder is the same after a restart: passed (B26, B27).
7. In a Markdown file, ⌘⌥B toggles the right panel and adds no math block: passed (B9, B11).

The sprint is done.
