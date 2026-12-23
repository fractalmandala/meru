---
title: Model picker, theme sets, OKLCH color boxes, and the breadcrumb bar
type: spec
sprint: "003"
backlog: C-09, C-10, T-01, E-02, E-01
status: verified
created: 2026-12-23
updated: 2026-12-23
---

# Model picker, theme sets, OKLCH color boxes, and the breadcrumb bar

All code references are pinned to commit `c938972`. Paths without a crate name are in `crates/winc-app/src`.

This sprint groups five backlog items. The implementation agent builds them in this order, one after another:

1. Part A: the model picker of the agent chat (C-09 and C-10). C-09 is the wheel defect. C-10 is the new catalog-style picker. Both change the same files.
2. Part B: the theme sets (T-01).
3. Part C: the OKLCH color boxes (E-02).
4. Part D: the breadcrumb bar (E-01).

The sprint has one verification and one live check for all four parts.

## Product

### Summary

The model list of the agent chat becomes a catalog: one popover above the composer, with a search field, provider filter chips, two-line rows, favorites, and a working mouse wheel. The thinking level gets its own small selector in the chat footer. The 452 themes in `docs/themes-raw` become Meru themes. The editor shows a color box next to `oklch(…)` codes, as it does for hex, `rgb()`, and `hsl()`. A breadcrumb bar under the tab header shows the path of the active file, and each segment opens a folder list.

### Terms

- Chat panel: the "Agent" tab that sprint 002 added. It runs pi, the pi coding agent.
- Composer: the message box at the bottom of the chat panel.
- Chat footer: the row under the composer. It holds the access mode button and the model button.
- Model popover: the list that the model button opens.
- Chip: a small rounded button in the chip row of the model popover. A chip filters the list.
- Favorite: a model that is in the `favorite_models` field of `pi-chat.json`, written as `provider/model-id`.
- Thinking level: the reasoning effort of the model, for example "Low" or "High". `pi-chat.json` keeps it in the `thinking_level` field.
- Theme set: one of the three files `themesBase16.json`, `themesFracta.json`, and `themesVecta.json` in `docs/themes-raw`.
- Converter: the Node script that turns the theme sets into Meru theme files.
- Themes folder: the folder `themes` next to the Meru `config.json`. On macOS it is `~/Library/Application Support/meru/themes`. Meru loads each `.json` file in it as a user theme.
- Color box: the small square that the editor draws before a color code (Meru calls it a swatch in the code).
- Color picker: the popover that opens when the user clicks a color box.
- Format button: the button in the color picker that shows `HEX`, `RGB`, or `HSL`. A click changes the code to the next format.
- Breadcrumb bar: the new bar under the tab header of the editor.
- Segment: one name in the breadcrumb bar, for example a folder name or the file name.
- Folder list: the menu that lists the files and subfolders of one folder. The status bar path already opens it.

### Behavior

#### Part A: model popover and thinking level (C-09, C-10)

Open and place the popover:

1. B1. A click on the model button in the chat footer opens the model popover. A second click closes it. Escape in the search field closes it. A click outside the popover closes it. When the popover opens, the search field is empty and has the keyboard focus. Meru asks pi for its models again (`refresh_models`), as before.
2. B2. The popover is above the composer, with the width of the composer. Its bottom edge is 6 pixels above the top edge of the composer. Its height is the height of its content for the full list (no query and no active chip), at most 480 pixels, and at most the room between the top of the chat panel plus 8 pixels and the composer. The popover does not change its place or its size while the user types, selects a chip, or scrolls.
3. B3. The popover has these parts, from top to bottom: the search field, the chip row, the model list, and a footer row. The list has no provider rail.

Search and chips:

4. B4. The search field filters the list across all providers. Each word of the query must be in the model name, the model ID, or the provider name. Upper case and lower case are the same. An empty query matches all models.
5. B5. The chip row has a "Favorites" chip first. Then it has one chip for each provider that pi reports, in alphabetical order of the provider name. Each chip shows its count, for example "anthropic 12". The count of a provider chip is the number of models of that provider. The count of the "Favorites" chip is the number of favorites that pi reports as models. The search query does not change the counts.
6. B6. At most one chip is active. A click on a chip makes it active, and the list shows only its models (the favorites, or the models of that provider). A click on the active chip makes it inactive, and the list shows all models again. The search query and the active chip filter together. The active chip has the accent color. When the popover opens again, no chip is active.
7. B7. If the chips are wider than the popover, the chip row scrolls sideways. The mouse wheel or the trackpad over the chip row scrolls it, along either axis. The chip row has no scroll bar. The left and right ends of the row fade to show that more chips are there.

Rows:

8. B8. Each model row has two lines and a tile on the left:
   - The tile is a rounded square with the first letter of the provider name in upper case. Meru has no brand logos.
   - Line 1 is the model name: `PiModel::label()`, which is the `name` that pi reports, or the model ID when pi reports no name.
   - Line 2 is gray metadata, in this order and separated by " · ": the provider name, the context window from `PiModel::context_label()` (for example "200K" or "1M"), and the word "reasoning" when `PiModel::reasoning` is true. A part without a value is left out.
   - A star is at the right end of the row.

   Decision (proposed default, approved with the spec on 2026-12-23): the backlog item names only the context window and the reasoning mark for line 2. also show the provider name first, because two providers can offer models with the same name, and the tile shows only one letter.

9. B9. The row of the active model (the model of the pi session) has a filled background and a check mark next to the star.
10. B10. A click on the star toggles the favorite. A filled star in the accent color shows a favorite. An outlined dim star shows a model that is not a favorite. Meru writes the new `favorite_models` list to `pi-chat.json` at once and keeps the other fields of the file. The star click does not select the model, and the popover stays open. If Meru cannot write the file, the status bar shows "Agent: could not save <path>: <error>", and the star goes back to its old state.
11. B11. When the list shows at least one favorite, the favorites come first, under a group header "FAVORITES". The other models follow under a group header "ALL MODELS". A favorite shows only in the "FAVORITES" group. When the list shows no favorite, it has no group headers. In each group, the models keep the order that pi reports.
12. B12. A footer row shows the number of model rows that the list shows now, for example "92 models" or "1 model".

Select a model:

13. B13. A click on a row (not on its star) selects the model. Meru tells pi at once (`set_model`), saves `provider` and `model` in `pi-chat.json`, closes the popover, and gives the focus to the composer. This is the behavior of sprint 002 (B8b).
14. B14. Up and Down in the search field move the keyboard selection over the model rows. They skip the group headers. The selection wraps from the last row to the first row, and from the first row to the last row. Enter selects the model of the selected row, as B13 says. After each change of the query or of the active chip, the first row is selected. The list scrolls to keep the selected row in view.

