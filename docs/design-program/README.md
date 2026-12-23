---
title: Meru Design improvement program
type: program
status: in-progress
created: 2026-12-23
updated: 2026-12-23
---

# Meru Design improvement program

This program improves Meru in small sprints. A sprint is one backlog item, or a small set of items that the user groups into one sprint, from spec to verified code. A grouped sprint implements its items one after another, and has one verification and one live check. The Design side and agent chat keep priority. The program works on any part of Meru when the user asks. The Design side is these parts of the code:

- `engine/`, the Node design engine.
- `crates/meru-design`, the Rust client for the engine.
- The Design mode code in `crates/winc-app`: `src/app/design.rs` and `src/view/design/`.

Agent chat is a chat panel in Meru that runs the pi agent. It uses the engine crate `pi_chat_core` from `/Users/amrit/fractaldesign/modules/pi-chat`. Its code is in new chat files in `crates/winc-app` and in any new crate that the chat spec names.

## Files

| File | Use |
| --- | --- |
| [BACKLOG.md](BACKLOG.md) | The list of work items, in order of priority. |
| [SPRINTS.md](SPRINTS.md) | The tracker. It has one row for each sprint, with its status, its documents, and the size of the `target` folder. |
| [orchestrator/meru-design-sprint.js](orchestrator/meru-design-sprint.js) | The workflow script that runs a sprint. |
| `docs/specs/`, `docs/reports/`, `docs/test-reports/` | The documents of each sprint. `AGENTS.md` gives the names and the frontmatter. |

## Sprint process

A sprint has two parts. The user approves the spec between the two parts. After the approval, the sprint runs to the end without the user.

### Part 1: Plan

1. The orchestrator takes the top item from `BACKLOG.md` and gives it the next sprint number.
2. A spec agent follows the `write-specs` skill. It writes the product part and the technical part of the spec in one document. The behavior items are numbered, and each item can be tested.
3. The spec agent adds a row to `SPRINTS.md` with the status `spec ready`.
4. The orchestrator stops and shows the spec to the user.

The user reads the spec. The user can ask for changes. When the user approves the spec, its status changes to `approved`. This approval replaces the separate stops in `write-specs` and `implement-specs`.

### Part 2: Run

1. Housekeeping. An agent measures the `target` folder and writes the size in `SPRINTS.md`. It applies the size rules below.
2. Implement. An agent follows the `implement-specs` skill. It writes the code and the tests, and it writes the implementation report. If the work shows that the approved behavior must change, the agent updates the spec and writes the reason in the report. It does not stop to ask the user.
3. Test. An agent follows the `running-e2e-tests` skill. It runs the end-to-end tests and the sprint tests, and it writes the test report.
4. Verify. A new agent follows the `verification-before-completion` skill. It runs every check again and reads the full output. It compares each numbered behavior in the spec with the evidence and with the `git diff`. For each new regression test, it does a red-green check: the test must fail without the fix and pass with the fix. It writes the verification record at the end of the report.
5. Fix loop. If verification fails, the implementation agent gets the list of failures and fixes them. Then steps 3 and 4 run again. This loop runs three times at most. After the third failure, the sprint status is `blocked`, and the report gives the evidence.
6. Close. If the spec has a live check, the close agent sets the status to `verified` and does not set `done`. An agent makes sure that all sprint documents follow the `simple-english` rules. It updates `SPRINTS.md` and `BACKLOG.md`, applies the size rules, and makes one local commit for the sprint.

7. Live check. If the live check runs from a copy of the build, the copy must hold `meru` and `winc-pty` in the same folder. Meru looks for its terminal helper next to its own binary. The orchestrator builds Meru, uses the feature in the real window as the spec says, and saves the screenshots. If a step fails, the sprint goes back to step 2 with the failed step. When all steps pass, the orchestrator writes the result in the test report, sets the status to `done`, and makes a local commit.

A sprint is done only when the verification record and the live check show a pass with fresh evidence. No agent says "done" without that evidence.

## Rules

- Scope: Each sprint stays inside the area of its backlog item. The Design side and agent chat keep priority. Items outside them are in the backlog only when the user asks for them. If an agent finds a problem in another area, it adds the problem to the parking lot in `BACKLOG.md`.
- Small changes: Each change matches the style of the code around it. Do not refactor code that the sprint does not need.
- Builds: Run Rust builds with `nice -n 10 cargo <command> -j 2 -p <crate>`, and only for the crates that the sprint changed.
- Installed app: Do not replace `/Applications/Meru.app`. The user installs new builds.
- Git: Make local commits only. Do not push to `origin`.
- Language: Write all documents in Plain mode of the `simple-english` skill.
- No mocks: Do not use mocks, fake providers, fake processes, stubs, or hand-written output of a real program in any test or check. Tests use the real programs and real data. If a check needs a model, it uses a real model.
- Live check: Each sprint that changes something the user can see or use has a live check in its spec. The live check uses the built feature for real, in the real Meru window. The orchestrator (the main agent) does the live check with window control after the verify step, and saves a screenshot for each step. A sprint is done only after its live check passes.

## Size rules for the target folder

The `target` folder holds the Rust build output. It grows with each build.

1. Measure the folder with `du -sh target` at the start and at the end of each sprint. Write both sizes in `SPRINTS.md`. Cargo makes hard links, so Finder and `du -shl` show a larger number than the real disk use. `du -sh` shows the real disk use.
2. At the end of each sprint, after the live check, delete `target/debug`. It holds several copies of the large crates (for tests, clippy, and the debug build), and the incremental cache alone is a small part of it. Cargo builds it again when the next sprint needs it.
3. If the folder is larger than 8 GB at any measurement, delete `target/debug/incremental` at that time.
4. If the folder is still larger than 12 GB after step 3, delete `target/debug`. Write this in the sprint report.
5. Do not delete `target/release` in a sprint. It holds the built `Meru.app` and the DMG.

## Checks

Run the checks for each area that the sprint changed.

| Area | Command |
| --- | --- |
| `engine/` | `cd engine && npx tsc -p tsconfig.json --noEmit && npm run build && npm run test:e2e` |
| `crates/meru-design` | `nice -n 10 cargo test -j 2 -p meru-design` |
| Design code in `crates/winc-app` | `nice -n 10 cargo test -j 2 -p winc-app --lib design` |
| Any Rust crate | `nice -n 10 cargo clippy -j 2 -p <crate> --all-targets -- -D warnings` |
| Any Rust file | `rustfmt --edition 2024 --check <changed file>`. Count the lines that start with `Diff in`. The count must not be larger than before the sprint. The whole workspace (`cargo fmt --all --check`) has format differences from before the program, so that command is not a pass or fail check. |

## How to start a sprint

The user tells the orchestrator (the main agent) "next sprint". The orchestrator runs the saved workflow `meru-design-sprint` with `mode: "plan"`. After the user approves the spec, the orchestrator runs the same workflow with `mode: "run"`. The orchestrator also gives a `model` argument, for example `anthropic/claude-opus-5-5`. Without it, the agents use the default model of the pi settings. That model can be an offline local model, and then each agent fails with a connection error.
