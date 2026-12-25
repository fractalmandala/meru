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

A service layer over the database gives one read/apply/undo/redo/export API. The agent entry point in the editor uses the same transaction builder, so an agent edit and a window edit undo the same way. A small command-line tool (`meru-canvas`, in `meru-canvas-db`) exposes read, apply, undo, redo, and export for the chat agent. Export writes one frame as Svelte 5 into the project; the file header now reads "exported from Meru Canvas".

## Checks

- Taken crates: model 80, css 16, layout 3, database 58, jsx 15, config 74 — all pass.
- Editor canvas and design tests: canvas 28, design 43 — pass. Clippy is clean on the changed crates.
- Headless snapshots show the Canvas window in light and dark, at two zooms: a selected card frame with its text and the inspector fields.
- The command-line tool, run for real on a temp project: read creates the design, export writes a Svelte file, and a bad intent fails without writing.

## User guide

Press ⌘Y (or View › Canvas, or the Canvas segment of the top bar) to open the Canvas for the current project. Drag on empty space or hold Space to pan. The wheel zooms at the pointer. Click a frame to select it; drag to move; drag the corner handle to resize. The inspector on the right edits name, position, size, and text. Press ⌘Y again or ⌘W to close.

To export design code, ask the agent, or run the `meru-canvas` tool with `export <project> - <out.svelte>`. The file opens in the editor as editable Svelte.

## Open points

- Images and SVG are placeholders in the Canvas paint layer.
- The agent reaches the design through the command-line tool; a shipped helper binary inside the app bundle is a follow-up (X-04).
- The full Design inspector (props, computed styles) on the Canvas is a follow-up.