Scroll (C-09):

15. B15. The mouse wheel or the trackpad over the model list scrolls the list. The scroll does not change the keyboard selection. The transcript under the popover does not scroll. A scroll bar shows when the list is taller than its area.
16. B16. The wheel over the search field, the chip row, or the footer row does not scroll the transcript.

Empty states:

17. B17. The list shows one dim line in these cases:
   - Pi does not run: "Pi does not run yet."
   - Pi reports no models: "Pi reports no models."
   - The "Favorites" chip is active and there are no favorites: "No favorite models. Click a star to add one."
   - The query or the chip matches nothing: "No model matches."

Thinking level selector:

18. B18. The chat footer has a thinking level button to the right of the model button. It shows the thinking level and a "▾", for example "Low ▾". The thinking level popover is not part of the model popover.
19. B19. The button shows the thinking level that pi reports for the session. Before pi reports a level, the button shows the `thinking_level` of `pi-chat.json`, with the label of `ThinkingLevel::label()` (for example "Model default").
20. B20. A click on the button opens a small list above it. The list has one row for each level that pi reports for the current model (`get_available_thinking_levels`), with the description of `thinking_description`, for example "Low" and "Fast reasoning". A check mark shows the active level. When pi does not run, the list has the levels of `ThinkingLevel::ALL` without "Model default".
21. B21. A click on a row sets the level. Meru tells pi at once (`set_thinking_level`) and saves `thinking_level` in `pi-chat.json`, and keeps the other fields. The next start of pi uses it. The list closes. Escape or a click outside the list closes it without a change.
22. B22. When the model changes, pi reports the levels of the new model. The button then shows the level that pi reports. If the model has no reasoning, pi reports only "off", and the button shows "Off".
23. B23. The access mode popover, the model popover, the thinking level list, and the mention list never show at the same time. Opening one closes the others.
24. B24. When the chat footer is too narrow for the three buttons and the hint text, the hint goes first. Then the model button label gets shorter with "…". The thinking level button always shows its full label.

#### Part B: theme sets (T-01)

25. B25. The repository has a converter script at `scripts/themes/convert-raw-themes.mjs`. It runs with Node and has no package dependencies. It reads the three theme sets in `docs/themes-raw` and writes one Meru theme file for each theme, 452 files in total: 338 Base16, 38 Fracta, and 76 Vecta.
26. B26. The converter writes the files to `assets/themes/` in the repository. The sprint commits these files, so that the output can be read and checked without Node.

    Decision (proposed default, approved with the spec on 2026-12-23): to commit the 452 generated files (about 1.2 MB). Another choice is to keep only the converter and generate the files at install time.

27. B27. Each file name is the theme ID and `.json`:
   - Base16: the ID in the set, which already starts with `base16-`, for example `base16-nord.json`.
   - Fracta: the ID in the set, which already starts with `fracta-`, for example `fracta-bone-dark.json`.
   - Vecta: the ID in the set with `theme-` replaced by `vecta-`, for example `vecta-light-default.json`.

   No ID is the same as the ID of a built-in theme or of another generated theme.
28. B28. Each file is a valid Meru theme file. It has a first comment line that names the converter and the source file, and says that the file is generated. It has `name`, `dark`, and `colors`. It does not have `base`, so Meru uses its default theme for the same appearance as the base. Meru reads the file with no warnings.
29. B29. The `name` is the set name, a space, and the name in the set, for example "Base16 Nord", "Fracta Bone Dark", and "Vecta Default Light". The set name keeps names unique, because the sets share some names (for example "Default Light" and "Catppuccin Latte"). The `dark` field is `true` when the `mode` of the theme is `dark`.
30. B30. The converter maps the color roles of each set onto the keys of a Meru theme file, as the tables in the technical part give. Where a set has no color for a key, the converter leaves the key out, and Meru uses the color of its default theme for that appearance. Where a table names a derived color, the converter computes it in OKLCH from the `oklch` value of the source color.
31. B31. `node scripts/themes/convert-raw-themes.mjs --check` makes the files again in memory and compares them with `assets/themes/`. It also makes sure that there are 452 files, that each ID is unique, and that each color is a `#rrggbb` code. If a file is different, missing, or extra, it prints the file names and exits with code 1. If all files match, it prints "452 themes match" and exits with code 0.
32. B32. The converter prints a warning for each theme where the contrast of `text` on `card` is less than 4.5 to 1. The warning does not stop the conversion. The data is converted as it is. For example, "Fracta Green Lantern Dark" has `fg` `#444444` on `bg` `#090909`.
33. B33. `node scripts/themes/convert-raw-themes.mjs --install` copies the 452 files from `assets/themes/` into the themes folder (`--dir <path>` gives another folder). It creates the folder if it does not exist. It overwrites only files with the generated names. It does not change or delete any other file in the themes folder, for example `obsidian-dark.json` or `my-theme.json`. It prints the folder and the number of copied files.
34. B34. `node scripts/themes/convert-raw-themes.mjs --uninstall` deletes from the themes folder only the files with the 452 generated names. It does not touch other files.
35. B35. After `--install`, Meru shows the new themes in Settings, in the "Dark theme" and "Light theme" grids, after the built-in themes. A running Meru shows them after its next reload of the themes folder, as for other user themes. The user selects a theme with a click, and Meru applies it at once.
36. B36. The generated themes are user themes. The user can edit or delete them in Settings, as other user themes. A new `--install` overwrites an edited generated theme.

#### Part C: OKLCH color boxes (E-02)

37. B37. The editor draws a color box before each `oklch(…)` code that it can read, in the same places where it draws a box for `rgb(…)`: in any file type, except in comments. JSON, CSS, and Markdown files are the required cases. Examples:
   - Percent form: `oklch(77.4% 0.15 57)`.
   - Decimal form: `oklch(0.774 0.15 57)`.
   - With alpha: `oklch(77.4% 0.15 57 / 0.5)` and `oklch(0.774 0.15 57 / 50%)`.
   - A chroma in percent (`oklch(70% 37.5% 140)`, where 100% is 0.4) and a hue with a unit (`deg`, `rad`, `grad`, `turn`).
