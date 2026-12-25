---
title: Test report for Meru Canvas
type: test-report
sprint: "007"
backlog: X-06
status: verified
created: 2026-12-25
updated: 2026-12-25
---

# Test report for Meru Canvas

## Results

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p meru-canvas-model -p meru-canvas-css -p meru-canvas-layout -p meru-canvas-db -p meru-canvas-jsx -p winc-config` | Taken crates: model 80, css 16, layout 3, db 58, jsx 15 — 172, all pass. winc-config (a Meru crate): 74. |
| `nice -n 10 cargo test -j 2 -p winc-app --lib canvas` | 34 passed |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 44 passed |
| `nice -n 10 cargo clippy -j 2 -p winc-app -p meru-canvas-db --all-targets -- -D warnings` | No warnings |
| `nice -n 10 cargo build -j 2 -p winc -p winc-pty` | Built; copied to `/tmp/meru-live` |

## What the tests cover

- One design per project: create, link, reopen; the link survives a restart; a missing linked design is an error, never a silent second design.
- Agent apply: create a card by transaction, move it, set its text; a bad intent writes nothing; undo and redo go through the same service the Canvas window uses.
- The Canvas window: snapshot pictures in light and dark at two zooms show the frame, its text, the selection handle, the inspector fields (name, X, Y, W, H, text), and the Export Svelte button. A pixel probe of the pictures checks the button: accent fill in its rect, the white centered label, and no bleed into the rows above.
- Export (B15, B16), all with the real service and a temp project: the button's press reports the selected frame (node id and name), and no button exists without a selection; `canvas_export_open` writes a `.svelte` file whose header reads "exported from Meru Canvas", the file is then the window's open tab, and a project without a design is refused (nothing written, the error says to open the Canvas first); the press runs in the project's code window — `<project>/src/<Frame>.svelte` (name kept to `A-Za-z0-9_-`, fallback `CanvasExport`) is written and opens as that window's tab.
- Export through the command-line tool writes a Svelte file whose header reads "exported from Meru Canvas"; the taken model's own export tests (80 tests) cover snippets, props, and slots.

## Live check L1

Not done yet. The build for it is in `/tmp/meru-live`.

1. Open any project in Meru and press ⌘Y. A native Canvas window opens on a new design named for the project.
2. Draw nothing yet: check the empty canvas, pan with Space+drag, zoom with the wheel.
3. Ask the agent (or run the tool) to add a card frame with text. It appears in the Canvas.
4. Click the card, drag it, resize it by the corner handle. Edit its text in the inspector.
5. Click a frame, then press the Export Svelte button in the inspector. A `.svelte` file appears in the project's `src` folder and opens in the editor.
6. Quit Meru with ⌘Q and reopen the project. Press ⌘Y: the same design and frames are there.
