---
title: Select and edit a live frame through Meru
type: spec
sprint: "006b"
backlog: X-03
status: approved
created: 2026-12-24
updated: 2026-12-25
---

# Select and edit a live frame through Meru

## Product

### Summary

Sprint 006a puts live frames of the running Svelte app on the canvas. This sprint connects a live frame to the code window. A click on an element in a live frame selects that element in Meru. The inspector of the code window then shows it, and edits go into the `.svelte` source. A live frame can also be used interactively (Interact), and it can be opened in Design view. The code stays the source of truth.

### Terms

This sprint uses the terms of sprint 006a: live frame, static frame, design session, target, Svelte project, code window of the canvas.

### Behavior

#### Part A: select and edit through Meru

1. When a live frame is not selected on the canvas, a click on it selects the frame, as for a static frame. The user can move and resize it.
2. When a live frame is selected and the canvas tool is Select, the pointer goes into the app. A hover shows the element outline, and a click selects the element under the pointer, as the Select tool of Design view does.
3. The frame menu has an "Interact" item with a check mark. When it is on, clicks, typing, and scrolling go to the app, as the Interact tool of Design view does. It is off for each new live frame, and it is not saved.
4. While the pointer is over a selected live frame, the scroll wheel scrolls the page inside the frame. Elsewhere, the wheel moves the canvas as before.
5. When the user selects an element in a live frame, Meru selects the same element in the code window of the canvas:
   - The code window switches to Design mode, if it is in Code mode.
   - Design view shows the target of the frame: the same page, or the same component in Component mode.
   - The breakpoint of Design view becomes the width of the frame if the width is 1280, 768, or 390. For any other width, it becomes Fit.
   - The Layers rail and the inspector show the selected element, with its classes, styles, and props.
   The code window does not come to the front, and the canvas window keeps the keyboard focus.
6. Only one element is selected in Meru at a time. A selection in one live frame removes the selection outline from all other live frames.
7. An edit that the user makes in the inspector of the code window goes into the `.svelte` source through the design engine, as it does today. All live frames that show the changed file update (006a, B13).
8. A double-click on an element in a live frame opens its source file in the code window at the line of the element, as a double-click in Design view does. This brings the code window to the front.
9. Meru takes an element reference from the canvas only if its file is inside the Svelte project of the design session. Meru ignores any other reference.
10. A selection in Design view does not change the live frames. A selection in the canvas changes Design view only as in B5.

#### Part B: the frame menu and the rest

11. The frame menu (right-click) of a live frame has: Interact (B3), Reload (006a, B28), Open in Design view, and the usual frame items that act on the frame box: Rename, Duplicate, Copy, Paste, Hide, Lock, Delete, and the stacking order items.
12. Open in Design view does B5 without a selected element, and brings the code window to the front.
13. Keys that the user types while the keyboard focus is inside a live frame go to the app. Meru's menu-bar keys (for example ⌘Q, ⌘`, and ⌘Y) still work.
14. The canvas window still takes messages only from its main frame (fix round 1 of sprint 005). A live frame cannot send a message to Meru by itself. Its messages go through the canvas page, and Meru accepts only the kinds in Part A.
15. Everything of sprint 006a keeps working: live frames show the app and update by themselves, the picker, the states, the "Live" badge, the saved target and size, and static frames unchanged.

#### Part C: from the owner's live check of 006a (approved 2026-12-25)

16. A component frame has a visible text field for the default text of the component (the content that the harness gives it when no children are passed). The field is in the frame's inspector. Typing in it re-renders every frame of that component. Empty means the component name, as today.
17. When a component frame is selected, or created, its `.svelte` file opens in the code window (in a tab, without taking the focus from the canvas). When a page frame is selected, its route file (`+page.svelte`) opens the same way.
18. A live frame has an always visible switch for its size, with the choices Natural, 1280, 768, 390 and Custom (the current size is kept). Changing the switch resizes the frame at once. Natural is the size of the component with the harness margin. Custom is the size the user drags to. The switch is in the frame's inspector and in the frame's title bar.
19. The picker makes it clear that a row must be picked. The width choices sit inside their section and do not look like actions, and clicking a width alone never closes the picker or makes a frame. A hint line above the lists says "Pick a page or component after choosing a width".

## Technicals

### Context

Paths in Meru (`apps/meru`) at commit `25a8300` (and sprint 006a when it lands), in the personal Doop (`apps/doop`) at commit `c170436` (and 006a when it lands).