38. B38. The name `oklch` is not case sensitive. A letter, a digit, `_`, or `-` directly before the name stops the match, as for `rgb`. A code with commas, with a missing value, with `none`, or with more than 64 bytes between the brackets gets no box.
39. B39. The box shows the color mapped into sRGB with the CSS Color 4 gamut mapping of the OKLCH Lab tool. A color outside sRGB shows the nearest sRGB color.
40. B40. A click on the box of an `oklch(…)` code opens the color picker, as for hex and `rgb()`. Opening the picker does not change the text.
41. B41. When the user changes the color in the picker, Meru writes the new color as an `oklch(…)` code in the form of the original code:
   - Percent form: lightness in percent with at most 2 decimals, chroma with at most 4 decimals, hue with at most 2 decimals, for example `oklch(77.46% 0.1577 57.87)`.
   - Decimal form: lightness with at most 4 decimals, for example `oklch(0.7746 0.1577 57.87)`.
   - With alpha below 1: ` / ` and the alpha with at most 3 decimals, for example `oklch(77.46% 0.1577 57.87 / 0.5)`.
   - A gray color (chroma below 0.0001) has the hue `0`.
42. B42. The format button cycles through four formats: `HEX`, `RGB`, `HSL`, `OKLCH`, then `HEX` again. For an `oklch(…)` code, the button shows `OKLCH`. A change from `HSL` to `OKLCH` writes the percent form. The button is wide enough for the text `OKLCH`.
43. B43. The picker keeps its other behavior for `oklch(…)` codes: one undo step for one picker session, Escape restores the original text, and a click on the old color half restores the original color.
44. B44. The OKLCH Lab tool uses the same OKLCH code as the editor. Its behavior does not change: parsing, formatting, gamut checks, the graphs, "Load selection", copy, and insert work as before.

#### Part D: breadcrumb bar (E-01)

45. B45. In Code mode, the editor shows a breadcrumb bar directly under the tab header of the front pane when the active tab has a file path. A file path is the path of a file, or the new (or else the old) path of a diff tab, as the status bar path uses. The bar is 24 pixels high and has the background color of the editor card.
46. B46. The bar does not show in these cases: Design mode, no active tab, a terminal tab, an untitled document, and a tab without a file path. Then the content starts directly under the tab header, as before.
47. B47. The bar shows the same segments as the status bar path (`App::crumbs`):
   - A file in the open folder: the name of the open folder, then each folder down to the file, then the file name. Example: `fracta › ui › src › App.svelte`.
   - A file outside the open folder: one segment with the whole path, with `~` for the home folder.
   A chevron is between two segments. The file name has the normal text color. The other segments have the muted text color.
48. B48. When the segments do not fit in the width of the bar, Meru shortens them with the rule of the status bar path: first it folds the folders near the start into "…", then it shortens the first segment, then it removes it, then it shortens the file name.
49. B49. A segment with a path shows a button background when the pointer is on it. While its folder list is open, the segment shows as pressed.
50. B50. A click on a folder segment opens the folder list of that folder at that place, as VS Code does:
   - On macOS, for a local folder, Meru opens the system menu so that the checked item is at the segment. The checked item is the file, or the folder that holds the file.
   - On other platforms, for a remote folder, and in tests, Meru draws the same list in the window, directly under the bar, left-aligned with the segment.
   - Subfolders open as submenus. A click on a file opens it in the front pane. The list uses the rules of the status bar folder list: the hidden files and the order of the file tree, a separator between folders and files, at most 300 items, and a note for an empty folder or a read error.
51. B51. A click on the file segment opens the outline menu of the file (its symbols), as the file segment of the status bar does. A click on a symbol moves the caret to it.
52. B52. A Command+click on a segment does the same as a click. On platforms other than macOS, Ctrl+click does the same as a click. A Command+click on a segment does not go to a definition and does not add a caret.
53. B53. Escape, a click outside the list, or a change of the active tab closes the folder list. When the active tab changes while Meru reads a folder for the macOS menu, the menu does not open.
54. B54. The breadcrumb bar follows the active tab at once. A change of tab, a rename of the file, and a move of the file change the segments in the next frame.
55. B55. When the bar shows, the content of the editor (gutter, text, previews, find bar, and diff header) starts 24 pixels lower. The plugin toolbar, when it shows, is under the breadcrumb bar. Quick Open opens under the bars, as it opens under the plugin toolbar today.
56. B56. When the editor is split into panes, only the front pane shows the bar, as only the front pane shows the plugin toolbar.

    Decision (proposed default, approved with the spec on 2026-12-23): the front pane only, because the plugin toolbar uses the same rule and the other panes are drawn in a different way. Another choice is a bar in each pane, as VS Code does. That choice is larger, and it can be a follow-up item.

57. B57. The status bar path does not change. It shows and works as before.

    Decision (proposed default, approved with the spec on 2026-12-23): to keep the status bar path. Another choice is to hide it when the breadcrumb bar shows, because both show the same path. The sprint does not add a setting to hide the breadcrumb bar.

#### Behavior that must not change

58. B58. The chat panel works as in sprint 002: sending, the transcript, the access mode picker, the mention list, dialogs, Stop, New, and Restart.
59. B59. The color boxes and the color picker for hex, `rgb()`, `rgba()`, `hsl()`, and `hsla()` work as before. The `HEX`, `RGB`, and `HSL` text that the picker writes does not change.
60. B60. The built-in themes and the user themes that exist before the install load and apply as before.
61. B61. Design mode works as before. The Design tests and the `meru-design` tests pass.

## Technicals

### Context

Part A. The chat code is in `app/tools/chat.rs` and `view/tools/chat.rs`.

- `model_rows` (`app/tools/chat.rs`, line 142) makes the rows of the current picker: one label "provider / model", favorites first. `ChatState` (line 514) has `model_open`, `model_query`, `model_selected`, `favorites`, and `settings_model`. `chat_toggle_model_picker` (line 893), `chat_set_model` (line 912), `on_key_chat_model` (line 928), `chat_tick` (line 1168), and `press_chat_hit` (line 1183) hold the logic. `save_settings_fields` (line 111) writes some fields of `pi-chat.json` and keeps the others.
- `draw_model_picker` (`view/tools/chat.rs`, line 583) draws the popover above the model button, with at most 10 rows of 24 pixels (`MODEL_VISIBLE`, `MODEL_ROW_H`). The first shown row comes from the selection only: `first = selected.saturating_sub(MODEL_VISIBLE - 1)`. The popover has no scroll offset of its own. The footer (line 108 to 150) draws the access button, the model button, and the hint.
- The cause of C-09: the wheel goes to `scroll_tool_by` (`app/tools/mod.rs`, line 715). Its `ToolKind::Chat` arm (line 750 to 766) knows the composer and the mention list, but not the model popover. So the wheel over the popover scrolls the transcript, and the list cannot scroll.
- `pi_chat_core` gives the data. `PiModel` (`crates/pi_chat_core/src/protocol.rs`, line 276) has `id`, `name`, `provider`, `context_window`, and `reasoning`, and the methods `label()` and `context_label()`. `ChatSession` gives `models()`, `model()`, `thinking_levels()` (`session.rs`, line 262), and `thinking_level()` (line 266). `PiChat::set_thinking_level` is at `chat.rs`, line 259. `PiChatSettings` (`settings.rs`, line 12) has `favorite_models`, `thinking_level`, `model_key`, and `toggle_favorite`. `ThinkingLevel` (line 170) has `ALL`, `wire()`, and `label()`. `thinking_description` is at line 224.
- The tests are `chat_model_picker` (`app/snapshot/chat.rs`, line 437) and the real pi test `chat_real_pi` (line 749).

