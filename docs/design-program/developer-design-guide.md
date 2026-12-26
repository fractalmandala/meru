---
title: Developer design guide
type: program
status: draft
created: 2026-12-25
updated: 2026-12-25
---

# Developer design guide

This guide tells you where to change the look and the layout of Meru. Meru draws its own window. It does not use HTML or CSS. A rectangle is a box on the screen, in logical pixels. A hit is the box that receives a click.

Read this file before you move a panel, change a font, or add a button.

## The loop

Every frame does three jobs, in this order.

1. `App::relayout` in `crates/winc-app/src/app/lifecycle/window/layout.rs` sets the boxes.
2. The draw functions in `crates/winc-app/src/view/` paint those boxes.
3. The mouse code in `crates/winc-app/src/app/input/mouse/` uses the hits that the draw step wrote.

If you change a size, call `relayout` and `request_redraw`. If you add a click target, write the hit in the draw step and handle it in the press step. A box that you only paint does not receive clicks.

## Where to go

Use this table when you know the change and you need the file.

| You want to | Go to |
| --- | --- |
| Move a panel, change a split, add a region | `app/lifecycle/window/layout.rs`, then `crates/winc-app/src/layout.rs` |
| Place Outline or Timeline in the file tree | `app/workspace/outline.rs`, `app/workspace/timeline.rs` |
| Place the right panel or the bottom panel | `place_terminal` in `app/lifecycle/window/layout.rs` |
| Paint the file tree, tabs, or status bar | `view/workspace/`, `view/status.rs` |
| Paint a tool tab (Problems, Notes, Live Themer) | `view/tools/` |
| Change a color for every theme | `crates/winc-app/src/theme.rs` (`Palette`) and `theme/palettes.rs` |
| Change one theme file | the JSON theme in the themes folder, or Live Themer |
| Change the interface font size | `Config::ui_size`, applied in `ViewFonts::of` in `theme.rs` |
| Change the code font or the code size | `Config::editor_font`, `Config::editor_size`, `app/lifecycle/appearance.rs` |
| Change the terminal font | `Config::terminal_font`, `Config::terminal_size` |
| Add a footer button | `view/status.rs` and `StatusItem` in `app/status/status_bar.rs` |
| Add a command the user can bind | `keymap/action.rs` and the four files next to it |
| Add a settings row | `layout/settings/pages.rs`, then names, controls, and `app/settings/` |
| Add a string the user reads | `crates/winc-i18n/locales/en-US/`, and the same key in `zh-CN` and `zh-Hant` |

## Layout

`Layout::compute` in `crates/winc-app/src/layout.rs` cuts the window into the top bar, the sidebar, the editor, and the status bar. Later calls in `relayout` cut those boxes again. `place_terminal` sets the right panel and the bottom panel. `place_outline` and `place_timeline` take height from the file tree.

A new region needs a field on `Layout`, a place function, and a draw function that reads that field. Do not invent a second size. Read the rectangle that `relayout` wrote.

The file tree must keep a minimum height. Outline and Timeline already do this. Copy that pattern if you add another section under the tree.

## Text size and font

The running sizes live in `ViewFonts` in `theme.rs`. Draw code must use `app.fonts.ui`, `app.fonts.ui_small`, `app.fonts.code`, or `app.fonts.terminal`. Do not write a raw pixel size in a draw function.

`ViewFonts::of` reads the configuration. `ui.fontSize` sets the interface size. Secondary text is that size minus a fixed gap, and it does not go below 8. `editor.fontSize` sets the code size. The line height is the size times a ratio, rounded to a whole pixel. `editor.lineHeight` changes the ratio, not the size.

Font names are loaded in `font_specs` in `app/lifecycle/appearance.rs`. An empty name means the built-in system font. The interface font, the code font, and the terminal font are three lists. Weights are `ui.fontWeight`, `editor.fontWeight`, and `terminal.fontWeight`. The default weight is 400.

