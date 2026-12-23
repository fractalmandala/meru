---
title: Follow the active file across nested projects
type: spec
sprint: "001"
backlog: D-01
status: done
created: 2026-12-23
updated: 2026-12-23
---

# Follow the active file across nested projects

All code references are pinned to commit `39ce7b4`.

## Product

### Summary

An open folder can contain more than one Svelte project, for example `apps/fracta/ui` and `apps/yuj/ui`. Today, Design selects one project when its session starts and keeps it. After this sprint, Design follows the active `.svelte` tab. When that tab belongs to a different Svelte project in the open folder, Design opens that project without a click on Retry.

### Terms

- Open folder: the folder that is open in the Meru window.
- Design project: the Svelte project that Design shows now. Its folder is the Design project folder.
- Svelte project folder: a folder with a `package.json` file that lists `@sveltejs/kit`, or both `vite` and `svelte`, in `dependencies` or `devDependencies`. The engine uses the same rule (`engine/orchestrator/project.ts`, `detectProject`).
- Owning project of a file: the nearest Svelte project folder above the file, at or below the open folder.
- Skipped folder: a folder with one of these names: `node_modules`, `.git`, `.build`, `build`, `dist`, `target`, `.svelte-kit`, `vendor`, `verify-evidence`, `.verify`, `coverage`. The engine uses the same list (`SKIP_DIRS`).
- Switch: the change from one Design project to another.

### Behavior

When the switch starts:

1. B1. Design is in Design mode and has a Design project. The active tab is a `.svelte` file in the open folder. The file is outside the Design project folder, and the file has an owning project. Then Design starts a switch to the owning project.
2. B2. The way that the tab became active has no effect on B1. A click on a tab, a keyboard shortcut, a click in the file tree, Quick Open, and a jump to a definition all start the switch.
3. B3. If the user enters Design mode while a tab from B1 is active, Design starts the switch at once. If no Design session exists yet, the first session opens the owning project directly. This is the behavior before this sprint.
4. B4. In Code mode, a tab change does not start a switch and does no Design work. The switch starts when the user enters Design mode again (B3).

When the switch does not start:

5. B5. Design does not start a switch in each of these cases:
   - The active tab is not a `.svelte` file, for example `.ts`, `.css`, or `.md`.
   - No tab is active, or the active tab has no file on disk.
   - The file is outside the open folder.
   - The path of the file, relative to the open folder, contains a skipped folder.
   - The file has no owning project.
   - The file is inside the Design project folder. This includes a file in a Svelte project that is inside the Design project folder.
   - The open folder itself is a Svelte project folder. In this case, Design always uses the open folder, as before.
   - The open folder is on a remote host. Design shows its error for remote folders, as before.

   Decision (user, 2026-12-23): A file in a Svelte project that is inside the Design project folder does not start a switch. The engine scans the outer project, and the inner files are part of it.

   Decision (user, 2026-12-23): A non-`.svelte` tab, for example `src/lib/store.ts`, does not start a switch. Design shows a `.svelte` file in visual form, with its Svelte props and its CSS. Other files have nothing to show.

What the user sees during and after the switch:

6. B6. During the switch, Design shows the "Starting Svelte dev server…" card. The preview of the old project is hidden. The Layers rail and the Inspector panel are empty.
7. B7. The switch clears the state that belongs to the old project. This state is the selected element, the layers, the inspector values, and the prop values. It also includes the harness error banner, the last edit label, and the last edit error.
8. B8. The switch keeps the state that belongs to the window. This state is Page or Component mode, the breakpoint, and the Select or Interact tool. It also includes the visibility and widths of the Layers rail and the Inspector panel, and the active Inspector tab.
9. B9. After the switch, the preview shows the active file when it can:
   - In Component mode, the active component is the active file if the new project lists it as a component. Otherwise, Design uses the default component rule of today (`pick_default_component`).
   - In Page mode, the route is the route of the active file if the file is a `+page.svelte` file of the new project. Otherwise, the route is `/` if the project has it, or the first page, or `/` when the project has no pages.

   B9 applies each time Design opens a project, also when the first session starts.

   Decision (user, 2026-12-23): The route rule from the active file is the default for every project open, also for the first session.

   B9a. The user can always select a different page or component by hand, with the page and component controls of today (`navigate_design_route`, `select_design_file`). This works in every project. A manual choice stays in place until the user makes another choice or Design opens a different project. A tab change inside the Design project does not replace a manual choice (B19).

