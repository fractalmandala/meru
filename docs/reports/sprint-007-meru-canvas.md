---
title: Meru Canvas
type: report
sprint: "007"
backlog: X-06
status: verified
created: 2026-12-25
updated: 2026-12-25
---

# Meru Canvas

This report records the implementation of the spec at `docs/specs/sprint-007-meru-canvas/spec.md`.

## What was taken into Meru

Five crates now live in the Meru workspace under Meru Canvas names: the document model, the CSS cascade, layout, the database, and the JSX import they need. Each keeps its MIT license file. The root `NOTICE` records the source commit. The taken tests run green under the new names.

## The Canvas window

`CanvasOpen` now opens a native Meru window, not a web view. It draws the project design with CPUI: pages, frame boxes, fills, and text. The user pans, zooms, selects a frame, moves it, resizes it, and edits its name, position, size, and text in the inspector. Every edit is one typed transaction and saves to the Meru Canvas database (`canvas/canvas.db` next to Meru's state). One design per project: the first open creates it and Meru saves the link in `canvasDesignByProject`.

Known limits of this slice: images and SVG draw as labelled placeholder boxes. The multi-step inspector from Design mode (computed styles, props) is not on the Canvas yet. The parked web canvas code stays in the repository and is not on the Canvas command path.

## The agent and the export

A service layer over the database gives one read/apply/undo/redo/export API. The in-app agent functions (`canvas_agent_read` and `canvas_agent_apply` in `winc-app`) are the in-app API for a future chat call site; they have no production caller yet, and they build the same transactions the window builds, so an agent edit and a window edit undo the same way. The working agent path today is the `meru-canvas` command-line tool (in `meru-canvas-db`), which exposes read, apply, undo, redo, and export for the chat agent.

Export writes one frame as Svelte 5 into the project; the file header reads "exported from Meru Canvas". The inspector has an Export Svelte button for the selected frame (B15, B16). The press travels from the window to the project's code window, which writes `<project>/src/<Frame>.svelte` through the service and opens the file in the editor as editable code; the code window comes to the front. Without a selected frame the whole design exports to `CanvasExport.svelte`. A project without a design is refused with a message to open its Canvas first; export never creates a design.

## Checks

- Taken crates: model 80, css 16, layout 3, database 58, jsx 15 — 172 tests, all pass. (winc-config, a Meru crate, adds 74.)
- Editor canvas and design tests: canvas 34, design 44 — pass. Clippy is clean on the changed crates.
- Headless snapshots show the Canvas window in light and dark, at two zooms: a selected card frame with its text, the inspector fields, and the Export Svelte button.
- The command-line tool, run for real on a temp project: read creates the design, export writes a Svelte file, and a bad intent fails without writing.
- Export opens in the editor: a real service and a temp project — the button's press, the written file with its header, and the open tab in the project's code window are all tested.

## User guide

Press ⌘Y (or View › Canvas, or the Canvas segment of the top bar) to open the Canvas for the current project. Drag on empty space or hold Space to pan. The wheel zooms at the pointer. Click a frame to select it; drag to move; drag the corner handle to resize. The inspector on the right edits name, position, size, and text. Press ⌘Y again or ⌘W to close.

To export design code, select a frame and press the Export Svelte button in the inspector. The file is written to the project's `src` folder and opens in the editor as editable Svelte. The agent can export too, through the `meru-canvas` tool with `export <project> - <out.svelte>`.

## Open points

- Images and SVG are placeholders in the Canvas paint layer.
- The in-app agent functions (`canvas_agent_read`, `canvas_agent_apply`) have no production caller yet; the chat reaches the design through the `meru-canvas` command-line tool. A shipped helper binary inside the app bundle is a follow-up (X-04).
- The full Design inspector (props, computed styles) on the Canvas is a follow-up.
