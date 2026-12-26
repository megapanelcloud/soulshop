# For developers

## The trade event

Before every trade SoulShop fires the custom event `soulshop:transaction` with JSON:

```json
{"player":"27afec9e-906e-3065-80bb-e62a43e95b19","action":"buy","section":"Blocks",
 "path":"page1.items.11","item":"minecraft:stone","amount":64,"price":128}
```

```rust
load.on_custom("soulshop:transaction")?.handle(|_this, _ctx, e| {
    if is_forbidden(e.data()) {
        e.cancel();
    }
    Ok(())
})?;
```

Cancelling it forbids the trade. `amount` and `price` are what was asked for: a limit or a dynamic
price can still change them. An event is therefore not proof that the trade took place; use
`transaction-log = true` for a record. `/sellall` fires one event per item it is about to sell.

`transactions.log` has one line per trade that took place, with times in UTC.

## Building

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
scripts/package.sh
```

`scripts/package.sh` builds the plugin for this machine and writes `dist/soulshop-<version>.soul` and
`dist/SHA256SUMS`. With [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) a Linux
package runs on glibc 2.28 and newer. A package can hold libraries for several platforms, each in
`native/<target triple>/`. To try a build without packaging it, put `plugin.toml` and the library
into `plugins/soulshop/`. When the dependencies change, write `THIRD_PARTY_LICENSES` again:

```sh
python3 scripts/third-party-licenses.py
```

## Source

| Where | What it does |
|---|---|
| `lib.rs` | Loads, enables and disables the plugin |
| `logic/` | Prices, amounts, stock and limits, file edits, texts and slots, without SDK calls |
| `config/`, `shopfile/` | Read `config.toml` and the shop files |
| `catalog/` | The finished shop: items, pages, sections. Replaced as a whole on a reload |
| `commands/` | One file per command |
| `lang.rs`, `../lang/` | The texts per language, behind `config.toml` and the shipped sections |
| `menus/`, `events/` | Screens, and what the player does in them |
| `trade/` | Buying, selling, the sell screen |
| `currency.rs`, `inventory.rs` | Money, and reading and writing slots |
| `storage/` | All reading and writing of files |
| `placeholders.rs`, `text.rs` | Placeholders and text templates |
| `tools.rs`, `tools/` | The functions for AI agents, offered as `soulshop:tools` |
| `core.rs` | Shared state, saving and reloading |

The rules for changes are in [AGENTS.md](../AGENTS.md).

## Languages

A text is, in this order: what the owner changed in `config.toml` or a shipped section, the player's
`lang/<code>.json`, `en_us.json`, the shipped file. The files are compiled into one set of texts per
language when the shop is read; a player's language is the locale their client reports.

## Rules that keep it cheap

- The menu handlers are only armed while a shop is open.
- No timers. Stock, limits and price recovery are computed from the time when somebody looks.
- Texts are compiled when the files are read. Drawing fills in the values.
- A trade redraws the item, if it can change, and the balance; not the page.
- Files are written in the background, at most twice a minute.
- No lock is held while the server is called, except the gate that keeps trades and reloads apart
  and the one around writing files. No world callback waits for them.

## Rules that keep items safe

- Commands that open menus or change inventories run as a task on the player: a command's own view
  of the world cannot open menus.
- The sell screen's container is written with the container functions, not through a `Holder`. In an
  event, a write through a holder waits, and when the server drops it, it drops the plugin's other
  writes of that event too.
- What does not fit into the inventory of a leaving player is dropped by a task of the world, not of
  the player.
- Money and items are taken and checked before anything is handed out.
- `disable` gives back what is in open sell screens. The server stops plugins before players leave,
  and the economy plugin may be gone by then.
