---
title: Test report for follow the active file across nested projects
type: test-report
sprint: "001"
backlog: D-01
status: done
created: 2026-12-23
updated: 2026-12-23
---

# Test report for follow the active file across nested projects

This report records the end-to-end tests and the checks for sprint `sprint-001-follow-active-project`. The spec is `docs/specs/sprint-001-follow-active-project/spec.md`. The implementation report is `docs/reports/sprint-001-follow-active-project.md`.

## Round 1

Date: 2026-12-23. Commit: `90cd6e7`, with the sprint changes not committed. Node: `v26.8.2`. The size of the `target` folder at the start of the round was 9.0 GB.

### Changed areas

The command `git status --short` and the command `git diff --stat` show changes in these areas:

- `engine/`: `engine/e2e/nested-svelte.e2e.mjs` (20 new lines, Step 5b).
- Design code in `crates/winc-app`: `crates/winc-app/src/app/design.rs` (480 new lines, 5 changed lines).
- Documents: `docs/design-program/BACKLOG.md`, `docs/design-program/SPRINTS.md`, the spec, and the implementation report.

`crates/meru-design` did not change. Its check did not run. The file `.fdesign-md.yaml` in the root is not tracked. It is not part of the Design code.

### Results

| Suite | Command | Pass | Fail | Skip | Time (wall) |
| --- | --- | --- | --- | --- | --- |
| Engine type check | `cd engine && npx tsc -p tsconfig.json --noEmit` | Pass (exit 0) | 0 | 0 | 0.8 s |
| Engine build | `cd engine && npm run build` | Pass (exit 0) | 0 | 0 | 0.9 s |
| Engine end-to-end, `rta-ui.e2e.mjs` | `cd engine && npm run test:e2e` | 6 | 0 | 0 | 15.5 s for both files |
| Engine end-to-end, `nested-svelte.e2e.mjs` | `cd engine && npm run test:e2e` | 7 | 0 | 0 | (included above) |
| Design unit tests in `winc-app` | `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 35 | 0 | 0 ignored, 578 filtered out | 0.5 s (tests 0.17 s) |
| Clippy for `winc-app` | `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass (exit 0, no warnings) | 0 | 0 | 0.4 s |
| Format check | `cargo fmt --all --check` | Fail (exit 1) | 148 differences in the workspace | 0 | 3.5 s |

The Rust test binary and the clippy results came from the build cache of the implementation agent, so the Rust times are short. The tests ran fresh. Cargo shows the stored clippy warnings again for a crate that did not change, so an empty result means that no warnings exist.

The `cargo` program is in `~/.cargo/bin`, which is not on the `PATH` of the agent shell. The first `cargo test` run stopped with `nice: cargo: No such file or directory`. The Rust commands ran again with `~/.cargo/bin` added to the `PATH`. This is not a test failure.

### Engine end-to-end steps

The engine tests use a real Playwright browser against the `fracta` and `yuj` projects. All steps passed:

```
PASS: Step 1 — Component Mode Boot & Global CSS Loaded (ButtonRoot.svelte)
PASS: Step 2 — Auto-Selection, Non-Empty Layers, and Live DOM Runtime Snapshot on Open
PASS: Step 3 — Clicking ButtonRoot in Select Mode Emits select + Draws Selection Box (<surface-overlay>)
PASS: Step 4 — Live Prop Change Updates Real DOM & Re-Emits Live dom-state
PASS: Step 5 — Interact Mode Passes Real Browser Clicks Through & Hides Selection Overlay
PASS: Step 6 — Page Mode (/components/button) + Live draft.sync HMR Without Disk Write

Summary: 6/6 steps passed
PASS: Step 1 — Nested project.open on fracta workspace discovers fracta/ui + pages + components
PASS: Step 2 — BF-003: activeFile inside node_modules still resolves fracta/ui
PASS: Step 3 — Nested project.open on yuj workspace (Vite 8 in ui/) discovers yuj/ui
PASS: Step 4 — Page Mode (/) on fracta boots bridge, renders non-empty layers/DOM, zero page errors
PASS: Step 5 — Component Mode mounts App.svelte and switches in-place to Status.svelte with global styles
PASS: Step 5b — B21: repeated project.open on apps/ follows activeFile from fracta/ui to yuj/ui
PASS: Step 6 — Zero leaked child processes on daemon shutdown

Summary: 7/7 steps passed
```

### Tests that the spec names

Each test that the technical part of the spec names ran and passed:

