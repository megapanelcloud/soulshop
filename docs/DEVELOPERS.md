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
cargo test
cargo clippy --all-targets -- -D warnings
./package.sh
```

`package.sh` builds the plugin for this machine and writes `dist/soulshop-<version>.soul`. A package
can hold libraries for several platforms, each in `native/<target triple>/`. To try a build without
packaging it, put `plugin.toml` and the library into `plugins/soulshop/`.

## Source

| File | What it does |
|---|---|
| `lib.rs` | Loads, enables and disables the plugin |
| `config.rs`, `shopfile.rs`, `files.rs` | Read the files |
| `catalog.rs` | The finished shop: items, pages, sections. Replaced as a whole on a reload |
| `ui.rs` | Screens and clicks |
| `trade.rs` | Buying, selling, the sell screen |
| `currency.rs`, `price.rs`, `market.rs` | Money, prices, stock and limits |
| `inventory.rs` | Reads and writes slots |
| `commands.rs`, `edit.rs` | Commands, and file edits that keep comments |
| `placeholders.rs`, `text.rs` | Placeholders and text templates |
| `core.rs` | Shared state, saving and reloading |

## Rules that keep it cheap

- The menu handlers are only armed while a shop is open.
- No timers. Stock, limits and price recovery are computed from the time when somebody looks.
- Texts are compiled when the files are read. Drawing fills in the values.
- A trade redraws the item, if it can change, and the balance; not the page.
- Files are written in the background, at most twice a minute.
- No lock is held while the server is called.

## Rules that keep items safe

- Commands that open menus or change inventories run as a task on the player: a command's own view
  of the world cannot open menus.
- The sell screen's container is written with the container functions, not through a `Holder`. In an
  event, a write through a holder waits, and when the server drops it, it drops the plugin's other
  writes of that event too.
- What does not fit into the inventory of a leaving player is dropped by a task of the world, not of
  the player.
- `disable` gives back what is in open sell screens. The server stops plugins before players leave,
  and the economy plugin may be gone by then.