Part B. Meru loads user themes from the themes folder.

- `winc_config::themes_dir()` (`crates/winc-config/src/config.rs`, line 1472) gives the folder. `Themes::load` (`theme/list.rs`, line 254) reads each `.json` file, skips IDs of built-in themes, and sorts the user themes by ID after the built-in themes.
- `parse_theme` (`theme/custom.rs`, line 93) reads a JSONC file with `name`, `base`, `dark`, `tintedTab`, and `colors`. `COLOR_KEYS` (line 27), `GUTTER_KEYS`, `GIT_KEYS`, `DIFF_KEYS`, `SYNTAX_KEYS`, and `ANSI_KEYS` list the keys. A key that is not in the file keeps the color of the base theme. Without `base`, the base is the default theme for the `dark` value. The last 9 syntax keys fall back to the first 10 when they are not set. Colors must be `#` hex codes.
- The settings grids draw one tile for each theme (`view/settings/themes.rs`, line 54). The grid grows with the number of themes.
- The raw sets have these color names. Base16: `base00` to `base0F`. Fracta: `accent`, `alt`, `bg`, `border`, `comment`, `fg`, `fn`, `key`, `num`, `op`, `prop`, `punct`, `sel`, `str`, `type`. Vecta: 32 names, from `bg` to `ring`, with no syntax colors. Each color has `hex` and `oklch`. One Base16 theme lists `base0D` before `base0C`, so the converter reads the colors by name.

Part C. The color boxes are in `crates/winc-editor/src/document/swatches.rs`.

- `ColorFormat` (line 37) has `Hex`, `Rgb`, and `Hsl`. `format_color` (line 58) writes a code from RGBA bytes. `maybe_color` (line 319) is a fast test for a line: it looks for `#` or for `(` after `b`, `l`, or `a`. `find_colors` (line 335) finds the codes. `function_color` (line 422) reads `rgb`, `rgba`, `hsl`, and `hsla`, with at most 5 bytes of name and 64 bytes of arguments.
- The color picker is in `app/editor/color_picker.rs`. It works with RGBA bytes and HSV. `format_tag` (line 96) gives the tag of the format button, and `parts` places a button 44 pixels wide. `view/editor/color_picker.rs` draws it.
- The OKLCH code is in `app/tools/oklch_lab/color.rs` (893 lines, with tests). It has `Oklch`, `parse_color`, `format_color`, `srgb_to_oklch`, `to_srgb_mapped`, `fmt_num`, and `color_literal_at`. Only `to_render_color` (line 538) uses `cpui_render`. `winc-editor` does not depend on `cpui_render`. The OKLCH Lab (`app/tools/oklch_lab.rs`, `view/tools/oklch_lab.rs`, `oklch_lab/paint.rs`) and the Design inspector (`app/design/inspector.rs`, `view/design/inspector.rs`) import it through `oklch_lab::color`.

Part D. The status bar already has a full breadcrumb.

- `app/status/breadcrumb.rs` has `crumb_path` (line 259), `crumbs` (line 271), `folder_entries` (line 124), `open_crumb_menu` (line 386), and `show_crumb_menu` (line 466). `open_crumb_menu` finds the segment rectangle in `hits.crumbs`, shows the outline menu for the file segment, and shows the folder list for a folder segment: the macOS system menu, or the in-window popup (`PopupMenu` with `folder_level`). It aligns the popup above the status bar with `align_popup`.
- `view/status.rs` (line 831 to 905) draws the segments with `crumbs::fit` (`view/status/crumbs.rs`), chevrons, and hover pills. It records `hits.crumbs`. `Target::Crumb` (`app/input/mouse/target.rs`, line 719), `Hover::Crumb` (`app/hover.rs`, line 118), and `MenuButton::Crumb` (`app/input/context_menu.rs`, line 116) connect the clicks.
- The plugin toolbar is the pattern for a bar under the tab header. `Layout::reserve_plugin_toolbar` (`layout.rs`, line 258) moves `editor`, `gutter`, `text`, and `search` down. `App::relayout` calls it in Code mode (`app/lifecycle/window/layout.rs`, line 140 to 147). `view.rs` (line 74) adds its height to the card background. `use_pane_rects` (`app/workspace/panes.rs`, line 293) clears it for split panes.

### Proposed changes

#### Part A: model popover and thinking level

1. `app/tools/chat.rs`:
   - Replace `ModelRow` and `model_rows` with a catalog model. `ModelRow` gets `name` (from `label()`), `meta` (line 2 of B8), `letter`, `model`, `favorite`, and `active`. A new enum `ModelListItem { Header(&'static str), Row(ModelRow) }` holds the list with the group headers of B11. The pure function `model_list(models, favorites, active, query, chip) -> Vec<ModelListItem>` holds the rules of B4, B6, and B11. The pure function `model_chips(models, favorites) -> Vec<ModelChip>` holds B5. `ModelChip` has `label`, `count`, and `filter: ChipFilter { Favorites, Provider(String) }`.
   - `ChatState` gets `model_chip: Option<ChipFilter>`, `model_scroll: f32`, `model_max_scroll: f32`, `chip_scroll: f32`, `chip_max_scroll: f32`, `model_rect: Option<Rect>`, `model_list_rect: Rect`, `chip_rect: Rect`, `thinking_open: bool`, and `settings_thinking: ThinkingLevel`. `model_selected` becomes an index into the rows (not the items), so that Up and Down skip headers (B14).
   - `take_settings` also reads `thinking_level`.
   - `App::chat_toggle_favorite(model)`. It toggles the key with `model_key` in `favorites`, then writes `favorite_models` with `save_settings_fields`. On an error, it restores the old list and flashes the message of B10.
   - `App::chat_set_thinking(level: String)`. It calls `PiChat::set_thinking_level` when pi runs, and saves `thinking_level` with `save_settings_fields`. The value is the lowercase name that `ThinkingLevel` serializes.
   - `chat_toggle_model_picker` resets `model_chip`, `model_scroll`, and `chip_scroll`. Each opener closes the other popovers (B23): `access_open`, `model_open`, `thinking_open`, and `mention`.
   - `on_key_chat_model` moves over rows only, and keeps the selected row in view by a change of `model_scroll`.
   - `chat_tick` closes the thinking list when the chat panel loses the focus, as for the access picker.
