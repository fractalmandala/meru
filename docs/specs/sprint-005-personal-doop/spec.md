---
title: A personal Doop in its own window, started from Meru
type: spec
sprint: "005"
backlog: X-01
status: draft
created: 2026-12-24
updated: 2026-12-24
---

# A personal Doop in its own window, started from Meru

## Product

### Summary

Doop is an open-source design canvas. Its frames are real HTML, and agents edit them through an MCP server. This sprint makes a personal, local, single-user copy of Doop at `/Users/amrit/fractaldesign/apps/doop`, opens it in the Doop desktop app as a second window, and lets Meru start it. It is the first of three sprints. Sprint 006 (X-02) keeps the frames of a canvas as HTML files that Meru syncs both ways, so Meru's agent edits designs with the same file tools that it uses for code, and it puts a chat panel in the Doop window that is the same session as Meru's Agent tab. Sprint 007 (X-03) converts code to design and design to code, for Svelte and for Rust GPUI. No MCP server is used: the user decided on 2026-12-24 that the one agent works through files.

### Terms

- Personal Doop: the copy of Doop in `apps/doop`, with its own git repository. Upstream is `kgoedecke/doop` 0.19.0, under the AGPL-3.0 license.
- Doop server: the Node process of the personal Doop. It serves the web app, the API, and the live updates on one port.
- Doop window: the Doop desktop app (a Tauri shell with Chromium) that shows the Doop server.
- Owner: the one user of the personal Doop.

### Behavior

#### Part A: the personal Doop (in `apps/doop`)

1. The Doop server listens only on `127.0.0.1`, port 4400. Another computer on the network cannot reach it.
2. The Doop server keeps its data (database, uploads) in `apps/doop/data`. Git ignores this folder.
3. At the first start, the Doop server makes one owner account. The owner never sees a sign-in form, a sign-up form, or a password. Opening the app on `127.0.0.1` signs the owner in.
4. The sign-in in B3 works only from this computer. A request from any other host gets no session.
5. Doop's own agent is gone: no prompt bar, no agent chat, no agent cards or roles, no model accounts, no "connect a model" settings, and no server code that calls a model to design. Comments with an `@mention` do not start a design.
6. Multiplayer is gone: no share dialog, no share links, no guest links, no invites, no other people's cursors or avatars, no follow mode, no team or seat settings, no plans or billing, no admin or community pages, and no email. Live updates of the owner's own canvas stay: a change by an external agent shows in the window at once, as a stream.
7. The integrations are gone: Slack, Linear, Meta Ads, the PostHog insights integration, automations, and the Integrations page.
8. The cloud parts are off: no analytics, no mail, no object storage, no durable actors, no desktop update check. With no environment variables set, the Doop server and the window contact no host other than `127.0.0.1`, at start and while the owner edits a canvas. Features that need an outside service (stock photos, logos, web import) show that they are not available. They do not fail silently.
9. These stay and work: the canvas editor, frames, pages, prototypes and Play, comments, layers, style guides and design memory, frame versions, exports (PNG, JPG, PDF), and frame screenshots through the local Chrome.
9a. The MCP server (`/mcp`), its OAuth and consent pages, the `.well-known` documents, the Connect AI dialog, the editor and browser extensions, and the `doop` command-line tool are gone. One agent works through files (sprint 006), so Doop needs no agent protocol of its own.
10. The frame API (`/api/v1/frames/...` and `/api/v1/canvases/.../frames`, with `If-Match` against lost updates) and the frame screenshot route stay. At start, the Doop server writes a local key to `data/local-key`, readable only by the owner. A request with that key in `Authorization: Bearer <key>` from `127.0.0.1` can read and write frames, and the change shows live in the Doop window. Meru uses this in sprint 006. The settings page for agent keys is gone.
11. Settings shows only what applies to one local user: appearance and the parts of the account that still work.
12. The checks of the copy pass: `bun run typecheck`, `bun run lint`, and `bun run test`. Tests of removed features are removed with them.
13. `apps/doop/NOTICE` (or the README) says that this is a personal copy of Doop under the AGPL-3.0 license, where it came from, and what was removed.

#### Part B: the Doop window

14. The Doop desktop app is built from `apps/doop/desktop` for macOS (the Chromium shell) with its address set to the personal Doop server.
15. The Doop window opens straight on the owner's canvases. It shows no server chooser and no sign-in.
16. The Doop window does not update itself and does not open `doop.design`.
17. If the Doop server is not running when the window opens, the window says so and offers Try Again.

#### Part C: Meru starts Doop

