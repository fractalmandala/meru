---
title: Live frames of the Svelte app on the canvas
type: spec
sprint: "006a"
backlog: X-03
status: approved
created: 2026-12-24
updated: 2026-12-25
---

# Live frames of the Svelte app on the canvas

## Product

### Summary

The canvas window gets a new kind of frame, the live frame. A live frame shows one page or one component of the project's running Svelte app. It uses the same `vite dev` server and the same design engine as Design view, and it updates by itself when a source file or a style changes. The user puts many live frames on one board: pages, components, and the same page at several widths. The picking and showing of live frames is this sprint. Selecting an element inside a live frame and editing it through Meru is sprint 006b. The code stays the source of truth.

### Terms

- Live frame: a canvas frame that shows a page or a component of the running app. It holds no design HTML of its own.
- Static frame: a frame of Doop as before. Its HTML is the design.
- Design session: the design engine process and its `vite dev` server that a code window runs for Design view.
- Target: what a live frame shows. It is a page (a route, for example `/about`) or a component (a `.svelte` file, for example `src/lib/components/button/ButtonRoot.svelte`).
- Svelte project: the folder of the Svelte app inside the Meru project folder, for example `ui` in `apps/fracta`. The Meru project folder itself can be the Svelte project.
- Code window of the canvas: the code window that has the canvas's project folder open (sprint 005, B11).

### Behavior

#### Part A: make live frames

1. In Meru's canvas window, the bottom toolbar of the canvas has a "Live frame" button. The button is not there when Doop runs outside Meru.
2. "Live frame" opens a picker. The picker has a search field, a "Pages" list, a "Components" list, and a row of width choices: 1280, 768, 390, and "All three". The components list also has the width choice "Natural", and it is the default for components. 1280 is the default for pages.
3. The picker gets its lists from the design session of the code window of the canvas. Each page shows its route. Each component shows its name and its folder (as Design view shows them).
4. While the design session starts, the picker shows "Starting the dev server…". If the session fails, the picker shows the error text and Try Again.
5. A page with a dynamic route (for example `/blog/[slug]`) is in the list but cannot be picked. Its row says "Needs a real address".
6. A pick makes one live frame. "All three" makes three live frames of the same target, at 1280, 768, and 390, in one row, left to right, with a gap of 80 canvas pixels.
7. New live frames go to a free place on the open page of the canvas, to the right of the existing frames, in the same way that Doop places a new frame. The canvas scrolls to show the new frames and selects them.
8. The width of a live frame is its viewport width. The default heights are 800 for 1280, 1024 for 768, and 844 for 390. A component frame at "Natural" takes the natural size of the component (with the harness margin) when it loads for the first time. After that, the frame keeps the size that the user gives it.
9. The name of a live frame is its target and its width: "/about · 768", or "Button · 390", or "Button" for "Natural". The user can rename it. A rename does not change the target.
10. A live frame shows a small "Live" badge next to its name on the canvas.

#### Part B: what a live frame shows

11. A live frame shows the real app from the dev server of the design session, at its target. It is the same app that Design view shows, with the same styles, fonts, data, and scripts.
12. A component frame shows the component alone, as Component mode of Design view shows it (the component harness).
13. Live frames update by themselves when a `.svelte` file or a style of the app changes. This includes unsaved changes in an open tab of the code window, as Design view shows them today.
14. While the dev server starts, each live frame shows "Starting the dev server…" in its box. When the server is live, the frame loads.
15. If the design session fails, each live frame shows the error text and Try Again. Try Again starts the session again, as Retry in Design view does.
16. If the dev server restarts (for example after Retry in Design view), each live frame shows "Starting the dev server…" and then loads again from the new server. The user does not have to do anything.
17. If no code window has the canvas's project folder open, each live frame shows "Open <folder> in Meru to run this live frame."
18. If the design session runs another Svelte project of the same folder (for example Design view followed a file into another nested project), a live frame of the first project shows "This live frame belongs to <project>." with a Switch button. Switch opens that project in the design session of the code window.
19. If a component of a component frame does not mount, the frame shows the harness error card, as Component mode does.
20. If the target of a live frame is gone (the page or the file was removed), the frame shows "This page or component is not in the project any more." The frame stays on the canvas until the user deletes it.
21. A live frame can navigate inside the app (for example with a link). The frame's target does not change. Reload in the frame menu (B33) goes back to the target.
22. Meru starts no design session for a canvas that has no live frame and for a picker that was never opened. This is the same rule as B2 of sprint 005.
23. The design session belongs to the project, not to the canvas. Closing the canvas window does not stop the dev server. The live frames come back at once when the canvas opens again.
23a. The code window's footer strip shows a green light while the dev server of the project runs. Clicking the light stops the server. The light turns grey when it is stopped.
23b. The server stops when Meru quits, and after an idle timeout: when no canvas window is open for 15 minutes, the light shows "idle, stops in N min" and the server stops. The timeout is a setting, and it can be turned off.
24. The Vite error overlay on a page of the app in a live frame stays as design view has it. On the component harness page, the harness shows its own error card, and the Vite overlay is hidden there.

