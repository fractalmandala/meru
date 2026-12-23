---
title: Follow the active file across nested projects
type: report
sprint: "001"
backlog: D-01
status: done
created: 2026-12-23
updated: 2026-12-23
---

# Follow the active file across nested projects

This report records the implementation of the spec at `docs/specs/sprint-001-follow-active-project/spec.md`.

## Plan

1. Add `follow_attempt` to `DesignState`, and move the project state reset into `clear_project_state`.
2. Add `DESIGN_SKIP_DIRS`, `is_svelte_project_dir`, and `design_follow_target`.
3. Add `design_follow_request` and `follow_active_design_project`, and call the second function from `design_draft_tick`.
4. Choose the route from the active file in the `project.open` response.
5. Add the unit tests and the engine step for B21.
6. Run the checks for `crates/winc-app` and `engine/`.

## Log

Work started at commit `90cd6e7`. The spec pins its line numbers to commit `39ce7b4`. The two commits have the same code, because `90cd6e7` changes only documents.

The first clippy run failed. The clippy configuration of the workspace does not permit `std::fs::read_to_string` in `winc-app`, because a path can be on a remote host. The code now uses `winc_backend::fs::read_to_string`. The two test helpers that make temporary folders have an `allow` attribute with a reason. The spec item 3 now names `winc_backend::fs`. The behavior does not change.

The spec says that the client guard can move out of `design_follow_request` if the tests cannot make a `DesignClient` without Node. This move was not necessary. The tests use `DesignClient::spawn_command` with the `sleep 30` command. That process accepts requests on its input and sends no replies.

The engine step for B21 has the name "Step 5b". It runs before Step 6, because Step 6 stops the daemon and makes sure that no child process stays alive. The step adds the PIDs of the yuj dev server to the list of processes for Step 6. The spec item 10 now gives this name.

`cargo fmt --all --check` fails at commit `90cd6e7`, before this sprint. It reports about 30 files, also 33 places in `crates/winc-app/src/app/design.rs`. The new code of this sprint adds no new `rustfmt` differences. The old differences are not part of this sprint, so the problem is in the parking lot of `docs/design-program/BACKLOG.md`.

### Rerun

The sprint ran a second time from commit `8b81fc2`. The code, the tests, and the engine step from the first run were in the working tree and were not committed. The rerun agent read the spec and each change in `git diff` again, and compared them with each behavior item. It found no gap, so it did not change the code.

Commit `8b81fc2` changed the format check in `docs/design-program/README.md`. The check is now `rustfmt --edition 2024 --check <changed file>`. The count of lines that start with `Diff in` must not be larger than before the sprint. For `crates/winc-app/src/app/design.rs`, `rustfmt` also checks the child module `design/inspector.rs`. The count at `HEAD` is 37 (33 in `design.rs` and 4 in `design/inspector.rs`). The agent measured it in a temporary Git worktree and removed the worktree after the measurement. The count with the sprint changes is also 37. The row "All" in the testing table of the spec named `cargo fmt --all --check`. That row now names the check of the README. The behavior does not change.

The parking lot item for `cargo fmt` is in commit `93b2da3`, so `BACKLOG.md` has no uncommitted change in the rerun.

## After Implementation

### Files changed

| File | Change |
| --- | --- |
| `crates/winc-app/src/app/design.rs` | The code for the switch, and five new unit tests. |
| `engine/e2e/nested-svelte.e2e.mjs` | The new Step 5b for B21. |
| `docs/specs/sprint-001-follow-active-project/spec.md` | Technical items 3 and 10 give the two changes from the log. The row "All" of the testing table names the format check of the README. |
| `docs/design-program/BACKLOG.md` | A parking lot item for the `cargo fmt` failure. This change is in commit `93b2da3`. |
| `docs/reports/sprint-001-follow-active-project.md` | This report. |

### Changes and the behavior items that they address

