---
title: Design backlog
type: program
status: in-progress
created: 2026-12-23
updated: 2026-12-23
---

# Design backlog

The items are in order of priority. Each item must fit in one sprint. If an item is too large, split it into two items before its sprint starts. Size S is less than one hour of work. Size M is a few hours of work.

## Next

| ID | Item | Reason | Size |
| --- | --- | --- | --- |
| C-02 | Design context for the agent. The chat agent can read the Design selection: the selected element, its source file and line, its styles and props, and a screenshot of the preview. It can also apply changes through the Design edits. Example: the user selects a button and writes "make this larger". Reference: Lane `ext/core/src/builtin_mcp.rs` (`get_context`, `get_design_spec`, `get_design_screenshot`, `apply_changes`). | This joins Design mode and the chat into one code to design to code loop. | M |
| C-03 | Checkpoints for agent turns. Before the agent changes files, Meru saves a copy of each file. The user can undo all changes of one agent turn. Reference: Lane `ext/core/src/checkpoints.rs`. | The chat runs in "Full access" by default, so the user needs a safe way back. | M |
| C-04 | Skill attachments. In the message box, `$` opens a filtered list of the `SKILL.md` files in the project and in the personal skill folders (`~/.agents/skills`, `~/.fdesign/skills`, and others). The selected skill goes with the message. Reference: Lane `components/ChatSkillPicker.tsx` and `ext/core/src/skills.rs`. | The user keeps many skills and wants to use them from the chat. | S |
| D-02 | Edit attributes in the inspector. The user can change, add, and remove static attributes. The change uses the `setAttr` edit of the engine. | The Attributes section is read-only. The engine already has the edit. | M |
| D-03 | Write prop values to the source. The Props tab gets a "Set in source" action. The action uses the `setProp` edit on the selected component instance. | Values in the Props tab change only the live preview. A reload loses them. | M |
| D-04 | Change the tag of an element. The inspector header gets a tag field that uses the `setTag` edit, for example to change `div` to `section`. | The engine has the edit, but the interface has no control for it. | S |
| D-05 | Edit state styles. The Design tab gets a state picker (hover, focus, active, disabled). Class edits in a state use the `setStateClasses` edit. | The engine has the edit, but the interface has no control for it. | M |
| D-06a | Show component variants and states. Add daemon calls for `Surface.variants` and `Surface.states`, and show the result for the active component. | The engine reads variants, but the daemon does not give them to Meru. | S |
| D-06b | Edit component variants. The user can add a variant prop and set its default with `addVariantProp` and `setVariantDefault`. | The engine has the edits, but the interface has no control for them. Needs D-06a. | M |
| D-07 | Select one of several UIs. When the open folder has more than one Svelte project, show a picker. | Today, Design always selects the first project by folder name (`ui`, `web`, `frontend`, and more). | S |
| D-08 | Custom breakpoints. The user can type a width in addition to Fit, 1280, 768, and 390. Meru keeps the value for each project. | The fixed widths do not match all design systems. | S |
| D-09 | Keyboard shortcuts for Design mode. Add shortcuts and command palette entries for Select and Interact, for the breakpoints, and for Page and Component mode. | Today, these controls work only with the mouse. | S |
| D-10 | Clear dev server errors. When `vite dev` stops, the Design error banner shows the last log lines and the command, with Copy and Retry buttons. | Today, the error is a short status text. | S |
| D-11 | Contrast check in the inspector. For the selected element, the inspector shows the WCAG contrast ratio of its text color on its background, with a pass or fail badge. Reference: Lane `ext/core/src/audit.rs`. | The Design inspector has no accessibility check. | S |
| D-12 | Follow tab changes inside the Design project. When the active `.svelte` tab is a page or a component of the Design project, the preview selects it. | Follow-up from sprint 001. Today, only a click in the file tree selects a file in the preview. A tab change does not. | S |
| C-05 | Sessions list and settings page for the agent chat. `pi_chat_core` has the data for them. The model picker is in sprint 002, revision 1. | Follow-up from sprint 002. | M |
| C-06 | Markdown in agent answers, and text selection and copy in the transcript. | Follow-up from sprint 002. Today, an answer shows its Markdown source as plain text, and the user cannot copy it. | M |
| C-07 | Image and file attachments in the composer of the agent chat. | Follow-up from sprint 002. Today, a message is only text. | M |
| C-08 | Mention list speed in large projects. The chat mention list uses its own extra paths in the shared Quick Open `FileIndex`, and it checks each folder at each change of the query. | Follow-up from sprint 002, revision 1. A chat query replaces the cached extra paths of the last Quick Open search, and a project with many folders can make the list slow. | S |
| D-13 | Make step 4 of `nested-svelte.e2e.mjs` stable. The step waits 10 seconds for a non-empty `layers` message on `fracta`. | Found in sprint 002. The step failed one time in five runs, with a machine load of about 5. | S |
| E-01 | Status: verified in sprint 003, live check pending. Breadcrumb bar in the editor. Under the tab header, the open file's path from the open folder to the file, with chevrons. A click or Command+click on a segment opens that folder's file list at that place, as VS Code does. | The user asked (2026-12-23). Today Meru shows the path only in the tab title. | M |
| E-02 | Status: verified in sprint 003, live check pending. OKLCH color boxes. In JSON, CSS and Markdown files, a clickable color box next to `oklch(…)` codes, in percent form (`77.4% 0.15 57`) and decimal form (`0.77 0.15 57`), with alpha. The click cycle and the picker work as for hex and rgb. The OKLCH conversion code moves from the OKLCH Lab tool into `winc-editor`, so both use one copy. | The user asked (2026-12-23). The swatch code (`crates/winc-editor/src/document/swatches.rs`) knows hex, rgb and hsl only. | M |
| T-01 | Status: verified in sprint 003, live check pending. Adopt the raw theme sets. Convert the 452 themes in `docs/themes-raw` (338 Base16, 38 Fracta, 76 Vecta) from the Fractalstyler format to Meru's theme format, and install them as Meru themes. A converter script maps each set's color roles onto Meru's theme schema (frame, card, popup, text, accent, git, diff, syntax). The converter is kept in the repository, and its output is checked. | The user asked (2026-12-23) and put the files in `docs/themes-raw`. | M |
| C-09 | Status: verified in sprint 003, live check pending. Fix the scroll of the model list in the chat panel. The wheel does not scroll the model list popover. | Found in the sprint 002 live check. | S |
| C-10 | Status: verified in sprint 003, live check pending. Richer filtered model picker, catalog style (user example, 2026-12-23). One popover above the composer, one flat list, no provider rail. The wheel scroll defect (C-09) is fixed in the same sprint, because both touch the same files.
    - Search field at the top, across all providers.
    - Filter chips under the search: "Favorites" first, then one chip per provider, each with the count. The chips scroll sideways.
    - Rows have two lines: the model name (line 1) and gray metadata (line 2): the context window from `PiModel::context_label()`, and a small "reasoning" mark when `PiModel::reasoning` is true. A rounded tile on the left holds the first letter of the provider (Meru has no brand logos).
    - A star on each row toggles a favorite and writes `favorite_models` in `pi-chat.json`. The active model row has a filled background and a check mark.
    - Favorites show under a "FAVORITES" group header, above the other models.
    - A footer row shows the total count, for example "92 models".
    - The effort selector (thinking level) is not in the popover. It is a small "Low ▾" selector next to the model button in the chat footer, from the `ThinkingLevel` of `pi-chat.json`.
    | Follow-up from the sprint 002 live check. The user gave two examples: a provider-rail settings panel (A) and a flat catalog (B). B fits Meru: the user picks among many models fast, and the popover stays anchored to the composer. | M |

