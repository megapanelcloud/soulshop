# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.4.0] - 2026-12-26

Built against Soulshale 0.1.0-beta.39 (Minecraft 26.4.1, plugin API 1.0).

### Added

- With [SoulMCP](https://github.com/hthoene/SoulMCP), AI agents can list sections and items, change
  prices, add and remove plain items and reload the shop. A change that would let players earn
  money by trading in a circle is refused. Without SoulMCP nothing changes.

### Changed

- The Linux package runs on glibc 2.28 and newer.

### Upgrading

- Needs Soulshale `v0.1.0-beta.39+mc26.4.1` or newer; on an older server the plugin does not load.
- Shop files and `config.toml` keep working.

## [0.3.0] - 2026-12-24

Built against Soulshale 0.1.0-beta.38 (Minecraft 26.4.1, plugin API 1.0). Prices, buying and
selling work as before.

### Added

- German: players with a German client read menu titles, buttons, tooltips, messages, help and the
  names of the shipped categories in German; everyone else reads English
- `lang/en_us.json` and `lang/de_de.json` in the plugin's folder; further languages can be added

### Upgrading

- Shop files and `config.toml` keep working. Texts you changed there are shown to everyone, texts
  left as shipped now follow each player's language.

## [0.2.1] - 2026-12-24

Built against Soulshale 0.1.0-beta.38 (Minecraft 26.4.1, plugin API 1.0).

### Security

- A player name can no longer change what `buy-commands` and `sell-commands` do. An offline server
  lets in names such as `@a`, which a command read as every player. A trade whose commands use
  `%player%` or `%player_name%` is now refused, before anything is taken, unless the name is 1 to
  16 letters, digits and `_`.

### Added

- `%uuid%` in `buy-commands` and `sell-commands`
- `messages.unsafe-name` in `config.toml`

### Upgrading

- Shop files and `config.toml` keep working. Players whose names have other signs, for example a
  `.` before Bedrock names, can no longer trade items whose commands use the name: use `%uuid%`
  in those commands.

## [0.2.0] - 2026-12-24

Built against Soulshale 0.1.0-beta.38 (Minecraft 26.4.1, plugin API 1.0). Prices, buying and
selling work as before.

### Added

- Close buttons on every shop screen, a help book in the main menu, locked and empty entries that
  explain themselves
- The confirm button says why a trade would not go as set: money, room, nothing to sell, limits
- `/soulshop` and `/shop help`: a clickable list of commands
- A second line after selling several kinds of items names them
- `messages.prefix`, `[help]`, `sounds.enabled`, `sounds.page` and the buttons `close`, `info`,
  `locked` and `empty` in `config.toml`

### Changed

- New texts, colours and tooltips. Buttons have fixed places: previous 0, back 3, close 4,
  balance 5, next 8 (column in the last row). The confirm button moved up one row.
- A click sound and a page sound are on by default; refusals and trades sound as before
- New shop files have pages only as high as their items, and page numbers only where there are pages

### Upgrading

- Your `config.toml`, `sections/` and `shops/` keep working and are not rewritten.
- A value in `config.toml` that is still exactly the one 0.1.x wrote now takes the new default,
  so untouched texts and buttons get the new look; the server's log says how many. What you
  changed stays. To keep an old value, change it in any way, for example by adding a space to a
  text.
- Your own messages now start with the prefix too. Set `messages.prefix = ""` if they have one.
- Section and shop files you already have keep their titles and page heights.

## [0.1.2] - 2026-12-23

### Changed

- The README says that this is not an official Minecraft product and describes the hosting offer more
  precisely. The plugin behaves as in 0.1.1.

## [0.1.1] - 2026-12-23

### Fixed

- Selling for an item currency could pay out without any limit and fill the world with stacks
- Items in `/sellgui` were lost when the player died with it open
- Stock and limits were lost after a damaged or very large `market.tsv`, and after
  `/editshop disablesection`
- An item with a slot range had its limits once per slot
- Items could be taken for a payment of nothing
- Section names and item permissions could override other permissions of the plugin
- A plugin changing the inventory during `soulshop:transaction` could make the shop take the wrong
  stack
- A purchase that could only partly be handed over was not refunded for the rest
- An unknown currency in a section or in `config.toml` silently became the default currency
- A broken `config.toml` replaced the settings by the defaults on `/sreload`
- Lines of `transactions.log` were lost when writing failed
- Placeholders with an unknown item name
- The buy and sell screens could start with more than the largest amount of an item
- `/editshop addsection` accepted a name that differs from an existing one only in case
- Dead players could still trade

### Changed

- `config.toml` has `config-version = 1` and the texts `too-little` and `too-much`
- The server's log names offers that let players earn money in a loop
- `search` and `others` are no longer usable as section names
- The package holds the licence texts of its libraries

## [0.1.0] - 2026-12-23

First version, built against Soulshale 0.1.0-beta.37 (Minecraft 26.4.1, plugin API 1.0).

### Added

- Main menu, section pages, buy and sell screens and a search
- `/sellall`, `/sellall hand`, `/sellall <item>` and `/sellgui`
- Money of any economy plugin, experience levels or items as currency, per section
- Stock, limits per player, restocking and dynamic prices
- Discounts and sell multipliers by permission
- `/editshop` and the import of Essentials' `worth.yml`
- Placeholders under `soulshop`, and EconomyShopGUI's under `esgui`
- The event `soulshop:transaction`
- 11 default sections with 410 items