2. `app/tools/mod.rs`:
   - New `ToolHit` variants: `ChatModelStar(usize)`, `ChatModelChip(usize)`, `ChatModelPopover` (the popover background, so that a click inside does not close it), `ChatThinking`, and `ChatThinkingRow(usize)`. Add them to the arms that list the chat hits (line 315 and line 829).
   - In `scroll_tool_by`, the `ToolKind::Chat` arm first tests `model_rect`. Over the chip row, it scrolls `chip_scroll`. Over the list, it scrolls `model_scroll`. Anywhere else in the popover, it does nothing (B15, B16). The wheel over the chip row uses the main axis of the wheel. `ScrollTarget::Tool` passes only `dy` today, so `scroll_tool_by` gets the `along` value of `app/scroll/target.rs` (line 304) as a second argument. The other tools ignore it.
3. `view/tools/chat.rs`:
   - Rewrite `draw_model_picker` for B2, B3, B5 to B12, and B17. Rows are 40 pixels high, headers 22 pixels. Only the rows in the list area are drawn, from `model_scroll`. The function records `model_rect`, `model_list_rect`, `chip_rect`, `model_max_scroll`, and `chip_max_scroll`, and pushes the hits. The fade at each end of the chip row is a narrow rectangle with `Frame::fill_gradient` (cpui-render 0.4.0), from the popover color to transparent.
   - The footer draws the thinking level button after the model button (B18, B24), and `draw_thinking_picker` draws its list (B20). The list reuses the look of `draw_access_picker`.
   - Remove `MODEL_VISIBLE`.
4. No change in `crates/pi_chat_core`. It already has all the data and commands.

#### Part B: theme sets

5. New file `scripts/themes/convert-raw-themes.mjs`. It uses only Node built-in modules. It holds the mapping tables below, the OKLCH helpers (OKLCH to sRGB with clamping, a lightness shift, and a mix in OKLab), and the commands of B31, B33, and B34. Without a flag, it writes `assets/themes/`. The default install folder is `~/Library/Application Support/meru/themes`, the themes folder on macOS. `--dir` overrides it. On other platforms, `--install` and `--uninstall` need `--dir`, and print that need when it is missing.
6. New folder `assets/themes/` with the 452 generated files.
7. A Rust test in the `tests` module of `theme/list.rs`: `theme_sets_load_without_problems`. It loads `assets/themes/` (from `CARGO_MANIFEST_DIR`) with `Themes::load` and makes sure that there are no problems and 452 user themes. It also makes sure that the `dark` flag of each theme matches the `mode` in the raw sets, and that each name starts with "Base16 ", "Fracta ", or "Vecta ". It reads the real converter output and the real raw files. It uses no mock.

The mapping tables. "shift(x, d)" adds `d` to the OKLCH lightness of `x`. "mix(x, y, t)" mixes `x` and `y` in OKLab, with `t` the share of `y`. "(none)" means that the key is left out (B30).

Base16 (the rules of the Base16 styling guide):

| Meru key | Dark theme | Light theme |
| --- | --- | --- |
| `card` | `base00` | `base00` |
| `frame` | shift(`base00`, -0.03) | `base01` |
| `popup` | `base01` | `base00` |
| `text`, `textMuted`, `textDim` | `base05`, `base04`, `base03` | same |
| `accent`, `accentFill` | `base0D`, `base0D` | same |
| `selection` | `base02` | same |
| `error`, `warning` | `base08`, `base0A` | same |
| `gutter` normal, current | `base03`, `base05` | same |
| `git` modified, added, deleted, conflict, untracked | `base0E`, `base0B`, `base08`, `base09`, `base0C` | same |
| `diff` modified, added, deleted | `base0E`, `base0B`, `base08` | same |
| `syntax` text, keyword, type, string, number, comment, function, decorator, property, interpolation | `base05`, `base0E`, `base0A`, `base0B`, `base09`, `base03`, `base0D`, `base0C`, `base08`, `base0F` | same |
| `syntax` variable, parameter, constant, namespace, builtin, operator, tag, attribute, escape | `base08`, `base09`, `base09`, `base0A`, `base0C`, `base05`, `base08`, `base0A`, `base0C` | same |
| `ansi` black, red, green, yellow, blue, magenta, cyan, white | `base00`, `base08`, `base0B`, `base0A`, `base0D`, `base0E`, `base0C`, `base05` | same |
| `ansi` the 8 bright colors, in the same order | `base03`, `base08`, `base0B`, `base0A`, `base0D`, `base0E`, `base0C`, `base07` | same |

Fracta:

| Meru key | Value |
| --- | --- |
| `card`, `frame` | `bg`, `alt` |
| `popup` | dark: shift(`bg`, 0.04). Light: `bg` |
| `text`, `textMuted`, `textDim` | `fg`, mix(`fg`, `comment`, 0.5), `comment` |
| `accent`, `accentFill`, `selection` | `accent`, `accent`, `sel` |
| `gutter` normal, current | `comment`, `fg` |
| `syntax` text, keyword, type, string, number, comment, function, decorator, property, interpolation | `fg`, `key`, `type`, `str`, `num`, `comment`, `fn`, `fn`, `prop`, `accent` |
| `syntax` operator, constant, builtin, namespace, attribute, escape | `op`, `num`, `type`, `type`, `prop`, `num` |
| `error`, `warning`, `git`, `diff`, `ansi`, other syntax keys | (none) |

Vecta:

| Meru key | Value |
| --- | --- |
| `card`, `frame`, `popup` | `bg`, `bg-sunken`, `bg-popover` |
| `text`, `textMuted`, `textDim` | `text-primary`, `text-secondary`, `text-muted` |
| `accent`, `accentFill`, `selection` | `theme-color`, `theme-color-alt`, `state-selected` |
| `error`, `warning` | `danger`, `warning` |
| `gutter` normal, current | `text-muted`, `text-secondary` |
| `git` modified, added, deleted, conflict, untracked | `info`, `success`, `danger`, `warning`, `success` |
| `diff` modified, added, deleted | `info`, `success`, `danger` |
| `syntax` text, keyword, type, string, number, comment, function, decorator, property, interpolation | `text-primary`, `theme-color`, `theme-color-alt`, `success`, `warning`, `text-muted`, `info`, `theme-color-sub`, `text-secondary`, `theme-color` |
| `ansi`, other syntax keys | (none) |

