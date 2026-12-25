---
title: Meru Canvas on Sheet
type: spec
sprint: "007"
backlog: X-06
status: draft
created: 2026-12-25
updated: 2026-12-25
---

# Meru Canvas on Sheet

## Product

### Summary

The owner decided on 2026-12-25 to stop the Doop canvas path and pivot to Sheet. Sheet is a native Rust design canvas. It is local-first, MIT licensed, and exports designs as Svelte 5. This sprint proves the smallest complete loop: Meru opens the Sheet design for the current project, the same agent can work on that design, and an exported Svelte component lands in the project as editable code.

### Terms

- Sheet: the personal copy at `/Users/amrit/fractaldesign/apps/sheet`, with its own git repository (`109bf1f`).
- Sheet process: the native Sheet application process that Meru starts and manages.
- Project design: the Sheet design linked to one Meru project folder.
- Design code: the Svelte 5 file that Sheet exports from a design frame or component.

### Behavior

1. The user opens a project in Meru and chooses Canvas. Meru starts Sheet if it is not running and opens the design linked to that project.
2. The first time a project opens its design, Sheet creates one design. Meru keeps the link between the project folder and the design id in Meru's state.
3. Meru starts Sheet with its data folder under `~/Library/Application Support/meru/sheet`. Sheet does not use its default library folder.
4. The user designs in Sheet. The design stays in Sheet's local database.
5. Meru's agent can work on the open project design through Sheet's loopback MCP server. The agent uses typed transactions, so its edits are undoable in Sheet.
6. From Sheet, or by asking the agent, the user exports a frame or component as Svelte 5 to a file in the project. The file opens in Meru as editable code.
7. Meru does not write Doop frames, Doop HTML files, or Doop links for this path. The existing Doop canvas code stays in the repository and is not extended in this sprint.
8. If Sheet is missing, Meru shows where it looked and the setting that changes the path. Meru does not fall back to Doop silently.
9. If Sheet fails to start, Meru shows the error and the last lines of its log.
10. Quitting Meru stops a Sheet process that Meru started. A Sheet process that the user started before Meru keeps running.

## Technicals

### Context

Sheet at `/Users/amrit/fractaldesign/apps/sheet` (commit `109bf1f`), workspace `apps/native`:

- `sheet-model`: the document, typed transactions with inverses, components, and `Document::to_svelte` (Svelte 5; components as snippets with props and slots). It depends only on `sheet-jsx`, serde, sha2 and unicode-segmentation.
- `sheet-css`: the CSS cascade and computed styles. It depends only on `sheet-model`.
- `sheet-layout`: Taffy layout. It depends only on `sheet-model` and `sheet-css`.
- `sheet-db`: the SQLite library. `Db::default_path()` honors `SHEET_DATA_DIR`.
- `sheet-server`: the loopback MCP server (70 tools in `tools.json`), including `exportDesign` with `format: "svelte"` and `path`. It depends on `sheet-render` for screenshots and web export rendering.
- `sheet-render` and `apps/sheet`: the Rune UI and paint layer. These are the parts that do not fit Meru's CPUI directly.
- The Sheet binary has an `mcp` subcommand (`sheet mcp [--stdio]`) and opens a design from `sheet://design/<id>` (release) or `sheet-dev://design/<id>` (debug), handled by `App::open_design_link`.

Meru today:

- `CanvasOpen` (⌘Y, View menu, top-bar pill segment) opens the Doop canvas window (`crates/winc-app/src/app/canvas.rs`, `crates/meru-canvas`).
- Sprint 006b (Doop live-frame select/edit link) is in progress and is paused by this pivot. Its commits stay on the branch history; no new Doop work starts.

### Proposed changes

1. Meru starts the Sheet binary as a managed child process, with `SHEET_DATA_DIR` set to Meru's data folder (`sheet/` under the state directory). Meru finds the binary from a new `canvas.sheetPath` setting, then `MERU_SHEET_BIN`, then `Contents/Resources/sheet` in the bundle, then `/Users/amrit/fractaldesign/apps/sheet/apps/native/target/debug/sheet` for development.
2. Meru keeps `canvasByProject` as a project-path to design-id map. The first open creates a design through Sheet's server (`createDesign`) and stores the id.
3. Meru opens the design in Sheet with the design URL (`sheet://design/<id>`, or the dev scheme for a debug binary).
4. Meru's agent chat connects to Sheet's MCP server for the managed instance (HTTP on loopback when the app runs its server; the `sheet mcp --stdio` form is the fallback to evaluate). The agent gets the open design id from Meru's state.
5. Meru adds a command that exports the selected design frame as Svelte 5 to a chosen path in the project (the `exportDesign` MCP tool with `path`), then opens that file in the editor. This proves design → code without new conversion code.
6. The Doop canvas window keeps working during this sprint, but no new behavior is added to it. `CanvasOpen` gains a mode choice only if needed to reach Sheet; otherwise Sheet opens from the same command and Doop remains reachable for comparison until the pivot is proven.

### Risks and mitigations

- Two Rust UI frameworks: Sheet is on Rune, Meru is on CPUI. The first sprint runs Sheet as a managed native process. Porting `sheet-model`/`sheet-css`/`sheet-layout`/`sheet-db` into Meru and repainting with CPUI is a later decision, because `sheet-render` and the Sheet app are Rune-bound.
- Two processes writing one SQLite library: Sheet's own server and app already share the database with transactions and compare-and-swap revisions. The sprint must not open a second writer outside Sheet's server; the agent goes through Sheet's MCP server.
- The debug binary uses the `sheet-dev://` scheme and a `Sheet Dev` library name. The data folder is pinned with `SHEET_DATA_DIR`, and the scheme is chosen from the binary kind.

### Testing and validation

No test uses mocks. Tests run the real Sheet server and the real binary.

| Behavior | Check |
| --- | --- |
| B1, B2, B3 | Meru tests with the real Sheet binary (headless scenes / `--snap` where needed): a fresh data folder gets one design, the link survives a restart, and the database is under the Meru data folder. |
| B5 | An MCP call through the real server creates a frame and reads it back; the same edit is undoable. |
| B6 | `exportDesign` with `format: "svelte"` writes a real `.svelte` file into a temp project; the file compiles with the project's Svelte compiler (the engine's `loadSvelte`) and opens in Meru. |
| B8, B9 | A test points Meru at a missing Sheet path and checks the error text names the searched paths and the setting. |
| B10 | A test starts Sheet through Meru, quits Meru's controller, and checks the Sheet process is gone; a pre-started Sheet process stays. |
| All | Sheet: `cargo test` for `sheet-model`, `sheet-css`, `sheet-layout`, `sheet-server`. Meru: the program checks for the changed crates. |

### Parallelization

1. Meru agent: process start, data folder, design link, URL open, errors (owns `crates/winc-app`, `crates/meru-canvas` or a new `meru-sheet` crate).
2. Agent/MCP agent: connect Meru's pi chat to Sheet's MCP server and prove a design edit plus a Svelte export (owns `crates/pi_chat_core` wiring in `winc-app`).
3. Sheet agent: only upstream fixes in `apps/sheet` that the loop needs (owns `apps/sheet`).

### Follow-ups

- Decide from the spike: keep Sheet as a managed sibling process, or port `sheet-model`/`sheet-css`/`sheet-layout`/`sheet-db` into Meru and repaint with CPUI.
- Live code frames in Sheet (show the running Svelte app on the Sheet canvas) using the design engine from sprint 006a.
- GPUI code generation from a Sheet design (X-05).
- Packing the Sheet binary into `Meru.app/Contents/Resources/sheet` (replaces X-04).