1. `DesignState` has a new field `follow_attempt`. It holds the active file for which Design last started a switch. `reset_session` sets it to `None`, so Retry can try the same file again. Items: B15, B17.
2. The new function `DesignState::clear_project_state` has the old body of `reset_session`, without the lines for `client`, `project_root`, and `follow_attempt`. `reset_session` calls it. The function clears the project, the selection, the layers, the inspector values, and the prop values. It also clears the harness error, the last edit label and error, all pending requests, and the draft maps. It does not change the sub-mode, the breakpoint, the tool, the panels, or the Inspector tab. Items: B6, B7, B8, B14.
3. The new constant `DESIGN_SKIP_DIRS` has the `SKIP_DIRS` list of the engine. The new function `is_svelte_project_dir` reads `package.json` and applies the rule of `detectProject`. Items: B1, B5.
4. The new function `design_follow_target` returns the owning project of a file, or `None` for each case of B5. It walks up from the folder of the file to the open folder. Items: B1, B5.
5. The new method `App::design_follow_request` applies the guards. The guards need Design mode, a client, a project, and no pending `project.open` or `dev.start`. They also need a file that is not `follow_attempt`, a local open folder, and a target from `design_follow_target`. Items: B1, B4, B5, B13, B15, B18.
6. The new method `App::follow_active_design_project` first sets `follow_attempt` to `None` when a different file is active. Then, if a switch must start, it clears the project state, sets the status to `Starting`, and sends `project.open` with `root` and `activeFile`. If the send fails, the status becomes `Error`. Items: B6, B7, B12, B15, B16.
7. `design_draft_tick` calls `follow_active_design_project` after the block for the open folder. Each tab change and each mode change is followed by a tick. Items: B2, B3, B4, B13.
8. The `project.open` response branch first looks for a page whose `file` is the active file, and uses its route. Otherwise, it uses the rule of today. Items: B9, B9a.
9. Step 5b in `nested-svelte.e2e.mjs` sends `project.open` two times on one daemon, with `root` set to `/Users/amrit/fractaldesign/apps`. The first request has an `activeFile` in `fracta/ui`, and the second has an `activeFile` in `yuj/ui`. The step makes sure that each `root` in the response is correct, and that `dev.start` returns a URL. Items: B20, B21.

The existing draft flow does not change. When the new dev server is live, `flush_all_dirty_design_drafts` sends the unsaved buffers of the new project. The switch does not write files and does not change buffers. Items: B10, B11. `select_design_file` does not change. Item: B19.

### Tests

| Test | Items |
| --- | --- |
| `design_follow_target_finds_owning_nested_project` | B1 |
| `design_follow_target_rejects_ineligible_files` | B5 (each file case, and an open folder that is a Svelte project) |
| `design_follow_request_after_tab_change` | B2, B3, B4, B6, B7, B12, B13, B15, B18. The test calls `design_draft_tick` to start the switch, so it also tests the call point. |
| `design_clear_project_state_keeps_window_state` | B7, B8, B14 |
| `design_project_open_response_uses_active_page_route` | B9, B9a, B19 |
| Engine Step 5b | B21 |
| Engine Steps 1 to 6 | B20 |

The remote folder case of B5 has no unit test. A remote path needs a connected remote host. The code calls `winc_backend::is_remote` before it calls `design_follow_target`, and `ensure_design_session` shows the error for remote folders as before.

### Checks

The rerun agent ran each check again on 2026-12-23. The table gives the results of the rerun.

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | Pass. 35 passed, 0 failed. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass. No warnings. |
| `rustfmt --edition 2024 --check crates/winc-app/src/app/design.rs` | Pass. 37 `Diff in` lines at `HEAD` and 37 with the sprint changes. See the log. |
| `cd engine && npx tsc -p tsconfig.json --noEmit` | Pass. |
| `cd engine && npm run build` | Pass. |
| `cd engine && npm run test:e2e` | Pass. `rta-ui.e2e.mjs` 6 of 6 steps, `nested-svelte.e2e.mjs` 7 of 7 steps. |