18. The Command Palette in Meru has "Doop: Open". It starts the Doop server if it does not answer, waits until it answers, and then opens the Doop window. If the Doop window is open already, it comes to the front.
19. The Doop server that Meru starts keeps running when Meru quits, so the Doop window keeps working. "Doop: Stop Server" in the Command Palette stops it.
20. Meru finds the personal Doop at `/Users/amrit/fractaldesign/apps/doop` and the Doop app at the path of the built `.app`. The configuration key `doop.path` in Meru's `config.json` can change the first one.
21. While the Doop server starts, the Meru status bar shows "Starting Doop…". If the start fails (for example, Node is missing, or the port is taken by another program), Meru shows the error with the last lines of the server log.
22. Meru never starts a second Doop server when one already answers on port 4400.

**Open question:** B19 keeps the Doop server running after Meru quits. The other choice is to stop it with the last Meru window, but then the Doop window loses its server. The proposed answer is B19.

## Technicals

### Context

Paths are in `apps/doop` unless the path says otherwise. The copy is commit `b974eb1` (upstream 0.19.0). Node is now 26.15.1 (Homebrew), as Doop requires. `bun install` passes.

- Server start: `server/index.ts`. Routes: `server/app.ts:createApp`. Event handlers: `server/wiring.ts`. MCP tools: `server/mcp.ts:79-99`. Integrations: `server/extensions.ts:166-173` and `src/integrations/index.tsx:119-124`.
- Doop's agent: `server/resident*`, the model-account and custom-agent files, `routes/cards.ts`, `routes/modelAccounts.ts`. `server/actions/effects.ts:68-74` `kickResident()` starts it. In the browser: `PromptBar.tsx`, `AgentChat.tsx`, `ModelAccount.tsx`, the Agent pane of `src/pages/Settings.tsx`. `compactResident.ts` is frame storage and stays. `actions/tasks.ts`, `taskLog.ts`, `realtime/presence.ts:agentTouch` stay, because external MCP agents use them.
- Multiplayer: the live update layer `server/realtime/*` stays. `presence.ts`, the access checks, and the workspace tables stay (one owner, one workspace). The edges go: `canvasShares.ts`, `canvasPeople.ts`, `routes/canvasMembers.ts`, `commentNotifications.ts`, `mailer.ts`, `billing.ts`, `admin.ts`, `community.ts`, guest links (`realtime/join.ts:82-149`, `App.tsx:182-196`), and in the browser `ShareModal`, `PeerAvatars`, `Cursors`, `FollowFrame`, the workspace team dialogs, and the plan pages.
- Integrations: delete the extension lines and the folders `server/linear`, `server/slack`, `server/posthog`, and their browser folders. `server/meta.ts` is used by `integrations.ts` and `automations.ts`, which go too. Pages `Integrations`, `Automations`, `AutomationEditor` (`App.tsx:240-247`) and their rail items go.
- Cloud: the actors code stays dormant (20 core files import it, and it is off without `DURABLE_ACTORS_CONTROL_PLANE_URL`). `server/analytics.ts:capture` and `src/lib/posthog` become functions that do nothing. Storage stays on disk without `BUCKET`. The update feed at `index.ts:40-46` goes.
- Sign-in: better-auth with email and password (`server/auth.ts:501`). There is no mode without sign-in. `scripts/local/index.ts` and `src/lib/localSignIn.ts` show how a local session is made.
- Desktop: macOS uses `desktop/src-tauri-chromium` (Tauri 3 alpha with Chromium), built with `bun run build:chromium`. `DOOP_APP_URL` sets the address at build time (`src-tauri/src/main.rs:104-107`). The address must also be in `remote.urls` in `src-tauri/capabilities/default.json`. The first build downloads Chromium (large).
- MCP and keys: `POST /mcp` (`server/mcp/http.ts`, tools in `server/mcp/tools/*`) goes. Bearer keys (`dpk_…`) are checked in `server/mcp/http.ts:82-93` and for `/api/v1` by the same key table (`server/agentKeys.ts`, `createAgentKey` at `:61`). The frame endpoints of `/api/v1` are listed in `docs/cli.md:199-229`. The built-in tools behind `get_frame_screenshot` (`puppeteer-core`) stay for the screenshot route.
- Meru: the Design engine already starts a Node child process and waits for its answer (`engine/orchestrator/dev.ts:startDevServer`). Commands are actions in `crates/winc-app/src/keymap/action.rs`.

### Proposed changes