#### Part C: Doop's own editing, the menu, and the rest

25. Doop's own HTML editing is off for a live frame. A double-click does not enter Doop's text or element editing. The inspector of the canvas shows only the name, the place, and the size of a live frame. "Edit the HTML", element selection inside the frame by Doop, image and style tools, and frame versions are not offered.
26. The Comment tool does not place a comment on a live frame. Export, Copy as PNG, and Play (prototype) do not include live frames in this sprint.
27. Static frames work as before. Doop's HTML editing, comments, export, versions, and Play for static frames do not change.
28. The frame menu (right-click) of a live frame has: Reload and the usual frame items that act on the frame box: Rename, Duplicate, Copy, Paste, Hide, Lock, Delete, and the stacking order items. (Interact and Open in Design view come in sprint 006b.)
29. Duplicate and Copy and Paste make another live frame with the same target and size.
30. Live frames are saved in the canvas, as static frames are. When the user closes and opens the canvas window, or quits and starts Meru, the live frames are in the same place with the same size and target, and they load again from the dev server.
31. Where Doop shows a frame without running it (canvas thumbnails, and Doop in an ordinary browser), a live frame shows a plain card: "Live frame · <target>".
32. Design view works as before when the canvas is closed. Its Page and Component modes, breakpoints, tools, inspector edits, and follow of the active file do not change. A switch between Page and Component mode no longer restarts the dev server (see the technical part), so it is faster.
33. The canvas window still takes messages only from its main frame (fix round 1 of sprint 005). A live frame cannot send a message to Meru by itself. Its messages go through the canvas page, and Meru accepts only `live-start`, `live-retry`, and `live-switch` in this sprint.

## Technicals

### Context

Paths in Meru (`apps/meru`) at commit `25a8300`, and in the personal Doop (`apps/doop`) at commit `c170436`.

- Design session: `crates/winc-app/src/app/design.rs`. `DesignState` (line 714) is per code window. It holds the daemon client, the project info (`pages`, `components`), the status (`Starting`, `Live { url, port }`, `Error`), the sub-mode, the route, the component, and the breakpoint. `ensure_design_session` (line 1081) starts the daemon and sends `project.open`. `start_design_dev_server` (line 1629) sends `dev.start`. `design_draft_tick` sends `draft.sync` for changed open buffers while the daemon runs.
- Engine: `engine/daemon.ts`. `dev.start` (line 281) always stops the running dev server and starts a new one. Only Component mode passes `marks.harness`, so a Page mode server has no component harness. `engine/orchestrator/dev.ts:79` turns the Vite error overlay off when the harness is on. `startDevServer` picks a new free port on each start (`http://localhost:<port>`). Drafts reach the dev server through the daemon's overlay server and `/__surface/invalidate`; the overlay token lives as long as the daemon does.
- Bridge: `engine/bridge/browser.ts`. In an `<iframe>` without the `meruSurface` handler, the bridge posts `{__surface: true, frame, t, …}` to `window.parent` (line 192), and it takes host commands only from `window.parent` (line 814). The frame name comes from `?fsframe=`, then `window.name`. The harness (`engine/harness/index.ts`) posts the same way (line 208), with the frame name `harness`, and opens `?file=<rel>` in single mode (line 611).
- Canvas window: `crates/winc-app/src/app/canvas.rs`. `parse_message` (line 77) and `accepts` (line 108) take `ready`, `title`, and `key` only from the main frame with the server origin. `Canvas::event` (line 864) returns a `Followup` for the application layer. `crates/winc-app/src/winc/canvas.rs`: `canvas_event` (line 89), `canvas_code_window` (line 160), and `sync_canvas` (line 221), which runs after each event and pushes the look to the page.
- Doop: frames are sandboxed `srcdoc` iframes (`src/components/frame/FrameSurface.tsx:223`) that a runtime fills with HTML. `src/components/FrameView.tsx` joins the surface, drag, selection, editing, and comments hooks. The frame model is `shared/types.ts:13` (`Frame.html` is text, no kind field). The page's policy `server/routes/static.ts:9` allows `http://127.0.0.1:*` and `http://localhost:*` (sprint 005), so an iframe of the dev server can load. `src/lib/meruBridge.ts` is the page side of `meruCanvas`. Tools and the bottom toolbar: `src/lib/tools.ts`, `src/components/Stage.tsx`. Frame menu: `src/components/FrameContextMenu.tsx`, `src/components/frame/useFrameMenu.tsx`.