#### Part C: OKLCH color boxes

8. Move `app/tools/oklch_lab/color.rs` to `crates/winc-editor/src/oklch.rs`, with its tests, and add `pub mod oklch;` to `crates/winc-editor/src/lib.rs`. Keep `to_render_color` in winc-app. `app/tools/oklch_lab/color.rs` becomes `pub use winc_editor::oklch::*;` and `to_render_color`. So the imports in the OKLCH Lab and the Design inspector do not change (B44).
9. `swatches.rs`:
   - Add `ColorFormat::Oklch(OklchForm)` with `OklchForm { Percent, Decimal }`. `next()` gives `Hex → Rgb → Hsl → Oklch(Percent) → Hex`, and `Oklch(_) → Hex`.
   - `format_color` writes the OKLCH forms of B41 with `oklch::srgb_to_oklch` and `oklch::fmt_num`. The `Hex`, `Rgb`, and `Hsl` arms do not change (B59).
   - `maybe_color` also accepts `(` after `h` or `H`.
   - `function_color` also accepts the name `oklch`. For it, the function uses `oklch::parse_color` on the code text, and it rejects a code with a comma (B38). It gets the RGBA bytes from `oklch::to_srgb_mapped` (B39). The form is `Percent` when the first argument ends with `%`, else `Decimal`.
   - Update the module comment.
10. `app/editor/color_picker.rs`: `format_tag` returns `OKLCH` for `ColorFormat::Oklch(_)`. `parts` measures the tag with the widest tag, so that `OKLCH` fits (B42). The module comment names the four formats.

#### Part D: breadcrumb bar

11. `theme.rs`: `pub const BREADCRUMB_HEIGHT: f32 = 24.0;`.
12. `layout.rs`: a new field `breadcrumbs: Rect` in `Layout`, and `reserve_breadcrumbs()`, in the same way as `reserve_plugin_toolbar`. `use_pane_rects` clears it.
13. `app/lifecycle/window/layout.rs`: in Code mode, when the front pane shows and `App::shows_breadcrumbs()` is true, call `reserve_breadcrumbs()` before `reserve_plugin_toolbar()`. So the toolbar is under the bar (B55). The Quick Open rule uses the bottom of the lowest bar. `view.rs` adds the bar height to the card background.
14. `app/status/breadcrumb.rs`:
    - `App::shows_breadcrumbs()`: Code mode, an active tab, not a terminal, and `crumb_path()` is `Some` (B45, B46).
    - A new enum `CrumbBar { Status, Editor }`. `open_crumb_menu(index)` becomes `open_crumb_menu(bar, index)`. The bar selects the hit list (`hits.crumbs` or `hits.editor_crumbs`), the `MenuButton` (`Crumb` or `EditorCrumb`), and the place of the in-window popup: above the status bar, or under the breadcrumb bar. The macOS menu uses the same point rule for both bars (B50). `PendingMenu` keeps the bar, so that `show_crumb_menu` marks the right segment as pressed.
15. New file `view/editor/breadcrumbs.rs`. It draws the bar with `App::crumbs`, `crumbs::fit`, the chevrons, and the pills, in the style of `view/status.rs` (line 831 to 905). It records `hits.editor_crumbs`. To share the code, move the drawing of the segments in `view/status.rs` into one function that both bars call, with the bar rectangle, the hit list, the hover kind, and the menu button as arguments. The key path of the status bar stays in the status bar.
16. Wiring: `app/hits.rs` (`editor_crumbs`), `app/hover.rs` (`Hover::EditorCrumb(usize)`), `app/input/context_menu.rs` (`MenuButton::EditorCrumb(usize)`), `app/input/mouse/target.rs` (`Target::EditorCrumb`, tested before the editor text, and in the list of client areas at line 123), and `app/input/mouse/click.rs` (it calls `open_crumb_menu(CrumbBar::Editor, index)` with or without Command, B52).

### Risks and mitigations

- The picker rewrite touches the same code as the sprint 002 picker. The existing test `chat_model_picker` changes with it. The real pi test R1 runs the picker against real pi again.
- 452 more user themes make the start of Meru read 452 more files. Each file is about 2.5 KB. The implementation report gives the time of `Themes::load` for the folder, measured in the test `theme_sets_load_without_problems`. If it is more than 100 ms in a release build, the report says so, and the item goes to the parking lot.
- The settings grids get about 260 dark and 210 light tiles. The grid draws only visible tiles. A theme search is a follow-up.
- `maybe_color` now also passes lines with `h(`, for example `push(`. More lines get tokens for the scan. The scan runs only for visible lines, so the cost stays small. Before this sprint, `winc-editor` had no swatch tests, so no speed test exists for this change.
- The picker works with 8-bit sRGB. A picker change on an `oklch(…)` code outside sRGB writes the gamut-mapped color. Opening the picker writes nothing (B40).
- The move of the OKLCH code into `winc-editor` changes two crates in one step. The OKLCH tests move with the code and run in `winc-editor`.

### Testing and validation

The tests use real files and the real programs. The color tests read real lines from `docs/themes-raw`. The theme tests read the real converter output. The chat tests run the real pi with a real model (R1). The snapshot tests of the model popover (`chat_model_picker`, `chat_model_popover_layout`, `chat_model_chip_scroll`, `chat_model_list_wheel`, and `chat_model_favorite_star`) start the real pi and use the models that it reports. They send no prompt, so they cost no tokens. They need `pi` on the PATH of the login shell. No test uses a mock, a fake provider, a fake process, or hand-written output of a real program. A test can build `PiModel` values as input for a pure function, as sprint 002 did. A test can write a small input file, for example a CSS file.

Commands, from the checks table of the program README and for the crates that this sprint changes:

