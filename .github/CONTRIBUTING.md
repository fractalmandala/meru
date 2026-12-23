# Contributing to Meru

Thank you for helping improve Meru. This guide explains how to propose a change.

## Before You Start

- Search the existing issues and pull requests first.
- For a larger change, such as a new feature or a change to the rendering pipeline, open an issue
  and discuss it before writing code.
- Report security problems privately as described in [SECURITY.md](SECURITY.md), not in a public
  issue.
- Meru is a fork of [Winc](https://github.com/DEEIX-AI/Winc). If a fix also applies to Winc,
  consider contributing it upstream too.

## Setting Up

Meru builds with Rust 1.99.1; `rust-toolchain.toml` selects the toolchain and installs rustfmt and
clippy. Design mode also needs Node.js and a built engine (`cd engine && npm install && npm run build`).

```bash
cargo run --release                 # build and run
cargo xtask test                    # test the crates changed since HEAD
```

## Before Opening a Pull Request

Run these checks; all of them must pass without warnings:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask test --all
```

For changes to the design engine, also run `npm run build` and `npm run test:e2e` in `engine/`.

## Guidelines

- Keep each pull request focused on one change. Do not mix in unrelated refactoring or formatting.
- Add tests for fixed bugs and new behavior. Show visual changes with before and after screenshots.
- Put logic in the crate that owns it (see the crate table in the [README](../README.md)).
- Avoid new dependencies unless they are clearly needed.
- Interface strings live in the Fluent bundles of `winc-i18n`. Add new strings in English
  (`en-US`), Simplified Chinese (`zh-CN`) and Traditional Chinese (`zh-Hant`).

## Commit Messages

Write commit subjects and pull request titles in the form `type: subject`, where `type` is one of
`build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, or `test`.
For example: `fix: keep the cursor column after undo`.

## License

Your contributions are licensed under the
[GNU General Public License, version 3 or later](../LICENSE), the same as the rest of Meru.