### Proposed changes

#### 1. Engine: one dev server for pages and components

- `dev.start` always passes `marks.harness` (folder `src`, as Component mode does now). The same server serves the app routes and `/__taksha/harness`.
- If a dev server runs for the open project, `dev.start` does not restart it. It returns the URL for the asked mode, route, or component on the running server. `project.open` and `dev.stop` still stop it. The overlay token and URL stay as they are, so unsaved drafts keep reaching the running server.
- `orchestrator/dev.ts` keeps the project's own `server.hmr.overlay` for the app pages. `harnessHtml` hides the Vite error overlay on the harness page only (`vite-error-overlay { display: none }`), because the harness shows its own error cards (B24). A page of the app keeps the overlay that its own `vite.config` gives it.
- No change to the bridge or to the wire protocol. `meru-design` does not change.

One shared server is chosen over a second server for the canvas. A second server would double memory and would not see the unsaved drafts of the code window (B13).

#### 2. Doop: the live frame (in `apps/doop`)

- `shared/liveFrame.ts`: the marker of a live frame. A live frame is an ordinary Doop frame whose `html` is one element:
  `<div data-meru-live="page|component" data-meru-project="<svelte project, relative to the Meru folder>" data-meru-target="<route or file>" style="…">Live frame · <target></div>`.
  `liveFrameHtml(target)` writes it, and `parseLiveFrame(html)` reads it (and returns `null` for any other HTML). The text inside is the plain card of B31. No database change is needed.
- `src/components/frame/LiveFrameSurface.tsx`: used by `FrameView` when `parseLiveFrame(frame.html)` is not `null`. It reads the shared state that Meru pushes with `window.__meru.setLive(state)` and renders:
  - `live`: `<iframe src="<origin><route>" name="<frame id>" sandbox="allow-scripts allow-same-origin allow-forms">` for a page, or `<origin>/__taksha/harness?file=<file>` for a component. The iframe is in another origin (the dev server), so `allow-same-origin` gives it its own origin only. It sends `init` and `setZoom` to the bridge in its iframe with `postMessage`, because the canvas page is the parent of the iframe.
  - `starting`, `error`, `no-window`, `other-project` (with the Switch button), `gone`: the texts of B14, B15, B17, B18, B20.
- `FrameView.tsx` and the editing hooks: for a live frame, no Doop element editing, no probe, no comments, and the inspector shows only name, place, and size (B25). Export, versions, and "Edit the HTML" are hidden for a live frame (B25, B26). Reload is in the frame menu (B28).
- `src/components/LiveFramePicker.tsx` and a "Live frame" button in the bottom toolbar of `Stage.tsx`, shown only when `inMeru()` (B1 to B9). It makes frames with `api.createFrame` and the marker.
- `src/lib/meruBridge.ts`, the messages of this sprint:
  - Meru to page: `window.__meru.setLive(state)`. `state` is `{ state: 'idle' | 'starting' | 'live' | 'error' | 'no-window' | 'other-project', project, wantedProject, origin, pages, components, error }`.
  - Page to Meru: `{ type: 'live-start', project? }` when the picker opens or a live frame shows. `project` is absent before the first session.
  - Page to Meru: `{ type: 'live-retry' }` and `{ type: 'live-switch', project }` for the buttons of B15 and B18.

#### 3. Meru: the live state (in `crates/winc-app`)

- `src/app/canvas.rs`: `PageMessage` gets `LiveStart`, `LiveRetry`, and `LiveSwitch`. `accepts` takes them only from the main frame with the server origin, as `ready` (B33). `Canvas::event` returns a new `Followup::Live(LiveRequest)`. `Canvas::set_live(LiveState)` runs `window.__meru.setLive(…)` with `eval_js` when the page is ready and the state changed, as `sync_mode` does for the look.
- `src/winc/canvas.rs`: `canvas_event` gives `Followup::Live` to the code window of the canvas (`canvas_code_window`). If there is none, the canvas gets `no-window` (B17). `sync_canvas` reads the live state of that code window (`App::canvas_live_state`) and calls `Canvas::set_live`. When the canvas window closes, it asks the code window to stop a session that it started only for the canvas (B23).
- New file `src/app/design/live.rs`:
  - `App::canvas_live_state()`: the status, the Svelte project relative to the open folder, the origin of the `Live` URL, the pages, and the components.
  - `App::canvas_live_start(project)`: `ensure_design_session`, then `start_design_dev_server` when the project info arrives, also in Code mode. It sets `DesignState::started_for_canvas` when the session was not running.
  - `App::canvas_switch(project)`: `project.open` for that Svelte project (B18).
  - `live-retry` runs `retry_design`.

### Risks and mitigations