Settings already expose these values. If you add a new size, add a configuration field, apply it in `ViewFonts::of` or `appearance.rs`, and add a settings row. A size that exists only in a draw function will not survive a restart.

## Color

`Palette` in `theme.rs` is the set of named colors for one theme. A theme file sets tokens. The app builds a `Palette` from those tokens. Live Themer edits the tokens and rebuilds the palette while live mode is on.

If you need a new color, add a token and a `Palette` field, and set it in every built-in palette. Do not hard-code a hex color in a draw function, except for a mark that is not part of the theme.

## Add a button

A button is four steps.

1. Give it a rectangle in the place function, or compute the rectangle while you draw, as the status bar does.
2. Paint the fill, the label, and the icon inside that rectangle. Clip to the parent box.
3. Push `(rectangle, hit)` into the hit list for that surface. The status bar uses `app.hits.status`. A tool panel uses `app.hits.tools`.
4. Handle the hit in the press function for that surface. The status bar press is in `app/status/status_bar.rs`.

The Git Log button on the left of the footer is the small example. It is drawn in `draw_status` in `view/status.rs`. The hit is `StatusItem::GitPanel`. The press calls `click_git_panel_button`.

If the button must have a shortcut, add an action in `keymap/action.rs`, a title, an English name, a group, and a line in the command list. Bind it in the default keymap only if the owner asked for a key.

If the label is new text, add a key in the three locale files. A literal English string is a defect, except in a comment.

## Add a panel tab

Tool tabs (Problems, Notes, OKLCH Lab, Fractalstyler, Roam, Live Themer, Browser) share one strip. A new tab needs a `ToolKind`, an `AuxTab`, a state struct, a draw function, and a line in `ToolKind::TAB_ORDER`. Copy Live Themer for a drawn panel, or Browser for an embedded page. Roam is the Browser pattern pointed at the local `pi-roam` server: discovery lives in `app/tools/roam.rs` (binary lookup, `pi-roam list --json`, spawn-if-stopped), and the page sync is shared with Browser in `app/tools/browser.rs`.

The tab can sit in the right panel or the bottom panel. `move_aux_tab` already moves it. Do not write a second drag path.

## Tests

A layout or button change needs a snapshot test under `crates/winc-app/src/app/snapshot/`. Build an app with `app_with`, call `paint`, and read the hit list or the layout rectangle. Do not call the change done from a green compile alone.

Run the test with this command, from the Meru folder:

```
nice -n 10 cargo test -j 2 -p winc-app --lib <filter>
```

Use two cores. Do not replace `/Applications/Meru.app`. The live-check binary is a copy in `/tmp/meru-live`.

## Design probe

The design probe is one card for the editor, Design mode, and the Canvas window. Turn it on with the command Toggle Design Probe, or with the Probe switch in Live Themer.

The card names the widget under the pointer, the file that draws it, and the palette role and font role it uses. The same text is written to `design-probe.txt` next to the configuration file, so an agent can read what you are pointing at.

A color change in Live Themer rebuilds the one palette. The editor and Design mode read that palette. The Canvas window reads it through `Look`, including the interface font size. Do not give Canvas its own font size.

## Notes and Browser

Notes mode is the fourth sidebar view. Its tree is virtual: folders that contain `.fdesign-md.yaml`. A group label is not a folder. Right-click a group to add an existing file or folder, or to make a new note. Adding a folder writes its marker file when it has none.

The Browser is a tool tab like Live Themer. Its page is a native web view placed over the panel area. The sync step is `sync_browser_webview`, called from `relayout`. Pop Out opens the address in the system browser. There is no Meru-chrome browser window.

## What not to do

Do not edit a draw function to also move the panels. Place first, then draw.

Do not store a color or a font size in a component when `Palette` or `ViewFonts` already has the name.

Do not add a prop-style flag for a one-off look. Pass the rectangle, the palette, and the hit.

Do not copy a theme list into a new file. The theme files and `Palette` are the source.
