# Meru

A custom port of [Winc](https://github.com/DEEIX-AI/Winc) - a desktop editor built with Rust and CPUI.
I've modified it to fit some of the things im used to in VS code.
- a sidebar markdown quick notes panel
- always accessible global style files
- ui conversion tools for oklch, rgb, hex color code conversions and sampling

Most importantly, a code-to-design-to-code functionality that opens any Svelte projects in direct design mode also. 

<img src="/meru.png" alt="meru app" style="width: 100%; height: 540px; object-fit: cover"/>

## Overview

Meru is a modified version of [Winc](https://github.com/DEEIX-AI/Winc), a desktop editor built with Rust and [CPUI](https://github.com/DEEIX-AI/cpui). It keeps Winc's speed: upstream Winc measures a cold start to first frame in about 95 ms, 35 MB of memory with a 100 MB file open, and about 1 ms from keystroke to frame.

## Features

| Area | Capabilities |
| --- | --- |
| Design | A **Code \| Design** switch opens Svelte, SvelteKit and Vite + Svelte projects in a live design view, in Page mode (whole app or route) or Component mode (one `.svelte` file at a time), with unsaved edits shown live. Projects nested in a subfolder such as `ui/` are found automatically |
| Editing | Multiple cursors, find and replace, split panes, native input methods, smooth scrolling in gigabyte-sized files, interactive color picker, and a Vim mode that also works in previews, the file tree, and Git logs |
| Syntax | Highlighting for common programming, markup, data, and configuration languages, with lightweight go-to-definition and find usages that need no language server |
| LSP | Language Server Protocol support with completions, hover, diagnostics, inlay hints, go-to-definition, find references, rename, and code actions, using built-in or project-selected servers |
| Formatting | Whole-file formatting through rustfmt, Prettier, Black, Ruff, gofmt, and other external tools |
| Preview | Live-editable Markdown with outline, math, and Mermaid diagrams, plus images, SVG, PDF and LaTeX (macOS and Windows, and PDF on Linux with poppler-utils), Word documents, and spreadsheets, with the source one click away |
| Git | Multi-repository support, worktrees, side-by-side diffs with word-level highlights, all uncommitted changes in one tab, staging area or checkbox commits, hunk staging, push, commit graph with branch tree and working-tree comparison, and blame |
| Project | A file tree, quick open, and project search that follows `.gitignore` and `files.exclude`, in the sidebar or a dialog, with results as a list or a tree |
| Terminal | An integrated terminal with split panes, tab groups, independent light/dark theme, and automatic project Python environments; save run configurations in `.winc/run.json` (the `.winc` folder name is kept from Winc), or run the current Python or shell script in the terminal |
| Remote | SSH remote: edit, search, format, use Git, and open terminals in folders on Linux, macOS and Windows hosts; on Windows, open folders in WSL distributions |
| Plugins | Extensible plugin system for custom commands, themes, languages, and language servers |
| Interface | Built-in light and dark themes, custom themes from JSON files, and a complete interface in English, Simplified Chinese, and Traditional Chinese |
| Modules | Git, the terminal, SSH remote, LSP, and plugins can each be turned off; the start page sets up appearance, theme, language, and modules on first launch |

On touchscreens, tap to press buttons and place the caret, double-tap to select a word, swipe to scroll, drag scrollbars and dividers, and hold for 500 ms to open the context menu. On Windows, the title bar and window edges also respond to touch, with the same snapping as the mouse.

Image, SVG, and PDF previews zoom with Ctrl (⌘ on macOS) and the wheel, a pinch, or Ctrl/⌘ with `+`, `-`, and `0`, keeping the point under the pointer in place. Scroll or drag to pan, and double-click to fit the window again.

To use Pyright for Python in one project, put `{"lsp":{"select":{"python":"pyright-langserver"}}}` in that folder’s `.winc/config.json`. Choose a program name from the language’s configured commands, or from its built-in servers if no commands are configured. To use the server installed in the project’s own environment (`.venv`, `node_modules/.bin`, and similar), use `"environment"` as the value. Meru asks for confirmation before starting the selected server. If the name isn’t recognised, Meru falls back to the default server and shows a warning.

Open **Settings › Plugins › Browse** to get the official Winc plugin list (Meru uses the upstream Winc list). Meru downloads the listed commit from GitHub, verifies the selected plugin’s files, and installs only that plugin. Updates follow the versions in the list.

For manual installation, choose **Add Plugin** and select a Git URL, a folder or a ZIP archive. A repository keeps its plugins in `plugins/<directory>/plugin.json`. You can select the repository, its `plugins/` folder or an individual plugin folder. GitHub source ZIPs are also supported. When a source contains several plugins, choose which ones to install. Plugins installed from a Git URL check for updates on the repository’s default branch. Folder and ZIP installations are updated by installing a new copy.

## Platforms

Meru is developed and tested on macOS (Apple silicon). The code inherited from Winc also targets Linux and Windows, but Meru does not publish packages for them. Meru has no update channel: install new versions by building from source.

## Design Mode

Design mode needs:

- **Node.js** on `PATH`, or the path to `node` in the `MERU_NODE` environment variable.
- **The design engine**, built once: `cd engine && npm install && npm run build`. To use an engine somewhere else, set `MERU_ENGINE_DIR`.

To use it, open a project folder and click **Design** in the `Code | Design` switch at the right of the tab bar. The folder can be the Svelte project itself or a folder that contains it, for example a repository with the UI in `ui/`.

- **Page mode** runs the project's own `vite dev` and shows the whole app or a route.
- **Component mode** shows one component. It opens the active `.svelte` tab, or `src/App.svelte` by default. Open another `.svelte` tab to switch.

Project files are not changed: unsaved edits are sent to the preview as drafts.

## Building from Source

Meru builds with Rust 1.99.1; `rust-toolchain.toml` selects the toolchain automatically.

```bash
cargo run --release                 # build and run
cargo run --release -- <path>       # open a file or folder
cargo xtask dmg                     # build Meru.app and a .dmg in target/release
```

Settings and state are stored in the same place as Winc's (`~/Library/Application Support/winc` on macOS).

## Development

```bash
cargo xtask test                    # test the crates changed since HEAD on macOS and Linux
cargo xtask test --all              # test the whole workspace on macOS and Linux
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
cargo xtask bench                   # measure startup, memory, and scrolling against budgets
```

On Windows, use `cargo test --workspace --locked --no-fail-fast` to test the whole workspace.

The interface is written in Rust. Windows come from winit, and rendering is done on the CPU by [CPUI](https://github.com/DEEIX-AI/cpui)'s renderer, `cpui-render`. On macOS, frames are written directly to an IOSurface.

The workspace is split into crates by responsibility. The crates keep their upstream `winc-*` names. The executable is named `meru`.

| Crate | Responsibility |
| --- | --- |
| `winc-core` | Text, editing, undo, and diffing, independent of the interface |
| `winc-syntax` | Syntax highlighting: built-in `limn` grammars and runtime hybrid-DFA language definitions |
| `winc-search` | Project search, `.gitignore` and `files.exclude` filtering, and background search workers |
| `winc-lsp` | Language Server Protocol client, server lifecycle, and protocol types |
| `winc-editor` | Editor logic: documents, file tree, Git, and formatting |
| `winc-emoji` | Emoji metadata and lookup tables |
| `winc-vim` | Vim mode without the interface: key notation, the command table, parsing, and evaluation |
| `winc-backend` | File system access for local paths and for paths on remote hosts |
| `winc-server` | The server process that runs on a remote host and serves file operations over SSH |
| `winc-watch` | Watches folders on the machine that holds them (WSL distributions, remote hosts) |
| `winc-preview` | Previews for images, SVG, Markdown, PDF, Word documents, and spreadsheets |
| `winc-typeset` | Layout for the Markdown preview |
| `winc-pty` | Terminal emulation and the pseudo-terminal helper process |
| `winc-config` | Configuration and state files |
| `winc-i18n` | Interface strings (Fluent bundles) |
| `winc-version` | The product version, read from the `VERSION` file |
| `winc-app` | The application: windows, events, and views |
| `meru-design` | Design mode: the client for the Node design engine in `engine/` |
| `winc` | The `meru` executable's entry point, which only calls into `winc-app` |
| `xtask` | Development automation: tests, benchmarks, and packaging |

## Contributing

Issues and pull requests are welcome at [github.com/fractalmandala/meru](https://github.com/fractalmandala/meru). For changes that also apply to Winc itself, consider contributing upstream to [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc).

## Acknowledgements

Meru is built on [Winc](https://github.com/DEEIX-AI/Winc) by Chenyme and [DEEIX AI](https://deeix.com), and on [CPUI](https://github.com/DEEIX-AI/cpui). To support the original project, see [winc.si/sponsor](https://winc.si/sponsor).

## License

Meru is licensed under the [GNU General Public License, version 3](LICENSE) or (at your option) any later version, the same as Winc. See [NOTICE](NOTICE) for the copyright notices of Winc and third-party components.