- A dev server that keeps running with no canvas open uses memory and CPU. The idle timeout (B23b) limits this.
- Each live frame runs a full copy of the app, with its own HMR connection. Many frames use memory. Doop already parks far-off frames without a reload. The live check uses four frames, and the report notes the memory use with eight.
- Doop's storage can rewrite frame HTML (for example element ids). `parseLiveFrame` reads only the three `data-meru-*` attributes of the first element, and the server test makes sure that the marker survives a save and a restart.
- A cross-origin iframe inside a scaled canvas in WebKit: the outline sizes of the bridge use `setZoom`, and the live check looks at all three widths.
- Design view behavior changes in one place: a Page and Component switch no longer restarts the dev server, and Page mode now runs a server with the harness. The existing Design tests and both existing e2e files must pass without changes, and the new e2e file checks that a draft reaches both a page and the harness on the same port (B13).
- The Doop page is the parent of the live iframe, so the app in it can post to the page. In this sprint the page relays no element reference to Meru, only `live-start`, `live-retry`, and `live-switch`.

### Testing and validation

No test uses mocks, fake processes, or written copies of a program's output. Engine tests run the real daemon and the real `vite dev` of `packages/rta-ui`. Doop tests run the real Doop server. The automated WebKit check uses the real Doop server that Meru's own code starts (`crates/meru-canvas/examples/serve.rs`) and the real dev server of the real daemon.

| Behavior | Check |
| --- | --- |
| B11, B12, B16, B24 (engine) | New `engine/e2e/live-frames.e2e.mjs`, added to `npm run test:e2e`: `dev.start` in Page mode serves `/` and `/__taksha/harness`. A second `dev.start` in Component mode returns the same port without a restart. The harness page hides the Vite overlay, and a page keeps its own overlay setting. |
| B13 (drafts) | Same e2e test: `draft.sync` of a changed `.svelte` file reaches a page and the harness on the same running server by HMR, without a server restart. |
| B1 to B10, B29, B30, B31 | Doop tests: `tests/liveFrame.test.ts` (write and read the marker, and `null` for other HTML), `tests/meruLive.server.test.ts` (a live frame made through the frame API with the secret comes back unchanged after a server restart, and a duplicate keeps the marker), and a browser test of the picker and the "Live" badge against the real server. |
| B14 to B20, B25 to B27 | Doop browser test: a live frame shows each state for each `setLive` state, has no Doop editing, comments, export, or "Edit the HTML", and a static frame keeps them. |
| B17, B18, B22, B23 | Rust tests in `app/design/live.rs` with the real daemon and `packages/rta-ui`: no session before `live-start`, a session after it in Code mode, a stop on canvas close only when `started_for_canvas` and not in Design mode, `no-window` without a code window, and `canvas_switch` sends `project.open`. |
| B15, B16 | Rust tests: `canvas_live_state` follows the status (`starting`, `live` with the origin, `error`), the origin changes after a restart, and `live-retry` runs `retry_design`. |
| B33 | Rust tests in `app/canvas.rs`: the new messages parse, and `accepts` refuses them from an inner frame and from another origin. `cargo test -p winc-app --lib canvas`. |
| B1 to B33, end to end | Automated WebKit check (Playwright binding `meruCanvas`, Meru's exact `setLive` script) and the live check in the product part. |
| All | The checks of the program README for `engine/` and for `crates/winc-app` (tests, clippy, and the `rustfmt` count for each changed Rust file). In `apps/doop`: `bun run typecheck`, `bun run lint`, `bun run build`, and the new and changed test files with `npx vitest run <files>`, plus `tests/meru*.server.test.ts`. |

Red-green: in the Verify step, the agent runs `live-frames.e2e.mjs` without the `dev.start` change (it fails on the port), and the `accepts` tests without the new rule (they fail on the inner frame).

### Parallelization

Two parts can run in parallel after one shared step:

1. First, in sequence: the message contract (`setLive`, `live-start`, `live-retry`, `live-switch`) is written into `src/lib/meruBridge.ts` and `app/canvas.rs` as types only.
2. Then in parallel: the Engine agent (section 1 and `live-frames.e2e.mjs`, owns `engine/`), the Doop agent (section 2 and its tests, owns `apps/doop`), and the Meru agent (section 3 and its Rust tests, owns `crates/winc-app`).
3. Last: the WebKit check and the live check, after all three are done and `apps/doop` is built.

### Follow-ups

- Sprint 006b: select an element inside a live frame and edit it through Meru; Interact; Open in Design view.
- An inspector in the canvas window itself, so that the code window does not have to be in Design mode.
- Dynamic routes with a real address, comments, export, and Play for live frames.
- X-02 (frames as files): decide whether live frames are written as files.
- A "Design: Add to Canvas" command in Design view for the page or component that it shows.