1. Doop, sign-in: at boot, make sure the owner account exists (`auth.api.signUpEmail`, a random password kept in `data/`). Add `GET /local/auto`, loopback only, which signs the owner in on the server, passes the session cookie, and goes to `/`. The sign-in page goes to `/local/auto` on loopback. Bind the server to `127.0.0.1`.
2. Doop, removal in this order, with `bun run typecheck` after each step: stub `kickResident`, `capture`, and `posthog`, then unmount the routes and browser pages, then delete the files that `knip` reports as unused, then remove the tables that only removed code uses, with a new migration.
3. Doop, desktop: build the Chromium shell with `DOOP_APP_URL=http://127.0.0.1:4400`, the address in `remote.urls`, and no updater. The build stays in `desktop/` (the owner installs it).
3a. Doop, local key: at boot, make or read one key for the owner with `createAgentKey`, write its plain value to `data/local-key` with mode `0600`, and accept keys on `/api/v1` from loopback only. Unmount `/mcp`, the MCP consent routes and `.well-known`, and delete `server/mcp*`, `cli/`, `vscode-extension/`, `cursor-plugin/`, `claude-extension/`, `chatgpt-plugin/`, `chrome-extension/`, and the Connect AI dialog, after the type check shows what still uses them.
4. Doop, scripts: `bun run personal` builds the web app and starts the server in production mode on `127.0.0.1:4400`.
5. Meru: a new module `crates/winc-app/src/app/doop.rs` with `DoopOpen` and `DoopStopServer` actions. It checks `http://127.0.0.1:4400/api/locale-config`, starts `bun run personal` in `doop.path` as a detached process with its log in `data/server.log`, and opens the app with `open -a`. A new `doop.path` key in `winc-config`.

### Risks and mitigations

- Removing code from a 2,600-file project can break parts that stay. The order in step 2, the type checks, `knip`, and the full test suite catch most of it. The live check walks every kept feature of B9.
- The first desktop build downloads Chromium and compiles Rust. It runs with `nice` and two jobs, as Meru's builds do. The size of `desktop/` build output is measured and written in the report.
- AGPL-3.0: the personal Doop stays a separate program that Meru starts. Meru does not include Doop code. If the copy is published one day, its source must be published too.

### Testing and validation

No test uses mocks. Tests run the real server with a real database in a temporary folder.

| Behavior | Check |
| --- | --- |
| B1, B4 | A test starts the server and checks that it listens only on `127.0.0.1`, and that `/local/auto` refuses a request with another host. |
| B3 | A test starts a fresh server and opens `/`: it gets a session without a form. |
| B5 to B7, B11 | Tests check that the removed routes answer 404. A browser test (Playwright, already in the project) opens the canvas page and checks that the prompt bar, the share button, the avatars, and the Integrations item are not there. |
| B8 | The server runs with no environment variables while a network watcher records outgoing connections during start and a canvas edit. Only `127.0.0.1` is allowed. |
| B9, B9a, B10 | A test reads `data/local-key`, writes a frame through `/api/v1` with `If-Match`, and checks that a connected browser receives it. Another test checks that `/mcp` answers 404, and that the key is refused from a non-loopback address. |
| B12 | `bun run typecheck`, `bun run lint`, `bun run test`. |
| B18 to B22 | Meru unit tests for the answer check and for "no second server". The start itself is in the live check. |

Live check L1:

1. In Meru, run "Doop: Open". The status bar shows "Starting Doop…", then the Doop window opens on the canvases, with no sign-in.
2. Make a canvas, draw a frame, edit text, add a page, and export a PNG.
3. Look for the prompt bar, share, avatars, integrations, and plans. None are there.
4. With `curl` and the key in `apps/doop/data/local-key`, write new HTML into a frame through `/api/v1`. The frame changes in the open window.
5. Run "Doop: Open" again. The window comes to the front, and no second server starts.
6. Quit Meru. The Doop window keeps working. Start Meru and run "Doop: Stop Server". The window shows that the server is not running.

### Parallelization

Part A is the large part. One agent does the removal in the order of step 2, because each step depends on the type check of the step before. The desktop build (Part B) can run at the same time, because it depends only on the address. Meru's part (Part C) can run at the same time too, because it only needs the address and the start command.

### Follow-ups

- Sprint 006 (X-02): the frames of a canvas as HTML files in a project folder, synced both ways by Meru, a screenshot of a frame as a file for the agent, and a chat panel in the Doop window that is the same session as Meru's Agent tab.
- Sprint 007 (X-03): code to design and design to code, for Svelte (with Fractalstyler) and for Rust GPUI. For Svelte, Meru captures the rendered component. For GPUI there is no page to capture, so the agent reads the Rust code and writes the frame, and writes GPUI code from a frame.
