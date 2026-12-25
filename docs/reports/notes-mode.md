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

## Rebuild

The first build scanned synchronously on every click (the window froze) and
walked into folders a marker had already claimed (a removed include stayed
visible). The rebuild scans on a background thread and stops descending at a
marker folder: `files` and `include` in that folder's yaml are the whole rule.
Rows are drawn like file-tree rows (chevron, folder icon, file-kind icon,
indent guides) and groups and folders collapse. A filter field at the top
narrows by file name; Enter opens the first match. Editor find and replace
work in every opened note, as in any file.

## Second build

Right-click a group label: New Note, Add Existing File, Add Existing Folder. Adding a folder writes `.fdesign-md.yaml` in it when it has none, which makes it applicable. Adding a file does the same for its folder and opens the file.

The Browser tab shows a dev server in the panel. Type an address, press Enter or Go. Reload reloads it. Pop Out opens it in the system browser window. There is no separate Meru-chrome browser window.