10. B10. When the new dev server is live, the preview loads it. Unsaved changes in open buffers of the new project show in the preview, as they do today when a session starts.
11. B11. Unsaved changes in buffers of the old project stay in the editor. The switch does not write files to disk and does not discard any buffer text.
12. B12. A tab of the old project that becomes active again starts a switch back (B1). The switch back starts a new dev server. Design keeps no cache of the old session.

Races, repeats, and errors:

13. B13. Design runs one switch at a time. Design does not start a switch while a `project.open` request or a `dev.start` request is in progress. When the request is complete, Design applies B1 to the tab that is active at that time. If the user changes tabs quickly, Design ends on the project of the last active tab.
14. B14. Responses to old-project requests that arrive after the switch starts do not change the new state. These are responses to `edit.apply`, `inspect.at`, and `inspect.props`. Design ignores them.
15. B15. Design starts a switch at most one time for each activation of a file. If the switch fails, or if the engine opens a different folder than the owning project, Design does not try again for that file. It tries again when the user activates a different file and then this file again, or when the user clicks Retry.
16. B16. If the `project.open` request of a switch fails, Design shows the "Design Surface Unavailable" card with the engine message and the Retry button. If the new dev server fails, Design shows the same card, as it does today.
17. B17. Retry starts a new session for the active tab. The new session opens the owning project of the active tab, so Retry after a failed switch tries the same project again.
18. B18. If the design daemon is not running, Design does not start a switch. The daemon is not running, for example, after it stopped with an error. The user clicks Retry to start a new session (B17).

Behavior that must not change:

19. B19. When the active file is inside the Design project folder, a tab change does not change the preview. A click in the file tree on a `.svelte` file of the Design project selects it in the preview, as before (`select_design_file`).
20. B20. An open folder that is itself a Svelte project works as before. The nested projects `fracta/ui` and `yuj/ui` open as before when the open folder is `apps/fracta` or `apps/yuj`.

For the engine as an API:

21. B21. One daemon process accepts more than one `project.open` request. A second request with the same `root` and a different `activeFile` returns the owning project of the new file. A `dev.start` request after it serves the new project.

## Technicals

### Context

The Design session lives in `DesignState` in `crates/winc-app/src/app/design.rs` (line 694). The important parts are these:

- `ensure_design_session` (line 1050) spawns the daemon one time for each open folder. It sends `project.open` with `root` set to the open folder and `activeFile` set to the path of the active tab. If a client already exists, the function returns early (line 1069). This early return is the cause of the problem: a later tab change never reaches the engine.
- `resolveSvelteProject` in `engine/orchestrator/project.ts` (line 114) first uses the open folder if it is a Svelte project folder. Then it walks up from `activeFile` to the open folder and returns the first Svelte project folder. Then it scans known folder names. So the engine already resolves the owning project when it gets the right `activeFile`.
- The `project.open` handler in `engine/daemon.ts` (line 248) stops the active dev server, clears all drafts, and makes a new `Surface` for the new folder. A second `project.open` on the same daemon is therefore safe.
- `handle_design_daemon_event` (line 1640) handles the `project.open` response. It sets `active_route` to `/` or the first page, picks the component with `pick_default_component`, stores the project, and calls `start_design_dev_server`.
- `design_draft_tick` (line 2079) runs on each event loop tick (`crates/winc-app/src/app/lifecycle/events.rs`, line 1078). It already restarts the session when the open folder changes.
- `reset_session` (line 871) clears all session state, including `client` and `project_root`.
- `select_design_file` (line 1393) handles clicks in the file tree. It uses `design_relative_path`, which returns `None` for a file outside the Design project folder. So a click on a file of another project does nothing in Design today.

### Proposed changes

All Rust changes are in `crates/winc-app/src/app/design.rs`. The engine source does not change. `crates/meru-design` does not change.