- Bridge: `engine/bridge/browser.ts`. In an `<iframe>` without the `meruSurface` handler, the bridge posts `{__surface: true, frame, t, …}` to `window.parent` (line 192), and it takes host commands only from `window.parent` (line 814). A click in Select mode posts `t: 'select'` with a reference `{file, line, col, tag, text}`; a double-click posts `t: 'dblclick'`. The frame name comes from `?fsframe=`, then `window.name`. The harness (`engine/harness/index.ts`) posts the same way (line 208), with the frame name `harness`.
- Engine: the bridge's select and dblclick are handled today in Design view (`crates/winc-app/src/app/design.rs`, `handle_design_bridge_message`, line 1878). `jump_to_design_ref` (line 1688) opens a source line. `select_design_component` (line 1443) and `navigate_design_route` (line 1563) change the target. `push_design_select_and_reveal` (`app/design/inspector.rs`, line 1002) sends `select` and `reveal` to the Design view. The inspector edits go through `app/design/edits.rs` (`handle_edit_apply_response`, line 126).
- Doop: `src/components/frame/LiveFrameSurface.tsx` and `src/lib/meruBridge.ts` from sprint 006a. A live iframe is a page of the dev server in another origin, and the canvas page is its parent.
- Canvas window: `crates/winc-app/src/app/canvas.rs` (`parse_message` line 77, `accepts` line 108, `Canvas::event` line 864) and `crates/winc-app/src/winc/canvas.rs` (`canvas_event` line 89, `canvas_code_window` line 160, `sync_canvas` line 221).

### Proposed changes

#### 1. Doop: relay and commands (in `apps/doop`)

- `LiveFrameSurface.tsx`: listen for `message` on `window`. Take a message only when `event.source` is the `contentWindow` of this live iframe and the data has `__surface: true`. Keep a map from iframe window to the live frame. For `t: 'select'` and `t: 'dblclick'`, post to Meru `{ type: 'live-select', frame, live, ref }` or `{ type: 'live-open', frame, live, ref }`, with `live` = `{ project, kind, target, width }` and `ref` = the reference of the message. Ignore the `frame` field of the bridge message (the harness always says `harness`).
- On a `select`, post `{ __surface: true, frame, cmd: 'select', ref: null }` to every other live iframe (B6), so their outlines clear.
- The canvas tool Select and the frame menu's Interact decide the bridge tool of the iframe: send `{ __surface: true, frame, cmd: 'setTool', tool: 'select' | 'preview' }` (`preview` is Interact). When the frame is selected and the canvas tool is Select, the shield over the iframe lifts (B2); otherwise the shield keeps a click for the frame (B1) or lets the app have it when Interact is on (B3).
- The wheel over a selected live frame goes to the iframe's page (B4): send `{ __surface: true, cmd: 'scrollTo', y }` or let the page scroll natively.
- Frame menu: Interact (check mark, per frame, not saved) and Open in Design view, which posts `{ type: 'live-design', live }`. Reload posts nothing to Meru; it reloads the iframe to the target.

#### 3. Part C: the text field, the open file, and the size switch