Lane (`/Users/amrit/projectguppy/lane-main`) is under the Apache 2.0 license. When a sprint takes code from Lane, it keeps the Lane license notice and adds a line to `NOTICE`.

## Parking lot

These problems are outside the Design side. Sprints do not work on them unless the user moves them to the list above.

- Some code comments in `winc-pty`, `winc-app`, and `winc-version` name scripts from the `release/` folder. That folder was removed.
- The first commit on `origin` contains `engine/node_modules` (576 files) and `engine/dist` (26 files).
- `cargo fmt --all --check` fails at commit `90cd6e7`, before sprint 001. The command reports differences in about 30 files, in `meru-design`, `winc-app` (also the Design files), `winc-editor`, `winc-lsp`, and `winc`. Sprint 001 made its new code match `rustfmt`, but it did not format the old code.

## Done

| ID | Item | Sprint |
| --- | --- | --- |
| C-01 | Agent chat with `@` mentions and a model picker. The Agent tab runs the pi agent through `pi_chat_core` (now `crates/pi_chat_core`), with a whole-project `@` list, an access mode picker, and a model picker. | 002 (revision 1) |
| None | Open nested Svelte and Vite projects (`fracta/ui`, `yuj/ui`) in Design, with `App.svelte` and any component. | Before the program |
| D-01 | Follow the active file across nested projects. When the active `.svelte` tab belongs to a different Svelte project in the open folder, Design opens that project. | 001 |