| Check | Command |
| --- | --- |
| Chat tests | `nice -n 10 cargo test -j 2 -p winc-app --lib chat` |
| Theme tests | `nice -n 10 cargo test -j 2 -p winc-app --lib theme` |
| Color picker and OKLCH Lab tests in winc-app | `nice -n 10 cargo test -j 2 -p winc-app --lib color_picker` and `--lib oklch` |
| Breadcrumb tests | `nice -n 10 cargo test -j 2 -p winc-app --lib breadcrumb` |
| Color box and OKLCH tests in winc-editor | `nice -n 10 cargo test -j 2 -p winc-editor swatches` and `nice -n 10 cargo test -j 2 -p winc-editor oklch` |
| Design code (B61) | `nice -n 10 cargo test -j 2 -p winc-app --lib design` and `nice -n 10 cargo test -j 2 -p meru-design` |
| Clippy | `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` and the same for `-p winc-editor` |
| Format | `rustfmt --edition 2024 --check <changed file>` for each changed Rust file. The count of `Diff in` lines is not larger than at the start of the sprint. New files have no `Diff in` lines. |
| Converter | `node scripts/themes/convert-raw-themes.mjs --check` |

| Behavior | Test or check |
| --- | --- |
| B1, B13, B14 | Snapshot test `chat_model_picker` (rewritten): the button opens the popover with the focus in the search field. Up and Down skip headers and wrap. Enter selects and saves `provider` and `model`, and keeps `access_mode`. Escape closes the popover and gives the focus to the composer. Real pi test R1 step 1b. |
| B2, B3 | Snapshot test `chat_model_popover_layout`: after `paint`, `model_rect` is above `composer_rect` (bottom edge 6 pixels above), has its width, and is inside the panel. The hits contain the search field, the chips, and the rows. Screenshot `chat-model-popover` with `shoot_if_asked`. |
| B4, B6, B11 | Unit test `chat_model_list_filters`: models of two providers with names and IDs. A query on a name, on an ID, and on a provider. A provider chip, the "Favorites" chip, and a chip with a query. The headers show only with a favorite, and a favorite is not listed twice. |
| B5 | Unit test `chat_model_chips`: "Favorites" first, providers in alphabetical order, the counts, and a favorite that pi does not report is not counted. |
| B7 | Snapshot test `chat_model_chip_scroll`: with many providers in a narrow panel, `chip_max_scroll` is above 0. A wheel over `chip_rect` changes `chip_scroll` and does not change `model_scroll` or the transcript `scroll`. |
| B8, B9 | Unit test `chat_model_row_text`: the letter, the name from `label()`, and the meta text "anthropic · 200K · reasoning". A model without a context window and without reasoning has only the provider. The active row has `active`. |
| B10 | Snapshot test `chat_model_favorite_star`: a click on `ChatModelStar` writes `favorite_models` to a temporary `pi-chat.json`, keeps the other fields, keeps the popover open, and does not change the model. A second click removes it. Real pi test R1 step 1c. |
| B12 | In `chat_model_popover_layout`: the footer text is "<n> models" for the shown rows, and "1 model" for one row. |
| B15, B16 (C-09) | Snapshot test `chat_model_list_wheel`: with more rows than fit, a wheel over `model_list_rect` changes `model_scroll` and keeps `model_selected`. The transcript `scroll` does not change. A wheel over the search field changes nothing. Red-green: this test fails on commit `c938972`. |
| B17 | Unit test `chat_model_list_empty`: each of the four texts. |
| B18, B19, B24 | Snapshot test `chat_thinking_button`: the button is right of the model button. With no pi, it shows the label of the `thinking_level` in the settings file. In a narrow panel, the hint goes first and the thinking label stays whole. |
| B20, B21 | Snapshot test `chat_thinking_list`: without pi, the rows are `ThinkingLevel::ALL` without "Model default". A click on "High" writes `"thinking_level": "high"` and keeps the other fields. Real pi test R1 step 1d. |
| B22 | Real pi test R1 step 1d: after `set_model` to the test model, the levels that pi reports show, and the button shows the level that pi reports. |
| B23 | Snapshot test `chat_popovers_exclusive`: opening each of the four closes the other three. |
| B25, B27, B28, B29, B30, B31 | `node scripts/themes/convert-raw-themes.mjs --check` exits with code 0 and prints "452 themes match". Rust test `theme_sets_load_without_problems`. |
| B26 | `git ls-files assets/themes | wc -l` gives 452. |
| B32 | The converter output during the implementation lists "Fracta Green Lantern Dark" among the warnings. The implementation report gives the full warning list. |
| B33, B34 | Converter run against a temporary folder that holds a file `my-theme.json`: `--install --dir <tmp>` copies 452 files and keeps `my-theme.json` unchanged. `--uninstall --dir <tmp>` leaves only `my-theme.json`. The test report gives the commands and their output. |
| B35, B36 | Live check L1, steps 8 to 10. |
| B37, B38 | Unit tests in `swatches.rs`: `oklch_boxes_in_real_files` reads the first line that holds `oklch(77.46% 0.1577 57.87)` in `docs/themes-raw/themesFracta.json` (line 23) and in `docs/themes-raw/themesFracta.md` (line 78) and finds the box with the right color, for example `#ff9940` for `oklch(77.46% 0.1577 57.87)`. `oklch_forms_and_rejects` covers the decimal form, the alpha forms, a percent chroma, a hue unit, upper case, `xoklch(`, a comma, `none`, and a code in a comment. A CSS case uses a real CSS file in a temporary folder. |
| B39 | In `oklch_forms_and_rejects`: `oklch(70% 0.4 140)` (outside sRGB) gives the bytes of `to_srgb_mapped`. |
| B40, B41, B43 | Test `color_picker_writes_oklch_forms` in `app/editor/color_picker.rs`: a real CSS file with `oklch(77.4% 0.15 57)` and `oklch(0.774 0.15 57 / 0.5)`. Opening the picker does not change the text. A hue change writes the same form. Close and one undo restore the text. Escape restores the text. |
| B42 | In `color_picker_writes_oklch_forms`: four clicks on the format button give `HEX`, `RGB`, `HSL`, `OKLCH` in a cycle, and the code changes to each format. The tag rectangle is at least as wide as the measured text `OKLCH`. |
| B44 | The moved OKLCH tests pass in `winc-editor`. The OKLCH Lab tests in winc-app (`--lib oklch`) and the Design inspector tests (`--lib design`) pass. |
| B45, B47 | Snapshot test `breadcrumb_bar_segments`: a real temporary folder with `src/lib/Button.svelte`. The bar shows, and `hits.editor_crumbs` has the segments of `crumbs()`. `layout.text.y` is 24 pixels lower than without the bar. Screenshot `breadcrumb-bar`. |
| B46 | Snapshot test `breadcrumb_bar_hidden`: no bar for a terminal tab, an untitled document, no tab, and Design mode. `layout.breadcrumbs` has zero height. |
| B48 | Snapshot test `breadcrumb_bar_fits`: a deep path in a narrow window shows "…" and the file name. |
| B49, B50, B53 | Snapshot test `breadcrumb_folder_list`: a press on the `lib` segment opens the in-window folder list (a test window has no system menu) with `Button.svelte` checked, under the bar, left-aligned with the segment. The segment shows as pressed. A click on another file opens it. Escape closes the list. Live check L1 step 16 for the macOS menu. |
| B51 | In `breadcrumb_folder_list`: a press on the file segment opens the outline menu (`MenuTarget::FileOutline`). |
| B52 | In `breadcrumb_folder_list`: a press with the Command modifier opens the same list, and the caret count of the document does not change. |
| B54 | In `breadcrumb_bar_segments`: after a tab change and after a rename of the file on disk through Meru, the segments change in the next frame. |
| B55 | Snapshot test `breadcrumb_with_plugin_toolbar`: with a visible plugin toolbar button, the toolbar `y` is the bar bottom. The find bar starts under both bars. |
| B56 | Snapshot test `breadcrumb_split_panes`: after a split, only the front pane has the bar. |
| B57 | The existing status bar tests pass. In `breadcrumb_bar_segments`, `hits.crumbs` still has the status bar segments. |
| B58 | All chat tests pass. Real pi test R1 runs all its sprint 002 steps. |
| B59 | The existing test in `color_picker.rs` passes without a change to its expected text. `oklch_format_and_cycle` makes sure that `format_color` gives the same `HEX`, `RGB`, and `HSL` text as before. |
| B60 | The existing theme tests pass. In `theme_sets_load_without_problems`, the built-in themes are first and unchanged. |
| B61 | The Design commands in the checks table. |