- Text field (B16): a live component frame's marker gains an optional `data-meru-text` attribute. The harness address for a component is `__taksha/harness?file=<file>&text=<encoded>` when it is set. `engine/harness/index.ts` reads `text` from its own URL and, when it is set and not empty, uses it as the default `children` instead of the component name. The inspector of a live component frame shows a "Default text" field; typing in it writes the marker's `data-meru-text` and reloads the frame. Empty means the component name (today's behavior).
- Open file (B17): when a live frame is selected or created, the page posts `{ type: 'live-open-file', live }` (no reference). Meru opens the target file in a code-window tab without raising it or taking the focus from the canvas.
- Size switch (B18): the inspector and the title bar of a live frame show the size switch. It writes the frame's width and height and the marker's `data-meru-width` (`natural` → the chosen number, Custom → `fitted`), through the same frame edit path as the natural-size fit.

#### 4. Meru: the link (in `crates/winc-app`)

- `src/app/canvas.rs`: `PageMessage` gets `LiveSelect`, `LiveOpen`, `LiveDesign`. `accepts` takes them only from the main frame with the server origin (B14). `Canvas::event` returns `Followup::Live(LiveRequest)`.
- New file `src/app/design/live.rs`:
  - `App::canvas_select(live, ref)`: makes sure that `ref.file` is inside the Svelte project (B9). Then it sets Design mode, the breakpoint (B5: 1280 → Desktop, 768 → Tablet, 390 → Mobile, other → Fit), and the target (`navigate_design_route` or `select_design_component`), sets `selected_ref`, sends `inspect.at`, and keeps `DesignState::pending_canvas_select`. When the Design view bridge sends `ready` for that target, `handle_design_bridge_message` sends `select` and `reveal` for the reference (`push_design_select_and_reveal`). If the target is already live and ready, it sends them at once. It does not raise the code window (B5).
  - `App::canvas_open(live, ref)`: `jump_to_design_ref`, and raise the window (B8).
  - `App::canvas_design(live)`: does B5 without a selected element, and brings the code window to the front (B12).
- The canvas window does not come to the front on select, and the keyboard focus stays in the canvas window.

### Risks and mitigations

- The Doop page is the parent of the live iframe, so the app in it can post to the page. The page relays only `select` and `dblclick` from a live iframe it holds, and Meru takes only references inside the Svelte project (B9, B14).
- A select while Design view is loading may arrive before the target is ready. The pending select is sent on `ready` of that target.
- The handler in the bridge that takes host commands answers only from `window.parent`: the Doop page is the iframe's parent, so the page sends the commands.

### Testing and validation

No test uses mocks. Engine tests run the real daemon and the real `vite dev` of `packages/rta-ui`. Doop tests run the real Doop server. The automated WebKit check uses the real Doop server that Meru's own code starts and the real dev server of the real daemon.

| Behavior | Check |
| --- | --- |
| B1, B2, B3, B4 (bridge in an iframe) | Engine e2e test in Chromium: a parent page holds two iframes of the dev server. A click in one posts `select` to the parent with the reference of the clicked element. `select {ref: null}` from the parent clears the outline in the other. A `setTool` of `preview` lets a click reach the app. |
| B3, B11, B12 | Doop browser test: Interact has a check mark, is off for a new frame, is not saved, and sends `setTool`. Open in Design view posts `live-design`. |
| B14, B9 | Rust tests in `app/canvas.rs`: the new messages parse, `accepts` refuses them from an inner frame and from another origin, and a reference outside the Svelte project does nothing. `cargo test -p winc-app --lib canvas`. |
| B5, B7, B8, B12 | Rust tests in `app/design/live.rs`: `canvas_select` sets Design mode, the breakpoint (1280, 768, 390, and Fit for 500), the route or the component, `selected_ref`, and an `inspect.at` request. The pending select goes out on `ready` of that target. `canvas_open` opens the file at the line. `cargo test -p winc-app --lib design`. |
| B16, B18 | Doop browser test: the "Default text" field rewrites the marker and reloads the frame, and the harness shows the custom text (real engine, real harness). The size switch resizes the frame and writes `data-meru-width`. |
| B17 | Rust test: `live-open-file` opens the target file in a code-window tab without focus. |
| B19 | Doop test: clicking a width does not close the picker or make a frame; the hint line is present. |
| B1 to B15, end to end | Automated WebKit check (described above) and the live check in the product part. |
| All | The checks of the program README for `engine/` and for `crates/winc-app`, and in `apps/doop`: `bun run typecheck`, `bun run lint`, `bun run build`, the new and changed test files, and `tests/meru*.server.test.ts`. |

Red-green: in the Verify step, the agent runs the `accepts` tests without the new rule (they fail on the inner frame), and `canvas_select` without the file check (it fails on a reference outside the project).

### Parallelization

Two parts can run in parallel after one shared step:

1. First: the message contract (`live-select`, `live-open`, `live-design`, `setTool`) is written into `src/lib/meruBridge.ts` and `app/canvas.rs` as types only.
2. Then in parallel: the Doop agent (section 1 and its tests, owns `apps/doop`) and the Meru agent (section 2 and its Rust tests, owns `crates/winc-app`).
3. Last: the WebKit check and the live check.

### Follow-ups

- An inspector in the canvas window itself, so that the code window does not have to be in Design mode.
- A selection in Design view shows on the live frames of the same target.
- Dynamic routes with a real address, comments, export, and Play for live frames.
- X-02 (frames as files): decide whether live frames are written as files.
- A "Design: Add to Canvas" command in Design view for the page or component that it shows.
