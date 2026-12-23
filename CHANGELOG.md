# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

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
