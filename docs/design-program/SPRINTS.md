---
title: Sprint tracker
type: program
status: in-progress
created: 2026-12-23
updated: 2026-12-24
---

# Sprint tracker

Each row is one sprint. The status values are `spec ready`, `approved`, `in progress`, `verified`, `done`, and `blocked`. A sprint is `verified` when its verification record passes and its live check did not run yet. The size columns give the size of the `target` folder at the start and at the end of the sprint.

| Sprint | Backlog | Title | Status | Spec | Report | Test report | Target at start | Target at end | Commit |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 001 | D-01 | Follow the active file across nested projects | done | [spec](../specs/sprint-001-follow-active-project/spec.md) | [report](../reports/sprint-001-follow-active-project.md) | [test report](../test-reports/sprint-001-follow-active-project.md) | 8.8G (first run), 9.5G (rerun) | 4.5G | `5d4abf0` |
| 002 | C-01 | Agent chat with @ mentions | done (revision 1) | [spec](../specs/sprint-002-agent-chat-mentions/spec.md) | [report](../reports/sprint-002-agent-chat-mentions.md) | [test report](../test-reports/sprint-002-agent-chat-mentions.md) | 5.0G (first run), 985M (revision 1) | 4.3G (revision 1), 0.9G after the live check | `6574ddf` (first run), `8d17db7` (revision 1) |
| 003 | C-09, C-10, T-01, E-02, E-01 | Model picker, theme sets, OKLCH color boxes, and the breadcrumb bar | done | [spec](../specs/sprint-003-picker-themes-oklch-breadcrumbs/spec.md) | [report](../reports/sprint-003-picker-themes-oklch-breadcrumbs.md) | [test report](../test-reports/sprint-003-picker-themes-oklch-breadcrumbs.md) | 1.9G (first run), 4.5G (rerun) | 7.1G before the live check; 1.1G after the live check (`target/debug` deleted) | `202c419` |
| 004 | E-03, E-04, E-05 | Panel shortcuts, tool tabs in the panels, and a saved styles folder | done | [spec](../specs/sprint-004-panels-and-styles-folder/spec.md) | [report](../reports/sprint-004-panels-and-styles-folder.md) | [test report](../test-reports/sprint-004-panels-and-styles-folder.md) | 1.1G | 12G, then 6.3G (incremental deleted); after the live check: 1.1G (`target/debug` deleted) | `fd8b65f` |
| 005 | X-01 | Meru Canvas, a personal Doop built into Meru | closed by the owner | [spec](../specs/sprint-005-personal-doop/spec.md) | [report](../reports/sprint-005-personal-doop.md) | [test report](../test-reports/sprint-005-personal-doop.md) | 1.1G | 9.5G, 1.6G after deleting target/debug | `804d764`, fixes `df194cb`, key change `0b42f34` |
| 006a | X-03 | Live frames of the Svelte app on the canvas | verified; dev-server change approved, implementing | [spec](../specs/sprint-006a-live-frames/spec.md) | | | | | |
| 006b | X-03 | Select and edit a live frame through Meru | paused by the canvas pivot (2026-12-25) | [spec](../specs/sprint-006b-live-frames-link/spec.md) | | | | | |
| 007 | X-06 | Meru Canvas | verified (live check pending) | [spec](../specs/sprint-007-meru-canvas/spec.md) | [report](../reports/sprint-007-meru-canvas.md) | [test report](../test-reports/sprint-007-meru-canvas.md) | 10G | 10G (incremental deleted in the take-in) | `3250aec`, see git log |
