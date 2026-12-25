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
| `nice -n 10 cargo test -j 2 -p meru-canvas-model -p meru-canvas-css -p meru-canvas-layout -p meru-canvas-db -p meru-canvas-jsx -p winc-config` | model 80, css 16, layout 3, db 58, jsx 15, config 74 — all pass |
| `nice -n 10 cargo test -j 2 -p winc-app --lib canvas` | 28 passed |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 43 passed |
| `nice -n 10 cargo clippy -j 2 -p winc-app -p meru-canvas-db --all-targets -- -D warnings` | No warnings |
| `nice -n 10 cargo build -j 2 -p winc -p winc-pty` | Built; copied to `/tmp/meru-live` |

## What the tests cover

- One design per project: create, link, reopen; the link survives a restart; a missing linked design is an error, never a silent second design.
- Agent apply: create a card by transaction, move it, set its text; a bad intent writes nothing; undo and redo go through the same service the Canvas window uses.
- The Canvas window: snapshot pictures in light and dark at two zooms show the frame, its text, the selection handle, and the inspector fields (name, X, Y, W, H, text).
- Export: a real export through the command-line tool writes a Svelte file whose header reads "exported from Meru Canvas"; the taken model's own export tests (80 tests) cover snippets, props, and slots.

## Live check L1

Not done yet. The build for it is in `/tmp/meru-live`.

1. Open any project in Meru and press ⌘Y. A native Canvas window opens on a new design named for the project.
2. Draw nothing yet: check the empty canvas, pan with Space+drag, zoom with the wheel.
3. Ask the agent (or run the tool) to add a card frame with text. It appears in the Canvas.
4. Click the card, drag it, resize it by the corner handle. Edit its text in the inspector.
5. Export the frame as Svelte from the agent/tool. The file opens in the editor.
6. Quit Meru with ⌘Q and reopen the project. Press ⌘Y: the same design and frames are there.
