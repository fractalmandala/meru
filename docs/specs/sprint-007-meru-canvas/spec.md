---
title: Meru Canvas
type: spec
sprint: "007"
backlog: X-06
status: approved
created: 2026-12-25
updated: 2026-12-25
---

# Meru Canvas

## Product

### Summary

Source note: this sprint takes code from Sheet (`/Users/amrit/fractaldesign/apps/sheet`, commit `109bf1f`, MIT) to build Meru Canvas. After this note, the product names are Meru, the Canvas, Design mode, and the editor.

Meru Canvas is a native design surface inside Meru. It gives each project one design document. The document holds pages, frames, components, text, shapes, styles, and interactions. The same agent that works in the editor can work on the design. A design can become editable Svelte code in the project.

This sprint builds the first complete vertical slice: take the document, CSS, layout, database, and export code into Meru; show a project design in a Meru window; select, move, and resize frames; and export one frame as a Svelte file that opens in the editor.

### Terms

- Canvas: the native design window of Meru for one project.
- Design document: the saved pages, frames, components, and styles of one project.
- Frame: one page, component, or artwork box in a design document.
- Design code: a `.svelte` file written in the project from a frame or component.

### Behavior

#### Part A: one design for each project

1. The user opens a project in Meru and chooses Canvas. Meru opens the Canvas window for that project.
2. The first time a project opens its Canvas, Meru makes one design document for the project.
3. Meru keeps the link between the project folder and its design in Meru's state.
4. Meru stores the design document in Meru's data folder. It does not use a folder outside Meru's data.
5. The Canvas window is a Meru window. It is in the Window menu, ⌘` moves between it and code windows, and ⌘Q quits Meru.

#### Part B: the Canvas surface

6. The Canvas shows the pages and frames of the design document. It draws shapes, text, and images from the document.
7. The user can pan and zoom the Canvas.
8. A click selects a frame. The user can move the frame and resize it. The change saves to the design document.
9. The inspector of the Canvas shows the selected frame's name, position, and size. The user can change those values there.
10. A text frame shows its text. The user can edit the text of a selected text frame.
11. The Canvas follows Meru's light and dark mode.
12. The Canvas does not need a web view, a Node process, or a network connection.

#### Part C: the agent and the editor

13. Meru's agent can read the open design document.
14. Meru's agent can change the design document with typed operations. Each change is one undo step in the Canvas.
15. The user can export one frame or component as a Svelte 5 file into the project.
16. The exported file uses the project's Svelte version and opens in the editor as editable code.
17. An exported component keeps its props and slots as Svelte snippets or props, as the taken export code defines them.

#### Part D: the rest of Meru

18. The editor and Design mode keep working as they do today.
19. The old web canvas window is not extended in this sprint. The Canvas command opens Meru Canvas.
20. If the design document cannot load, the Canvas shows the error and a button to try again. Meru does not make a second design silently.

## Technicals

### Context

- Meru is a Rust editor on CPUI (`crates/winc-app`). Its Design mode already renders `vite dev` in a native web view and edits Svelte source through `engine/` (`crates/meru-design`).
- The taken code gives Meru four parts that do not depend on another UI toolkit: the design document with typed transactions and undo, the CSS cascade, Taffy layout, and the local database. It also gives the Svelte export.
- The taken paint and window code does not fit Meru. Meru Canvas therefore takes the document, CSS, layout, database, and export parts, and paints them with CPUI in Meru's own window.
- `CanvasOpen` today opens the parked web canvas (`crates/winc-app/src/app/canvas.rs`, `crates/meru-canvas`). This sprint replaces that path for the user. The parked code stays in the repository for reference and is not extended.

### Proposed changes

1. Take the document, CSS, layout, and database code into the Meru workspace as Meru Canvas crates (for example `meru-canvas-model`, `meru-canvas-css`, `meru-canvas-layout`, and `meru-canvas-db`). Keep every license notice. Record the source commit in `NOTICE`.
2. Keep the taken tests with the taken code. Rename only where a Meru name is clearer. Do not change behavior while moving the code.
3. Add a CPUI paint layer for Meru Canvas. It reads layout boxes and computed styles from the taken CSS and layout code, and draws frames, shapes, and text in the Canvas window.
4. Replace the Canvas window implementation in `crates/winc-app` with a native CPUI window: pan, zoom, selection, move, resize, and a small inspector for name, position, size, and text.
5. Keep one design document per project. Meru's state keeps the project-to-design link. The database file lives under Meru's data folder.
6. Expose document transactions to Meru's agent. The agent reads the document and applies the same typed operations that the Canvas UI uses, so an agent edit and a user edit undo the same way.
7. Add the export command for one frame or component. It writes a Svelte 5 file into the project and opens it in the editor.

### Risks and mitigations

- The taken paint layer cannot be reused in CPUI. This sprint replaces painting only. If CPUI cannot draw a taken feature yet (for example a shader), the Canvas shows a plain box for it and the report names the gap.
- Taken code can drift from its source. The source commit is recorded once, in `NOTICE` and in the sprint report. Later upstream changes are taken deliberately, in a new sprint, never by a live link.
- One design per project is a new data link. The link is stored in Meru's state with the design id. A missing design shows an error (B20); Meru does not create a second look-alike design silently.

### Testing and validation

No test uses mocks. Tests run the taken code's own tests and the real Meru app state.

| Behavior | Check |
| --- | --- |
| Taken code | The taken crates keep their tests, under their Meru names. All pass before the Canvas UI work starts. |
| B1 to B5 | Meru tests: a fresh project gets one design, the link survives a restart, and the database is under Meru's data folder. |
| B6 to B11 | Snapshot tests draw the Canvas window off screen: frames, text, selection handles, and the inspector render in both modes, at two zooms. |
| B8, B9, B10 | Tests move and resize a frame and edit text, then reload the document and check the saved values. |
| B13, B14 | A test applies one agent transaction, checks the document, undoes it, and checks the document again. |
| B15 to B17 | A test exports one frame to a temp project. The file compiles with the project's Svelte compiler (`engine` `loadSvelte`) and contains its component name. |
| All | The checks in `docs/design-program/README.md` for the changed Meru crates. |

### Parallelization

1. First, in sequence: take the four crates into the Meru workspace, with their tests green. No behavior change in this step.
2. Then in parallel: the CPUI Canvas window and inspector; the agent transaction link; the export command.
3. Last, in sequence: the snapshot check and the live check.

### Follow-ups

- The full Design inspector on the Canvas: props, computed styles, and metrics from Design mode.
- Live code frames on the Canvas: a frame that shows the running Svelte app from the design engine.
- GPUI code generation from a design (X-05).
- Packing Meru Canvas into the app bundle (X-04).