Real pi test R1. The test `chat_real_pi` gets three new steps after step 1b. The command and the model are the same as in sprint 002:

```bash
MERU_CHAT_TEST_MODEL=anthropic/claude-opus-5-5 nice -n 10 cargo test -j 2 -p winc-app --lib chat_real_pi -- --ignored --nocapture
```

- 1b (changed). Make sure that the rows of the real model list contain the test model. Select it with Enter in the popover.
- 1c. Click the star of the test model. Make sure that the test settings file has it in `favorite_models`, and that the list shows it under "FAVORITES".
- 1d. Make sure that the thinking levels that pi reports are not empty for the test model. Select "high" in the thinking list. Make sure that the session reports "high" in 30 seconds, and that the settings file has `"thinking_level": "high"`.

Live check L1. This is the main acceptance check of the sprint. The orchestrator does it after the verify step, with window control, in the real Meru window. It saves a screenshot for each step in `docs/test-reports/sprint-003-picker-themes-oklch-breadcrumbs/`.

1. Build a debug binary with `nice -n 10 cargo build -j 2 -p winc`. Do not replace `/Applications/Meru.app`. If the check runs from a copy of the build, copy `meru` and `winc-pty` into the same folder.
2. Start `target/debug/meru` and open `/Users/amrit/fractaldesign/apps/meru`.
3. Open the Agent tab and wait for "Ready". Click the model button. Make sure that the popover is above the composer with the search field, the chips, two-line rows with letter tiles, and the footer count (B2, B3, B5, B8, B12).
4. Move the pointer over the list and scroll with the wheel. Make sure that the list scrolls and the transcript does not (B15).
5. Type `opus`. Make sure that the list shows only matching models from all providers. Click the "anthropic" chip, and then click it again (B4, B6).
6. Click the star of a model. Make sure that it shows under "FAVORITES", and that `~/Library/Application Support/meru/pi-chat.json` has it in `favorite_models` (B10, B11). Click the row of `claude-opus-5-5`, and make sure that the button shows it (B13).
7. Click the thinking level button. Select "High". Make sure that the button shows "High" and that `pi-chat.json` has `"thinking_level": "high"` (B18 to B21). Send "Reply with OK." and make sure that the answer comes (B58).
8. In a terminal, run `node scripts/themes/convert-raw-themes.mjs --check` and then `node scripts/themes/convert-raw-themes.mjs --install`. Make sure that the other files in the themes folder do not change (B31, B33).
9. Open Settings. Make sure that the dark theme grid shows the "Base16", "Fracta", and "Vecta" dark themes after the built-in themes (B35).
10. Select "Fracta Bone Dark". Make sure that Meru applies it at once. Select a light Base16 theme in the light grid. Then select the theme of the user from before the check again (`verdant-dark`) (B35, B60).
11. Open `docs/themes-raw/themesFracta.json`. Make sure that a color box shows before each `oklch(…)` code (B37).
12. Open `docs/themes-raw/themesFracta.md`. Make sure that the table rows show color boxes before the `oklch(…)` codes (B37).
13. Make a file `/tmp/meru-live-check/colors.css` with the text `a { color: oklch(0.774 0.15 57 / 0.5); }` and open it. Click the color box. Drag in the color area. Make sure that the code stays in the decimal form with the alpha (B40, B41).
14. Click the format button four times. Make sure that it shows `HEX`, `RGB`, `HSL`, and `OKLCH`, and that the code follows (B42). Press Escape, and make sure that the original text is back (B43).
15. Open `docs/specs/sprint-003-picker-themes-oklch-breadcrumbs/spec.md`. Make sure that the breadcrumb bar shows `meru › docs › specs › sprint-003-picker-themes-oklch-breadcrumbs › spec.md` under the tab header, or a shortened form (B45, B47, B48).
16. Click the `specs` segment. Make sure that the system menu of that folder opens at the segment, with the sprint folder checked. Select `sprint-002-agent-chat-mentions › spec.md`, and make sure that it opens and the bar changes (B50, B54).
17. Command+click the `docs` segment. Make sure that the same kind of list opens (B52). Press Escape.
18. Click the file segment. Make sure that the outline menu opens (B51).
19. Open a terminal tab in the editor. Make sure that the bar does not show. Change to Design mode, and make sure that the bar does not show (B46).

If a step fails, the sprint goes back to the implementation agent with the failed step and its screenshot.

### Parallelization

One agent does the work, in the order of the parts. The program README asks a grouped sprint to implement its items one after another. Part B (the Node converter and the generated files) shares no file with the other parts, but its only Rust change is one test. A parallel agent saves little time. The agent runs the checks of each part when the part is complete, before it starts the next part.

### Follow-ups

- A breadcrumb bar in each pane of a split editor.
- A setting to hide the breadcrumb bar, and keyboard focus for the bar.
- A search field in the theme grids of Settings.
- The status bar path and the breadcrumb bar show the same path. The user can decide later if the status bar keeps it.