`crates/meru-design` did not change, so its check did not run. Manual check M1 is for the test agent or the user. It needs a window session.

### Expected outcome

The user opens `/Users/amrit/fractaldesign/apps` and enters Design mode on `fracta/ui/src/App.svelte`. Then the user activates `yuj/ui/src/App.svelte`. Design shows the "Starting Svelte dev server…" card, opens `yuj/ui`, and shows the yuj app. No click on Retry is necessary. A click on the fracta tab switches back to fracta. A tab of the current project, or a non-`.svelte` tab, does not change the preview.

### Evaluation

The code covers each behavior item of the spec. Each item has a unit test or an engine step, except B10, B11, and B16 to B18. Those items use code paths that did not change, and manual check M1 covers B10 and B11. The two changes to the technical part do not change behavior. The main risk is the one in the spec: the Rust rule and the engine rule for a Svelte project can differ in the future. `follow_attempt` stops a loop in that case. Manual check M1 is not done yet, so the end-to-end behavior in the real window has no evidence yet.

## Verification record (round 1)

Date: 2026-12-23. Commit: `8b81fc2`, with the sprint changes not committed. A new agent did this verification. It did not use the results of the earlier agents. It ran each check again and read the full output and the exit code. The Rust commands ran with `~/.cargo/bin` added to the `PATH`. The size of the `target` folder was 9.5 GB.

### Scope of the changes

`git status --short` shows these changes: `crates/winc-app/src/app/design.rs`, `engine/e2e/nested-svelte.e2e.mjs`, `docs/design-program/SPRINTS.md`, the spec, and the new folders `docs/reports/` and `docs/test-reports/`. All changes are on the Design side or in the sprint documents. The engine source and `crates/meru-design` did not change. The spec changes are in technical items 3 and 10 and in the row "All" of the testing table. They do not change behavior.

The code matches the technical items of the spec, with one small addition. `follow_active_design_project` also calls `self.relayout()`. This call does not change a behavior item.

### Commands and results