1. Add `follow_attempt: Option<PathBuf>` to `DesignState`. It holds the active file for which Design last started a switch (B15). `reset_session` sets it to `None` (B17).
2. Move the body of `reset_session`, except the lines for `client`, `project_root`, and `follow_attempt`, into a new `DesignState::clear_project_state`. `reset_session` calls it. The switch also calls it (B7). The new function keeps `breakpoint`, `tool`, `sub_mode`, panel state, and `inspector_tab`, as `reset_session` does today (B8). It clears `pending_inspect`, `pending_props`, `pending_edits`, `pending_dev_start`, `synced_drafts`, and `pending_drafts` (B14). The daemon clears its drafts on `project.open`, so the Rust side must forget them too.
3. Add a constant `DESIGN_SKIP_DIRS` with the engine `SKIP_DIRS` list, and a free function `is_svelte_project_dir(dir: &Path) -> bool`. The function reads `package.json` with `winc_backend::fs` and `serde_json` and applies the rule from `detectProject`. The clippy configuration of the workspace does not permit `std::fs` in `winc-app`. A file that is not there or does not parse gives `false`.
4. Add a free function `design_follow_target(open_root: &Path, project_root: &Path, active: &Path) -> Option<PathBuf>`. It returns the owning project folder when all file conditions of B1 and B5 are true, and `None` otherwise. It walks up from the parent folder of `active` to `open_root`, both included, and stops at the first folder where `is_svelte_project_dir` is true.
5. Add `App::design_follow_request(&self) -> Option<PathBuf>`. It returns the active file path when a switch must start. It applies the guards of B1, B4, B13, B15, and B18. The guards need Design mode, a client, a project, no pending `project.open`, and no pending `dev.start`. They also need an active file that is not `follow_attempt`, a local open folder, and a target from `design_follow_target`. It does not change state, so tests can call it.
6. Add `App::follow_active_design_project(&mut self)`. If `design_follow_request` returns a path, the function sets `follow_attempt` and calls `clear_project_state`. Then it sets `project` to `None` and `status` to `Starting`, and sends `project.open` with `root` and `activeFile`. After that, it sets `pending_project_open`, calls `seed_design_doc_revisions`, `sync_design_webview`, and `request_redraw` (B6). If `send` fails, `status` becomes `Error` with the message (B16).
7. Call `follow_active_design_project` in `design_draft_tick`, after the existing open-folder block. This one call point covers B2, B3, and B4, because each tab change and each mode change is followed by a tick.
8. At the start of `follow_active_design_project`, set `follow_attempt` to `None` if the active file is different from it. Then B15 resets when the user activates another file.
9. In the `project.open` response branch of `handle_design_daemon_event`, choose the route from the active file first (B9). Find the page whose `file` equals `active_rel`, and use its route. Otherwise, keep the current default rule. The component rule does not change.
10. Add a step to `engine/e2e/nested-svelte.e2e.mjs` for B21. On one daemon, send `project.open` with `root` `/Users/amrit/fractaldesign/apps` and `activeFile` in `fracta/ui/src/App.svelte`. Make sure that `root` is `fracta/ui`. Then send it again with `activeFile` in `yuj/ui/src/App.svelte`. Make sure that `root` is `yuj/ui`, and that `dev.start` in page mode returns a URL. The `apps` folder has no `package.json`, so the engine uses the `activeFile` walk. The new step has the name "Step 5b" and runs before Step 6, because Step 6 stops the daemon.

This plan keeps one rule for the owning project in two places: the engine and `is_svelte_project_dir`. The other choice is a new engine method that resolves a folder without side effects. That choice touches `engine/`, `crates/meru-design`, and `winc-app`, and it needs a second request for each tab change. The Rust copy of the rule is about 15 lines, and the unit tests in step 4 hold it to the engine list.

### Risks and mitigations

- The Rust rule and the engine rule can differ in the future. Then the engine can open a folder that is not the owning project. `follow_attempt` (B15) stops a loop in this case.
- `is_svelte_project_dir` reads files on the UI thread. It reads only the folders between the file and the open folder, and only after a tab change, because `follow_attempt` blocks repeats. The cost is a few small reads.
- The paths of the editor and the engine can use different forms, for example a symlink. Then the "inside the Design project folder" test can fail. The engine uses `path.resolve`, which does not follow symlinks, and so does `Path::strip_prefix`. The tests use folders without symlinks.

### Testing and validation

