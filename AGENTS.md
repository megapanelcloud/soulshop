# Agent guide for this plugin

This repository is a plugin for [Soulshale](https://github.com/hthoene/soulshale), a Minecraft
Java server. Before you change anything, read the guide
[Building plugins with an AI agent](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-agents.md).
It explains owners and threads, where to look up events and functions, and the rules below
with examples.

## This plugin

- Kind: native (Rust)
- Oldest Soulshale release supported: `v0.1.0-beta.39+mc26.4.1` (the SDK is pinned to it in
  `Cargo.toml`)
- Build: `cargo build --release`; `scripts/package.sh` writes the `.soul` package
- Test: `cargo test` for the logic; on a local server with
  [soulshale-bots](https://github.com/hthoene/soulshale-bots), with soulshale-placeholders installed,
  an economy plugin and players in two worlds
- Licences: after every change of `Cargo.lock` or `rust-toolchain.toml` run
  `scripts/third-party-licenses.py` (Python 3) and commit `THIRD_PARTY_LICENSES`;
  `scripts/package.sh` packs it.

## Layout

| Where | What |
|---|---|
| `src/lib.rs` | Start and registration, nothing else |
| `src/config/` | Typed settings with defaults and `config-version` |
| `src/logic/` | Rules without SDK calls, unit-tested; knows none of the other parts |
| `src/shopfile/`, `src/catalog/` | Shop files and the shop built from them |
| `src/commands/`, `src/events/`, `src/menus/` | Commands, what the player does, screens |
| `src/trade/` | Buying and selling |
| `src/tools.rs`, `src/tools/` | The functions for AI agents (`soulshop:tools`); described in `src/logic/tools.rs` |
| `src/storage/` | The only module that loads and saves |
| `src/placeholders.rs` | The placeholder API |
| `src/lang.rs`, `lang/` | The texts per language |
| `config.toml`, `defaults/` | Default config and shop |

A new feature gets a file of its own.

## Code rules

- Everything in the repository is in English: code, names, comments, logs, docs, commit messages.
  Translations are the only exception.
- Rust edition 2024; `rust-toolchain.toml` and the SDK tag follow the supported Soulshale release.
- At most 400 lines per file and 80 per function, tests not counted.
- Before handing over: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`.
- No `unwrap`, `expect` or `panic` outside tests. Return errors and log them so that they can be
  understood.
- Never block the server: files, databases and the internet belong in the background. Hold no lock
  of your own across a call into the server.
- No dupes: take items or money first, check that it worked, then give.
- Unit tests for all logic, and a run on a test server.
- Dependencies only when really needed, with a fitting licence, a fixed version and `Cargo.lock` in
  the repository.
- Never: credentials in the code, dead code, copied blocks.

## Rules of the platform

- **Look it up, don't guess.** Check every API in the SDK source or `cargo doc --open`; do not
  assume a Paper API exists.
- **No main thread.** Callbacks run on the owner of their subject with a context valid only
  during the call. Never block in a callback; files go to `scheduler::run_async`, and back to the
  game with `scheduler::run_on`.
- **No panics on input.** Check lengths and ranges of everything from players, commands, configs
  and files.
- **Menus stay closed boxes.** Cancel every click, drag and recipe book click while a shop menu is
  open. The sell screen is the one screen players put items into.
- **Fail closed.** A file that cannot be read does not replace the running shop, and an unknown
  currency never becomes another one.
- **Texts.** Messages come from `[messages]` in `config.toml`, item texts from the shop files.
  Every text players read also stands in each file of `lang/`. These files are written to the
  server once: a release that changes a shipped text must bring unchanged ones up to date, as
  `defaults/config-0.1.toml` does for `config.toml`.
- **Least rights.** Permission nodes with safe defaults; register only `soulshop.*` nodes.
- **Compatibility.** SemVer for the plugin, a changelog entry per release; keep the SDK pinned to
  the oldest supported Soulshale release. Keep the format of shop files, the commands,
  permissions and config keys.
- **Keep the docs true.** README: commands, permissions, config keys, placeholders, supported
  Soulshale versions. `docs/SHOPS.md`: everything a shop file can hold.

## Before a release

Run the checklist in
[Before publishing](https://github.com/hthoene/soulshale/blob/dev/docs/plugins-agents.md#10-before-publishing).
To list the plugin on [soulshale.org/plugins](https://soulshale.org/plugins): public GitHub
repository, topic `soulshale-plugin`, a short description.