| Command | Result |
| --- | --- |
| `nice -n 10 cargo test -j 2 -p winc-app --lib design` | Exit 0. 35 passed, 0 failed, 578 filtered out. |
| `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Exit 0. No warnings and no errors. |
| `rustfmt --edition 2024 --check crates/winc-app/src/app/design.rs` | Exit 1, with 37 lines that start with `Diff in`. The baseline at commit `93b2da3` is 37. The agent measured the baseline again in a temporary Git worktree and removed the worktree after the measurement. The count did not increase, so the check passes. |
| `cd engine && npx tsc -p tsconfig.json --noEmit && npm run build && npm run test:e2e` | Exit 0. `rta-ui.e2e.mjs` 6 of 6 steps passed. `nested-svelte.e2e.mjs` 7 of 7 steps passed, Step 5b included. |

`crates/meru-design` did not change, so its check did not run.

### Red-green checks of the new regression tests

For each check, the agent changed only the fix in `design.rs` and kept the tests. Then it ran `nice -n 10 cargo test -j 2 -p winc-app --lib design`, and it put back the saved copy of `design.rs`.

| Fix that the agent removed | Tests that failed (exit 101) |
| --- | --- |
| R1: `design_follow_target` always returns `None`. | `design_follow_target_finds_owning_nested_project`, `design_follow_target_rejects_ineligible_files`, `design_follow_request_after_tab_change` |
| R2: `design_draft_tick` does not call `follow_active_design_project`. | `design_follow_request_after_tab_change` (`pending_project_open.is_some()` failed) |
| R3: `clear_project_state` clears only `project`. | `design_clear_project_state_keeps_window_state`, `design_follow_request_after_tab_change` |
| R4: the `project.open` response uses the old default route. | `design_project_open_response_uses_active_page_route` |

After the agent put back the fix, the same command passed with exit 0, and 35 of 35 tests passed. The output of `git diff` after the checks is the same as before the checks. The agent compared the two outputs with `cmp`.

Engine Step 5b has no red-green check. The engine source did not change, so the sprint has no engine fix to remove. Step 5b tests behavior that the engine had before the sprint.

### Checklist of behavior items

| Item | Evidence | Result |
| --- | --- | --- |
| B1 | `design_follow_target_finds_owning_nested_project` passed. It failed in R1. | Pass |
| B2 | One call point in `design_draft_tick` (`design.rs` line 2181). `lifecycle/events.rs` line 1078 calls `design_draft_tick` on each pass of the event loop. The tick part of `design_follow_request_after_tab_change` passed, and it failed in R2. | Pass |
| B3 | The tick calls the switch after a mode change (same evidence as B2). The first session sends `activeFile` in `ensure_design_session` (`design.rs` lines 1125 to 1131). Engine Steps 1 to 3 passed. | Pass |
| B4 | `design_follow_request` returns `None` when the mode is not Design (`design.rs` line 1153). The Code mode assertion in `design_follow_request_after_tab_change` passed. | Pass |
| B5 | `design_follow_target_rejects_ineligible_files` passed, with one assertion for each file case and for an open folder that is a Svelte project. A tab with no path gives `None` (`design.rs` line 1161). A remote folder gives `None` (`design.rs` line 1167). The remote case has no unit test. | Pass |
| B6 | The test asserts `status` is `Starting` and `project` is `None` after the tick. The `Starting` card text is at `design.rs` lines 2507 to 2510. `sync_design_webview` shows the preview only when the status is `Live`. `design_clear_project_state_keeps_window_state` asserts that the layers are empty. | Pass |
| B7 | `design_clear_project_state_keeps_window_state` passed. It failed in R3. | Pass |
| B8 | The same test asserts the sub-mode, breakpoint, tool, panel visibility, panel widths, and Inspector tab. It passed. | Pass |
| B9, B9a | `design_project_open_response_uses_active_page_route` passed (route `/about`, the default route for a component tab, and a manual route that stays). It failed in R4. | Pass |
| B10 | `clear_project_state` clears `synced_drafts`. `seed_design_doc_revisions` runs after the switch sends `project.open`. The `dev.start` response calls `flush_all_dirty_design_drafts` (`design.rs` line 1771), and that function sends `draft.sync` for each dirty buffer of the new project. `rta-ui.e2e.mjs` Step 6 passed for `draft.sync`. Manual check M1 did not run. | Pass (code and engine evidence) |
| B11 | `follow_active_design_project` and `clear_project_state` contain no file write and no buffer change (see `git diff`). They clear only Design maps. | Pass (code evidence) |
| B12 | The switch-back part of `design_follow_request_after_tab_change` passed. | Pass |
| B13 | The `pending_project_open` and `pending_dev_start` assertions of `design_follow_request_after_tab_change` passed. | Pass |
| B14 | `design_clear_project_state_keeps_window_state` asserts empty pending maps, and a late `inspect.at` response changes nothing. It passed. | Pass |
| B15 | The `follow_attempt` assertions of `design_follow_request_after_tab_change` passed, also the reset after the user activates another file. | Pass |
| B16 | If `send` fails, the status is `Error` (`design.rs` lines 1202 to 1204). An error for `project.open` or `dev.start` sets `Error` (`design.rs` lines 1808 to 1818). The `Error` status shows "Design Surface Unavailable" with Retry (`design.rs` line 2512). | Pass (code evidence) |
| B17 | `retry_design` calls `reset_session`, which sets `follow_attempt` to `None` (`design.rs` line 892). Then `ensure_design_session` sends the active file (`design.rs` lines 1125 to 1131). | Pass (code evidence) |
| B18 | `DesignEvent::Exited` sets `client` to `None` (`design.rs` line 1847). The test asserts `None` without a client. It passed. | Pass |
| B19 | `select_design_file_syncs_pages_components_and_ignores_non_svelte` passed. A file inside the project gives `None` in `design_follow_target_rejects_ineligible_files`. | Pass |
| B20 | Engine Steps 1 to 6 of `nested-svelte.e2e.mjs` passed. The open-folder case of `design_follow_target_rejects_ineligible_files` passed. | Pass |
| B21 | Engine Step 5b passed. | Pass |

### Documents

The agent looked at the two sprint reports. `docs/reports/sprint-001-follow-active-project.md` and `docs/test-reports/sprint-001-follow-active-project.md` exist. Each has the frontmatter from `AGENTS.md`. A search outside code blocks found no em-dash, no bold text, no semicolon, no contraction, and no `should`, `may`, `might`, `could`, or `would`.

### Notes

After a failed switch, `project` is `None`. Then `design_follow_request` returns `None` for each tab, and only Retry starts a new session. This matches B1, because B1 needs a Design project, and it matches B16 and B17. Manual check M1 is still open for the user.

### Result

Pass. Each behavior item from B1 to B21 has fresh evidence. Each new Rust regression test failed without its fix and passed with it. Manual check M1 is still open for the user.

## User guide

Design mode follows the active `.svelte` tab when the open folder has more than one Svelte project. You do not click Retry to change to the other project.

Before you start, you need a Meru build that contains this sprint. Build a debug binary with `nice -n 10 cargo build -j 2 -p winc`, or install a new build yourself. This sprint did not replace `/Applications/Meru.app`.

1. Open a folder that contains more than one Svelte project, for example `/Users/amrit/fractaldesign/apps`. The folder itself must not be a Svelte project.
2. Open a `.svelte` file of the first project, for example `fracta/ui/src/App.svelte`.
3. Enter Design mode. Click `Design` in the `Code | Design` switch in the top bar, or select Mode > Design Mode (`⌃⌘2`). Mode > Toggle Code / Design (`⇧⌘D`) also works.
4. Wait until Design shows the fracta app.
5. Open a `.svelte` file of the second project in a new tab, for example `yuj/ui/src/App.svelte`. You can use a tab click, a keyboard shortcut, the file tree, Quick Open, or a jump to a definition.
6. Design shows the "Starting Svelte dev server…" card, and the Layers rail and the Inspector panel are empty. Then Design shows the yuj app.
7. If the active file is a `+page.svelte` file, Page mode shows the route of that file. In Component mode, Design shows the active file if the project lists it as a component.
8. To go back, click the tab of the first project. Design starts the fracta dev server again and shows the fracta app.

These things do not start a switch:

- A tab that is not a `.svelte` file, for example `.ts`, `.css`, or `.md`.
- A `.svelte` file inside the current Design project folder. To show it in the preview, click it in the file tree.
- A file in a skipped folder, for example `node_modules` or `dist`.
- A tab change in Code mode. The switch starts when you enter Design mode again.

If a switch fails, Design shows the "Design Surface Unavailable" card with the engine message. Click Retry on that card. Retry opens the project of the active tab again.

The switch keeps Page or Component mode, the breakpoint, the Select or Interact tool, and the panel sizes. It clears the selection, the layers, and the inspector values of the old project. Unsaved changes in the editor stay in their tabs.

## Close

Date: 2026-12-23. The close agent made sure that the spec, this report, and the test report follow the Plain mode of the `simple-english` skill. It changed only the wording.

The `target` folder was 10G before the close. The agent deleted `target/debug/incremental` and `target/release/incremental`. Then `du -sh target` gave 4.5G. This is less than 10 GB, so `cargo clean` did not run. The built `Meru.app` and the DMG in `target/release` are still there.

Manual check M1 did not run. It is open for the user. Follow the steps in the user guide above.

The sprint has one follow-up. It is item D-11 in `BACKLOG.md`. With D-11, a tab change inside the Design project selects the page or the component in the preview. The spec gives this item in the section "Follow-ups".