The Rust unit tests are in the `tests` module of `crates/winc-app/src/app/design.rs`. Their names contain `design`, so the check `nice -n 10 cargo test -j 2 -p winc-app --lib design` runs them. The tests make temporary folders under `std::env::temp_dir()` with small `package.json` files. They build an `Editor` with `open_folder` and `open`, and they set `app.design.project` by hand, as the existing tests do.

| Behavior | Test or check |
| --- | --- |
| B1 | Unit test `design_follow_target_finds_owning_nested_project`: folder with `a/ui` and `b/ui`, current project `a/ui`, file `b/ui/src/X.svelte` gives `b/ui`. |
| B2, B3 | Unit test `design_follow_request_after_tab_change`: Design mode, project `a/ui`, active tab in `b/ui`, gives the path. Manual check M1. |
| B4 | In the same test, Code mode gives `None`. |
| B5 | Unit test `design_follow_target_rejects_ineligible_files`: one assertion for each case in B5. |
| B6, B7, B8 | Unit test `design_clear_project_state_keeps_window_state`: set all fields, call `clear_project_state`, and make sure that B7 fields are clear and B8 fields are kept. |
| B9, B9a | Unit test `design_project_open_response_uses_active_page_route`: simulate a `project.open` response, as `handles_daemon_and_bridge_events_cleanly` does, with the active tab on `src/routes/about/+page.svelte`. The route is `/about`. A second case with a component tab keeps the rule of today. For B9a: after `navigate_design_route` to another route, a tab change inside the project leaves `active_route` unchanged. |
| B10, B11 | The existing draft flow (`flush_all_dirty_design_drafts`) does not change. Manual check M1 with an unsaved edit. |
| B12 | Unit test `design_follow_request_after_tab_change`: after the project changes to `b/ui`, a tab in `a/ui` gives a path again. |
| B13 | In `design_follow_request_after_tab_change`: with `pending_project_open` or `pending_dev_start` set, the result is `None`. |
| B14 | Unit test `design_clear_project_state_keeps_window_state` makes sure that the pending maps are empty. A simulated `inspect.at` response with the old ID leaves the state unchanged. |
| B15 | In `design_follow_request_after_tab_change`: with `follow_attempt` equal to the active file, the result is `None`. |
| B16, B17, B18 | In `design_follow_request_after_tab_change`: with no client, the result is `None`. The existing error and Retry paths do not change. Manual check M1. |
| B19 | Existing test `select_design_file_syncs_pages_components_and_ignores_non_svelte` passes. A file inside the project gives `None` in B5. |
| B20 | Engine check: `cd engine && npx tsc -p tsconfig.json --noEmit && npm run build && npm run test:e2e`. Steps 1 to 6 of `nested-svelte.e2e.mjs` pass. |
| B21 | Engine check, with the new step from Proposed changes, item 10. |
| All | `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings`, and `rustfmt --edition 2024 --check crates/winc-app/src/app/design.rs`. The count of `Diff in` lines must not be larger than at the start of the sprint. |

The unit tests for `design_follow_request` need a client for the positive cases. If the tests cannot make a `DesignClient` without Node, the implementation agent moves the client guard into `follow_active_design_project` and keeps the other guards in `design_follow_request`. The agent writes this change in the report.

Manual check M1: Build a debug binary with `nice -n 10 cargo build -j 2 -p winc`. The `meru` binary is in the `winc` crate. Do not replace `/Applications/Meru.app`. Open the folder `/Users/amrit/fractaldesign/apps`. Open `fracta/ui/src/App.svelte`, and enter Design mode. Open `yuj/ui/src/App.svelte` in a new tab. Make sure that Design shows the yuj app without a click on Retry. Make an unsaved edit in the yuj tab, and make sure that the preview shows it. Click the fracta tab, and make sure that Design shows fracta again. The test agent does M1 if a window session is available. Otherwise, the test report says that M1 is for the user.

### Parallelization

One agent does the work. The Rust change is in one file, and the engine change is one test step. If parallel agents do the work, they edit the same file, and the work takes the same time.

### Follow-ups

- Today, a tab change inside the Design project does not change the preview (B19). Only a click in the file tree does. A later backlog item can make tab changes select the component or page. This sprint does not change that behavior.
