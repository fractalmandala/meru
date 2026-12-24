---
title: Meru Canvas, test report
type: test-report
sprint: "005"
backlog: X-01
status: done
created: 2026-12-24
updated: 2026-12-24
---

# Meru Canvas, test report

The automated checks are in the verification records of `docs/reports/sprint-005-personal-doop.md`.

## Live check

Date: 2026-12-24. The user ran the build in `/tmp/meru-live` on the folder `/Users/amrit/fractaldesign/apps/fracta` and reported that all steps passed:

1. Open the canvas: "Starting the canvas…", then the canvas "fracta", with no sign-in.
2. Draw a frame, add text, add a page, and export a PNG.
3. The prompt bar, Share, avatars, Integrations, and "Connect AI" are not there.
4. ⌘` goes between the code window and the canvas window. The Window menu lists the canvas window.
5. In the canvas window, ⇧⌘P opens the Command Palette and ⌘P opens Quick Open in the code window. ⌘Z undoes the last canvas edit.
6. The canvas follows Meru's light and dark mode.
7. After ⌘W and a new open, the same canvas opens in the same place.
8. After ⌘Q, `pgrep -fl server/index.ts` prints nothing. At the next start, the canvas window opens again.

Result: pass.
