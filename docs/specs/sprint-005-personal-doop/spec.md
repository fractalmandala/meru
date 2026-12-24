---
title: Meru Canvas, a personal Doop built into Meru
type: spec
sprint: "005"
backlog: X-01
status: approved
created: 2026-12-24
updated: 2026-12-24
---

# Meru Canvas, a personal Doop built into Meru

## Product

### Summary

Meru and the user's personal copy of Doop become one product. Doop is an open-source design canvas, and its frames are real HTML. This sprint makes the personal copy at `/Users/amrit/fractaldesign/apps/doop` a single-user, local, part of Meru: Meru starts it, shows it in a second Meru window, gives it Meru's look, keeps its data with Meru's data, and stops it when Meru quits. It is the first of three sprints. Sprint 006 (X-02) keeps the frames as HTML files in the project, synced both ways, and puts the same agent session in both windows. Sprint 007 (X-03) converts code to design and design to code, for Svelte and for Rust GPUI.

The user decided on 2026-12-24: Meru and the personal Doop are one unit. The canvas window is a Meru window, not the Doop desktop app. One agent works in both windows through files, so Doop needs no MCP server.

### Terms

- Personal Doop: the copy of Doop in `apps/doop`, with its own git repository. Upstream is `kgoedecke/doop` 0.19.0, under the AGPL-3.0 license.
- Canvas server: the Node process of the personal Doop. It serves the web app, the API, and the live updates.
- Canvas window: the second Meru window that shows the canvas.
- Project canvas: the Doop canvas that belongs to one Meru project folder.

### Behavior

#### Part A: one app, one lifecycle

1. The user never starts, stops, or signs in to Doop. Meru does it.
2. Meru starts the canvas server when the canvas window opens for the first time in a Meru session. Meru does not start it before that, so a Meru session that never shows the canvas uses no extra memory.
3. The canvas server listens only on `127.0.0.1`, on a free port that Meru picks. Another program that holds a port never blocks the start.
4. When the last Meru window closes, or the user quits Meru (⌘Q), the canvas server stops. If Meru stops without cleanup (a crash or a force quit), the canvas server notices within a few seconds and stops too. No canvas server stays behind.
5. While the canvas server starts, the canvas window shows "Starting the canvas…" in Meru's style. If the start fails (Node missing or too old, the copy not found, the server exits), the canvas window shows the error and the last lines of the server log, with Try Again.
6. If the canvas server stops while Meru runs, the canvas window says so and offers Restart. Unsaved work is not lost, because Doop saves each change as it happens.

#### Part B: one window family