| Test | Spec items | Result |
| --- | --- | --- |
| `design_follow_target_finds_owning_nested_project` | B1 | Pass |
| `design_follow_target_rejects_ineligible_files` | B5 | Pass |
| `design_follow_request_after_tab_change` | B2, B3, B4, B12, B13, B15, B16 to B18 | Pass |
| `design_clear_project_state_keeps_window_state` | B6, B7, B8, B14 | Pass |
| `design_project_open_response_uses_active_page_route` | B9, B9a | Pass |
| `select_design_file_syncs_pages_components_and_ignores_non_svelte` | B19 | Pass |
| `handles_daemon_and_bridge_events_cleanly` | Existing event flow | Pass |
| Engine `nested-svelte.e2e.mjs` Steps 1 to 6 | B20 | Pass |
| Engine `nested-svelte.e2e.mjs` Step 5b | B21 | Pass |

### Failures

One check failed: `cargo fmt --all --check`. It exited with code 1 and found 148 differences in the workspace. The full output has 2044 lines. The differences are in these files:

- `crates/meru-design/src/client.rs` (5) and `crates/meru-design/src/protocol.rs` (1).
- `crates/winc-app/src/app/design.rs` (33) and `crates/winc-app/src/app/design/inspector.rs` (4).
- `crates/winc-app/src/view/design/inspector.rs` (17) and `crates/winc-app/src/view/design/mod.rs` (7).
- Other `winc-app` files outside the Design side: `app/editor/links.rs`, `app/editor/project_refs.rs`, `app/editor/project_refs/tests.rs`, `app/input/context_menu/present.rs`, `app/input/mouse/cursor.rs`, `app/scroll/target.rs`, `app/snapshot/problems.rs`, `app/tools/*`, `view/terminal/tabs.rs`, `view/tools/*`, and `view/workspace/panel.rs`.
- `crates/winc-editor/src/editing/command/tests.rs`, `crates/winc-lsp/src/server/tests.rs`, `crates/winc/build_icon.rs`, and `crates/winc/src/main.rs`.

This failure existed before the sprint. The test agent ran `rustfmt --edition 2024 --check` on two copies of `design.rs` to find the effect of the sprint. The copies are the committed version (`HEAD`) and the changed version. Both copies have 33 differences. The text of each difference is the same in both copies. Only the line numbers and one context line differ. That context line is next to the old line `let active_rel = self.active_design_file_rel(...)`, which the sprint did not change. So the sprint code adds no new format differences.

The first difference in `design.rs`, as an example of the output:

```
Diff in /Users/amrit/fractaldesign/apps/meru/crates/winc-app/src/app/design.rs:1737:
-                            let active_rel = self.active_design_file_rel(Some(Path::new(&info.root)));
+                            let active_rel =
+                                self.active_design_file_rel(Some(Path::new(&info.root)));
```

The full output is too long for this report. To see it, run `cargo fmt --all --check` in `/Users/amrit/fractaldesign/apps/meru`. The test agent did not fix the format, because this round does not change code. The format problems outside the Design side are already a parking lot item for the program to decide.

### Manual check M1

Manual check M1 did not run in this round. M1 needs a person, or an agent with control of a window, to click tabs in a running `meru` binary. This agent had no window control. M1 is for the user. Follow the steps in the spec, section "Testing and validation". Do not replace `/Applications/Meru.app`.

### Summary for round 1

All test suites passed. These are 13 of 13 engine end-to-end steps, 35 of 35 Design unit tests, the engine type check and build, and clippy for `winc-app`. The format check failed with 148 differences. The same differences existed before the sprint, and the sprint adds none. Manual check M1 is open for the user.

## Round 1 (second run)

The sprint ran a second time from commit `8b81fc2`, so the test round 1 ran again. The section above is the first run. It stays in this report without changes.

Date: 2026-12-23. Commit: `8b81fc2`, with the sprint changes not committed. Node: `v26.8.2`. The size of the `target` folder at the start of the run was 9.5 GB.

### Changed areas

The command `git status --short` and the command `git diff --stat` show changes in these areas:

- `engine/`: `engine/e2e/nested-svelte.e2e.mjs` (20 new lines, Step 5b).
- Design code in `crates/winc-app`: `crates/winc-app/src/app/design.rs` (480 new lines, 5 changed lines).
- Documents: `docs/design-program/SPRINTS.md`, the spec, the implementation report, and this report.

`crates/meru-design` did not change, so its check did not run.

### Results

