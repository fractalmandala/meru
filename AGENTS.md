# Meru agent rules

Meru is a fork of Winc. This file gives the rules for agents that work in this repository.

## Design program

The Design side of Meru improves in small sprints. Read `docs/design-program/README.md` before you work on a sprint. That file gives the process, the rules, and the checks.

## Document rules

All documents in `docs/` use Plain mode of the `simple-english` skill (`/Users/amrit/.fdesign/skills/simple-english/SKILL.md`).

Every document in `docs/` starts with this YAML frontmatter:

```yaml
---
title: <short title>
type: spec | report | test-report | program
sprint: "<NNN>"          # omit for program documents
backlog: <D-NN>          # omit for program documents
status: draft | approved | in-progress | done | blocked
created: <YYYY-MM-DD>
updated: <YYYY-MM-DD>
---
```

Each sprint uses one name, `sprint-<NNN>-<slug>`, for example `sprint-001-follow-active-project`. The documents for a sprint are at these paths:

| Document | Path |
| --- | --- |
| Spec (product and technical parts) | `docs/specs/sprint-<NNN>-<slug>/spec.md` |
| Implementation report and verification record | `docs/reports/sprint-<NNN>-<slug>.md` |
| End-to-end test report | `docs/test-reports/sprint-<NNN>-<slug>.md` |

## Build rules

- Run Rust builds at low priority on two cores, and only for the crates that changed: `nice -n 10 cargo <command> -j 2 -p <crate>`.
- Do not replace `/Applications/Meru.app`. The user installs new builds.
- Do not push to `origin`. Make local commits only.