7. "Canvas: Open" in the Command Palette, in the View menu, and the shortcut ⌘⇧D open the canvas window, or bring it to the front.
8. The canvas window is a Meru window: it is in the Window menu, ⌘` moves between it and the code windows, ⌘W closes it, and ⌘Q quits Meru with all its windows. There is one Dock icon.
9. Meru remembers the size and position of the canvas window, and whether it was open. If it was open when Meru quit, it opens again at the next start.
10. Meru's menu commands work while the canvas window is in front: the Command Palette, Quick Open, Settings, ⌘⌥B, ⌘J, and the others in the menus. Keys that the canvas uses itself (for example ⌘Z, ⌘C, ⌘V, the tool keys, and Delete) go to the canvas when the canvas has the focus.
11. A command that needs a code window (for example Quick Open) brings the code window of the same project to the front and runs there.

#### Part C: one project, one canvas

12. Each Meru project folder has one project canvas. The first time the user opens the canvas window for a project, Meru makes its canvas, named after the folder. After that, the same canvas opens.
13. When the user switches to a code window of another project and opens the canvas window, it shows the canvas of that project.
14. Meru keeps the link between a project folder and its canvas in its own state. Moving or renaming the folder on disk loses the link; the old canvas stays in the canvas list of the canvas window.
15. The canvas window can still show the list of all canvases, so the user can open any canvas.

#### Part D: one look

16. The canvas window follows Meru's light or dark mode, and changes at once when Meru's mode changes.
17. The title bar of the canvas window has Meru's style and shows "Canvas — <project name>".

#### Part E: one data home

18. The canvas server keeps its database and uploads in `~/Library/Application Support/meru/doop`. The folder `apps/doop/data` is not used.
19. Nothing of the canvas data goes into the project folder in this sprint. (Sprint 006 adds the frames as HTML files.)

#### Part F: the personal Doop (in `apps/doop`)

20. Only Meru can sign in. Meru gives the canvas server a secret at start. The canvas window opens a sign-in address with that secret, and the server signs the one owner in. Another program on the computer that does not know the secret gets no session. The owner never sees a sign-in form, a sign-up form, or a password.
21. Doop's own agent is gone: no prompt bar, no agent chat, no agent cards or roles, no model accounts, no "connect a model" settings, and no server code that calls a model to design. Comments with an `@mention` do not start a design.
22. Multiplayer is gone: no share dialog, no share links, no guest links, no invites, no other people's cursors or avatars, no follow mode, no team or seat settings, no plans or billing, no admin or community pages, and no email. The live updates of the owner's own canvas stay.
23. The integrations are gone: Slack, Linear, Meta Ads, the PostHog insights integration, automations, and the Integrations page.
24. The agent protocols are gone: the MCP server (`/mcp`), its OAuth and consent pages, the `.well-known` documents, the Connect AI dialog, the editor and browser extensions, and the `doop` command-line tool.
25. The cloud parts are off: no analytics, no mail, no object storage, no durable actors, no desktop update check. The canvas server and the canvas window contact no host other than `127.0.0.1`, at start and while the owner edits. Features that need an outside service (stock photos, logos, web import) say that they are not available. They do not fail silently.
26. The Doop desktop app (`apps/doop/desktop`) is removed from the copy.
27. These stay and work: the canvas editor, frames, pages, prototypes and Play, comments, layers, style guides and design memory, frame versions, exports (PNG, JPG, PDF), and frame screenshots through the local Chrome.
28. The frame API stays for Meru (sprint 006): `/api/v1/frames/...` and `/api/v1/canvases/.../frames`, with `If-Match` against lost updates, and the frame screenshot route. It accepts the secret of B20 as `Authorization: Bearer <secret>`, from `127.0.0.1` only.
29. The checks of the copy pass: `bun run typecheck`, `bun run lint`, and `bun run test`. Tests of removed features are removed with them.
30. `apps/doop/NOTICE` says that this is a personal copy of Doop under the AGPL-3.0 license, where it came from, and what was removed.

## Technicals

### Context

Paths in `apps/doop` unless the path says otherwise. The copy is commit `b974eb1` (upstream 0.19.0). Node is 26.15.1 (Homebrew), as Doop requires. `bun install` passes.

- Doop server start: `server/index.ts`. Routes: `server/app.ts:createApp`. Events: `server/wiring.ts`. Integrations: `server/extensions.ts:166-173`, `src/integrations/index.tsx:119-124`. Data folder: under the working folder (`data/`).
- Doop's agent: `server/resident*`, model accounts, custom agents, `routes/cards.ts`, `routes/modelAccounts.ts`. `server/actions/effects.ts:68-74` `kickResident()` starts it. Browser: `PromptBar.tsx`, `AgentChat.tsx`, `ModelAccount.tsx`, the Agent pane of `src/pages/Settings.tsx`. `compactResident.ts` is frame storage and stays. `actions/tasks.ts`, `taskLog.ts`, and `realtime/presence.ts` stay because other code uses them.
- Multiplayer: `server/realtime/*` (the live updates), `presence.ts`, the access checks, and the workspace tables stay (one owner, one workspace). The edges go: `canvasShares.ts`, `canvasPeople.ts`, `routes/canvasMembers.ts`, `commentNotifications.ts`, `mailer.ts`, `billing.ts`, `admin.ts`, `community.ts`, guest links (`realtime/join.ts:82-149`, `App.tsx:182-196`), and in the browser `ShareModal`, `PeerAvatars`, `Cursors`, `FollowFrame`, the team dialogs, and the plan pages.
- Integrations: the extension lines and the folders `server/linear`, `server/slack`, `server/posthog` and their browser folders; `server/meta.ts`, `integrations.ts`, `automations.ts`; pages at `App.tsx:240-247` and their rail items.
- Agent protocols: `server/mcp*`, `routes/mcp.ts`, the consent routes, `cli/`, `vscode-extension/`, `cursor-plugin/`, `claude-extension/`, `chatgpt-plugin/`, `chrome-extension/`, the Connect AI dialog. The `/api/v1` frame endpoints check bearer keys through `server/agentKeys.ts`.
- Cloud: the actors code stays dormant (20 core files import it, and it is off without `DURABLE_ACTORS_CONTROL_PLANE_URL`). `server/analytics.ts:capture` and `src/lib/posthog` become functions that do nothing. Storage stays on disk without `BUCKET`.
- Sign-in: better-auth with email and password (`server/auth.ts:501`). `scripts/local/index.ts` and `src/lib/localSignIn.ts` show how a local session is made.
- Meru: `crates/winc-app/src/macos/webview.rs` hosts a `WKWebView` in a winit window (`DesignWebView`: `new`, `set_frame`, `load_url`, `eval_js`, script messages to Rust). `crates/meru-design/src/node.rs` finds Node (`resolve_node`) and the engine folder (`resolve_engine_dir`: explicit path, `MERU_ENGINE_DIR`, `Contents/Resources/engine`, the source checkout). `meru-design/src/client.rs:35-60` starts Node in its own process group. Window menu: `crates/winc-app/src/macos/window_menu.rs`. Light and dark: Meru's theme mode in `winc-config`.

### Proposed changes

1. Doop, start contract: the canvas server reads `MERU_DOOP_PORT`, `MERU_DOOP_DATA` (data folder), `MERU_DOOP_SECRET`, and `MERU_PARENT_PID` from its environment. It binds `127.0.0.1:<port>`, keeps data in the data folder, and exits when the parent process is gone (checked every 2 seconds, as the Design engine's wrapper does).
2. Doop, sign-in: at boot, make sure the owner account exists (`auth.api.signUpEmail`, random password stored in the data folder). `GET /meru/sign-in?secret=…` checks the secret, signs the owner in on the server, sets the session cookie, and goes to the page in `next`. The secret is also a bearer key for `/api/v1`. All of it answers only on loopback.
3. Doop, theme: `GET /meru/theme?mode=light|dark` is not needed: Meru calls `window.__meru.setMode(mode)` with `eval_js`, and a small module in the web app sets Doop's theme. The web app sends `ready`, `key`, and `title` messages to Meru through `window.webkit.messageHandlers.meruCanvas`.
4. Doop, removal in this order, with `bun run typecheck` after each step: stub `kickResident`, `capture`, and `posthog`; unmount the routes and browser pages; delete what `knip` reports as unused; remove tables that only removed code used, with a new migration; delete `desktop/` and the agent-protocol folders.
5. Doop, build: `bun run build` makes the web app, and the server serves it in production mode. Meru starts `node server/index.ts` with `NODE_ENV=production` in the Doop folder.
6. Meru, a new crate `meru-canvas`: finds the Doop folder (config key `canvas.doopPath`, then `MERU_DOOP_DIR`, then `Contents/Resources/doop`, then `/Users/amrit/fractaldesign/apps/doop`), finds Node with `meru-design`'s `resolve_node`, picks a free port, makes the secret, starts the server in its own process group, waits for `/api/locale-config`, keeps the last 200 log lines, and kills the group on drop.
7. Meru, `crates/winc-app/src/app/canvas.rs`: the canvas window. It is a winit window that holds one `WKWebView` (the same host as `DesignWebView`) filling the window. It handles `CanvasOpen`, the window state in `state.json`, the project-to-canvas map in `state.json` (`canvasByProject`), the mode change, and the script messages. Keys: the web app forwards a key that has the Command key and that Doop does not use, as a `key` message, and Meru runs the action that its keymap gives.
8. Meru, actions and menus: `CanvasOpen` (⌘⇧D, View menu, Command Palette). The Window menu lists the canvas window.

### Changes during implementation

- The Mode menu item "Toggle Code / Design" moves from ⇧⌘D to ⌥⇧⌘D. The Mode menu items have native key equivalents, and the menu bar takes them before Meru's keymap. With ⇧⌘D on that item, "Canvas: Open" (B7) can never run.
- Decision (user, 2026-12-24): "Canvas: Open" uses ⌘Y, a Command key with one other key, instead of ⇧⌘D. ⌘Y is free in Meru's keymap, in macOS, and in the canvas page. "Toggle Code / Design" goes back to ⇧⌘D. The Mode menu gets a "Canvas" item with ⌘Y. The top bar pill becomes `Code | Design | Canvas`: a click on "Canvas" opens the canvas window, so the canvas is not keyboard-only. This replaces the key of B7 and the ⌥⇧⌘D change above. Commit: see `git log` for "feat: Canvas on ⌘Y and in the top bar pill".
- B16 and B17 have no Rust test with a real `WKWebView`, because a `WKWebView` needs a window on the screen. A Rust test checks that Meru sends the mode when the page is ready and again on each change. A headless check runs the page in WebKit (Playwright) against a canvas server that Meru's own code starts (`crates/meru-canvas/examples/serve.rs`), and runs Meru's exact `setMode` script. The live check (L1 step 6) checks the real window.
- The Edit menu items (Undo, Redo, Cut, Copy, Paste, Select All), when the user picks them with the pointer while the canvas window is in front, go to the `WKWebView` as the standard `AppKit` actions. The keys ⌘Z, ⌘C, ⌘V, ⌘X, and ⌘A go to the canvas page first (B10).

Fix round 1 (after the first verification) added these changes:

- Messages from the canvas page (B10): Meru takes a message to the `meruCanvas` handler only from the main frame of the page. WebKit gives the handler to every frame, also to the frames of a canvas, and it has no way to give it to the main frame only. So Meru checks each message against the frame that sent it. The canvas page must have the origin `http://127.0.0.1:<port>` of the running server, and it can send only `ready`, `title`, and `key`. Meru's own pages have no address, so their origin is empty. They can send only `retry` and `restart`, with a nonce (a random value that Meru puts in each page that it shows). Meru ignores all other messages.
- The secret (B20): Meru gives the secret to the canvas server in a file, not in the environment. Just before the start, Meru makes a new file with mode `0600` in the folder `meru-start` (mode `0700`) of the data folder. Meru gives the path of the file in `MERU_DOOP_SECRET_FILE`. The server reads the file and deletes it at boot. The secret is not in the environment or the arguments of the server, not in the log, and not in `state.json`.
- The process group (B4): the test takes a real frame screenshot before it stops the server. Then the server's Chrome runs in the process group of the server, and the test makes sure that no process of the group remains after the stop.
- The last window: the canvas window counts as a window for `editor.quitOnLastWindowClose`. If the canvas window is open, closing the last code window does not quit Meru. Meru quits when the last window of either kind closes.

### Risks and mitigations

- Removing code from a 2,600-file project can break parts that stay. The order in step 4, the type checks, `knip`, and the full test suite catch most of it. The live check walks every kept feature of B27.
- Two kinds of windows in one winit event loop: the canvas window has no CPUI drawing. Every place in Meru that assumes "a window is a code window" must skip it. The tests cover the window list, ⌘`, and quit.
- Key routing between `WKWebView` and Meru can swallow or double a key. B10 and B11 are in the live check, key by key.
- AGPL-3.0: Doop stays a separate program that Meru starts. If Meru is published with Doop packed inside, the personal Doop's source must be published too.

### Testing and validation

No test uses mocks. Doop tests run the real server with a real database in a temporary folder. Meru tests start the real canvas server from `apps/doop`.

| Behavior | Check |
| --- | --- |
| B1 to B4, B18 | `meru-canvas` tests: start the real server on a free port with a temporary data folder, wait for the answer, check `127.0.0.1` only, drop the handle and check the process group is gone, kill the parent of a server started by a helper process and check the server stops. |
| B5, B6 | A test with a wrong Doop folder, and a test that kills the server, check the error state and the log lines. |
| B7, B8, B9, B11, B13 | Meru tests with the real app state: the action, the window list, the saved window state, and the project map. |
| B12, B14 | A test opens the canvas for a folder twice and gets the same canvas id. |
| B16, B17 | A test changes the mode and reads Doop's theme back with `eval_js`. |
| B20, B28 | Doop tests: sign-in with the right secret, with a wrong secret, and from a non-loopback address. A frame write through `/api/v1` with the secret, and a browser test that sees it live. |
| B21 to B26 | Tests check that the removed routes answer 404. A Playwright test checks that the prompt bar, share, avatars, Integrations, and Connect AI are not on the canvas page. |
| B25 | The server runs while a watcher records outgoing connections during start and a canvas edit. Only `127.0.0.1` is allowed. |
| B29 | `bun run typecheck`, `bun run lint`, `bun run test`. Meru: the program's Rust checks for the changed crates. |

Live check L1, in the real Meru window, with the user's real configuration:

1. Open `apps/fracta` in Meru. Press ⌘⇧D. The canvas window opens, shows "Starting the canvas…", then a canvas named "fracta", with no sign-in.
2. Draw a frame, edit text, add a page, and export a PNG.
3. Look for a prompt bar, share, avatars, integrations, Connect AI, and plans. None are there.
4. Press ⌘`: the code window comes to the front. Press it again: the canvas window comes back.
5. In the canvas window, press ⌘⇧P (Command Palette) and ⌘P (Quick Open). Press ⌘Z after an edit: the canvas undoes it.
6. Switch Meru to light mode and back. The canvas follows.
7. Close the canvas window and open it again: the same canvas, the same place.
8. Quit Meru with ⌘Q. Run `pgrep -fl "server/index.ts"`: nothing of the canvas server remains. Start Meru: the canvas window opens again, because it was open at quit.

### Parallelization

Part F (inside `apps/doop`) and the Meru parts (A to E) touch different repositories. One agent does Part F in the order of step 4. The Meru parts are done in sequence by a second agent: `meru-canvas`, then the window, then the commands, theme, and project map. They meet at the start contract of step 1 and the sign-in route of step 2, which come first.

### Follow-ups

- Sprint 006 (X-02): the frames of the project canvas as HTML files in the project, synced both ways; a frame screenshot as a file for the agent; the same agent session in a chat panel of the canvas window.
- Sprint 007 (X-03): code to design and design to code, for Svelte (with Fractalstyler) and for Rust GPUI.
- X-04: `cargo xtask dmg` packs the built personal Doop into `Meru.app/Contents/Resources/doop`, so one install has both. Until then, Meru starts the copy in `apps/doop`.
- The canvas follows Meru's theme colors, not only light and dark.
