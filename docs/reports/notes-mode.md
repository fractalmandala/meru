---
title: Notes mode
type: report
status: in-progress
created: 2026-12-25
updated: 2026-12-25
---

# Notes mode

This report records the first build of notes mode from `meru-notes-mode.md`.

## What changed

The left sidebar has a Notes tab. It lists markdown files from folders that contain `.fdesign-md.yaml`, grouped as Fdesign, Projects, Wiki, Archive, Notes, and Other. Click a file to open it. Click the Notes tab again to return to the file tree.

A plus button, left of the view tabs, creates a timestamped markdown file in the quick-notes folder and opens it. That works from any sidebar view.

Hungnotes uses that same folder. Settings, Files, Notes folder can change the path (`files.notesDir`). Opening Hungnotes no longer creates a blank file. It opens the newest note, or stays empty when the folder has none.

## Not in this build

A right-click on a group label does not yet offer Add file or Add folder. The plus button is the way to add a note.

The browser panel for live servers is not in this build.
