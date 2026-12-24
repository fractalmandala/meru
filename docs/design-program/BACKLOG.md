---
title: Design backlog
type: program
status: in-progress
created: 2026-12-23
updated: 2026-12-24
---

# Design backlog

The items are in order of priority. Each item must fit in one sprint. If an item is too large, split it into two items before its sprint starts. Size S is less than one hour of work. Size M is a few hours of work.

## Next

| ID | Item | Reason | Size |
| --- | --- | --- | --- |
| X-02 | One agent in both windows, through files: Meru keeps the frames of a Doop canvas as HTML files in the project and syncs them both ways (live), writes a frame screenshot to a file on request, and the Doop window gets a chat panel that is the same pi session as Meru's Agent tab. No MCP. | The user decided (2026-12-24): frames as files, plus a chat panel in the Doop window on the same session. | L |
| X-03 | Live frames of the Svelte app on the canvas. A new kind of canvas frame shows one route or one component of the project's running Svelte app, from the same `vite dev` server and design engine that Design view uses. Many live frames sit side by side on one board: pages, components, and breakpoints. Selection and edits go through Meru's design engine into the `.svelte` source, so the code stays the source of truth. Doop's own HTML editing stays off for live frames, because a reload would lose those edits. Doop's static frames stay for sketches. Design view stays as the focused view of one page. Needs: a link between each live frame and Meru (selection, layers, inspector values), and an inspector for the canvas window or a link to the one of the code window. Sprint 005 allows content from loopback addresses on the canvas, and the dev server runs there. | The user decided (2026-12-24): what Design view shows for a Svelte project opens on the canvas, as live frames. | L | Split into sprint 006a (live frames show the app) and sprint 006b (select and edit through Meru) on 2026-12-25.
| X-05 | Code to design and design to code for Rust GPUI apps on the canvas. A GPUI app has no live web page, so it needs its own approach. | Split from X-03 (2026-12-24). | L |
| X-04 | `cargo xtask dmg` packs the built personal Doop into `Meru.app/Contents/Resources/doop`, so one install has both. | Follows from X-01 (one unit). | M |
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

Lane (`/Users/amrit/projectguppy/lane-main`) is under the Apache 2.0 license. When a sprint takes code from Lane, it keeps the Lane license notice and adds a line to `NOTICE`.

## Parking lot

These problems are outside the Design side. Sprints do not work on them unless the user moves them to the list above.

- The test `chat_model_chip_scroll` depends on how fast the real `pi` loads the models of its providers. When pi reports only the `anthropic` models, the test fails. Found in sprint 004.
- The IDEA key preset has no keys for "View: Toggle Right Panel" and "View: Toggle Bottom Panel". Found in sprint 004.

- Some code comments in `winc-pty`, `winc-app`, and `winc-version` name scripts from the `release/` folder. That folder was removed.
- The first commit on `origin` contains `engine/node_modules` (576 files) and `engine/dist` (26 files).
- `cargo fmt --all --check` fails at commit `90cd6e7`, before sprint 001. The command reports differences in about 30 files, in `meru-design`, `winc-app` (also the Design files), `winc-editor`, `winc-lsp`, and `winc`. Sprint 001 made its new code match `rustfmt`, but it did not format the old code.

## Done

| ID | Item | Sprint |
| --- | --- | --- |
| X-01 | Meru Canvas: the personal Doop (`apps/doop`) as one unit with Meru, opened with ⌘Y, Mode > Canvas, or the Canvas segment of the top bar pill. | 005 |
| E-03, E-04, E-05 | One shortcut for each side (⌘B, ⌘⌥B, ⌘J), the tools as fixed tabs in the panels, and a saved Fractalstyler styles folder and pins. | 004 |
| C-09, C-10 | The model list scrolls, and the model picker is a catalog: search, provider chips with counts, two-line rows, favorites, and a thinking level selector in the chat footer. | 003 |
| T-01 | The 452 raw themes (Base16, Fracta, Vecta) are converted to Meru themes by `scripts/themes/convert-raw-themes.mjs`, which installs them into `~/Library/Application Support/meru/themes`. | 003 |
| E-02 | OKLCH color boxes in percent and decimal form, with one copy of the OKLCH code in `winc-editor`. | 003 |
| E-01 | A breadcrumb bar under the tab header. A click on a folder opens its file list, and a click on the file name opens the outline. | 003 |
| C-01 | Agent chat with `@` mentions and a model picker. The Agent tab runs the pi agent through `pi_chat_core` (now `crates/pi_chat_core`), with a whole-project `@` list, an access mode picker, and a model picker. | 002 (revision 1) |
| None | Open nested Svelte and Vite projects (`fracta/ui`, `yuj/ui`) in Design, with `App.svelte` and any component. | Before the program |
| D-01 | Follow the active file across nested projects. When the active `.svelte` tab belongs to a different Svelte project in the open folder, Design opens that project. | 001 |