| Suite | Command | Pass | Fail | Skip | Time (wall) |
| --- | --- | --- | --- | --- | --- |
| Engine type check | `cd engine && npx tsc -p tsconfig.json --noEmit` | Pass (exit 0) | 0 | 0 | 1.0 s |
| Engine build | `cd engine && npm run build` | Pass (exit 0) | 0 | 0 | 0.8 s |
| Engine end-to-end, `rta-ui.e2e.mjs` | `cd engine && npm run test:e2e` | 6 | 0 | 0 | 15.0 s for both files |
| Engine end-to-end, `nested-svelte.e2e.mjs` | `cd engine && npm run test:e2e` | 7 | 0 | 0 | (included above) |
| Design unit tests in `winc-app` | `nice -n 10 cargo test -j 2 -p winc-app --lib design` | 35 | 0 | 0 ignored, 578 filtered out | 0.8 s (tests 0.20 s) |
| Clippy for `winc-app` | `nice -n 10 cargo clippy -j 2 -p winc-app --all-targets -- -D warnings` | Pass (exit 0, no warnings) | 0 | 0 | 0.5 s |
| Format check for `design.rs` | `rustfmt --edition 2024 --check crates/winc-app/src/app/design.rs` | Pass (37 `Diff in` lines, 37 at `HEAD`) | 0 new | 0 | under 1 s |

The Rust commands ran with `~/.cargo/bin` added to the `PATH` of the agent shell. Cargo used the build output from the implementation agent, so the Rust times are short. The tests ran fresh.

The format check follows the rule of the program README. `rustfmt` exits with code 1, because old differences exist. The rule compares the count of `Diff in` lines before and after the sprint:

- With the sprint changes: 37 lines, 33 in `design.rs` and 4 in `design/inspector.rs`.
- At `HEAD`: 37 lines, 33 in `design.rs` and 4 in `design/inspector.rs`. The test agent copied the `HEAD` versions of `design.rs`, `design/edits.rs`, and `design/inspector.rs` to a temporary folder, ran the same command there, and deleted the folder.

The count did not increase, so the check passes.

### Engine end-to-end steps

The engine tests use a real Playwright browser against the `fracta` and `yuj` projects. All steps passed:

```
PASS: Step 1 — Component Mode Boot & Global CSS Loaded (ButtonRoot.svelte)
PASS: Step 2 — Auto-Selection, Non-Empty Layers, and Live DOM Runtime Snapshot on Open
PASS: Step 3 — Clicking ButtonRoot in Select Mode Emits select + Draws Selection Box (<surface-overlay>)
PASS: Step 4 — Live Prop Change Updates Real DOM & Re-Emits Live dom-state
PASS: Step 5 — Interact Mode Passes Real Browser Clicks Through & Hides Selection Overlay
PASS: Step 6 — Page Mode (/components/button) + Live draft.sync HMR Without Disk Write
Summary: 6/6 steps passed
PASS: Step 1 — Nested project.open on fracta workspace discovers fracta/ui + pages + components
PASS: Step 2 — BF-003: activeFile inside node_modules still resolves fracta/ui
PASS: Step 3 — Nested project.open on yuj workspace (Vite 8 in ui/) discovers yuj/ui
PASS: Step 4 — Page Mode (/) on fracta boots bridge, renders non-empty layers/DOM, zero page errors
PASS: Step 5 — Component Mode mounts App.svelte and switches in-place to Status.svelte with global styles
PASS: Step 5b — B21: repeated project.open on apps/ follows activeFile from fracta/ui to yuj/ui
PASS: Step 6 — Zero leaked child processes on daemon shutdown
Summary: 7/7 steps passed
```

### Tests that the spec names

Each test that the technical part of the spec names ran and passed:

| Test | Spec items | Result |
| --- | --- | --- |
| `design_follow_target_finds_owning_nested_project` | B1 | Pass |
| `design_follow_target_rejects_ineligible_files` | B5 | Pass |
| `design_follow_request_after_tab_change` | B2, B3, B4, B12, B13, B15, B16 to B18 | Pass |
| `design_clear_project_state_keeps_window_state` | B6, B7, B8, B14 | Pass |
| `design_project_open_response_uses_active_page_route` | B9, B9a | Pass |
| `select_design_file_syncs_pages_components_and_ignores_non_svelte` | B19 | Pass |
| `handles_daemon_and_bridge_events_cleanly` | Existing event flow | Pass |
| Engine `nested-svelte.e2e.mjs` Steps 1 to 6 | B20 | Pass |
| Engine `nested-svelte.e2e.mjs` Step 5b | B21 | Pass |

### Failures

No suite failed in this run. No test was skipped. `rustfmt` exited with code 1 because of the old differences, but the count rule for the format check passed.

### Manual check M1

Manual check M1 did not run in this run. M1 needs a person, or an agent with control of a window, to click tabs in a running `meru` binary. This agent had no window control. M1 is for the user. Follow the steps in the spec, section "Testing and validation". Do not replace `/Applications/Meru.app`.

### Summary for round 1 (second run)

All suites passed. These are 13 of 13 engine end-to-end steps, 35 of 35 Design unit tests, the engine type check and build, and clippy for `winc-app`. The format check for `design.rs` also passed, with 37 `Diff in` lines before and after the sprint. Nothing failed and nothing was skipped. Manual check M1 is open for the user.
