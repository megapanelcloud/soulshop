# SoulShop

A GUI shop for [Soulshale](https://soulshale.org) servers: buy and sell screens, `/sellall`, a
sell screen, stock, limits, dynamic prices, discounts and an in-game editor. It is a native plugin
written in Rust. The files use the layout and field names of the Paper plugin EconomyShopGUI; the code
is an independent implementation.

**Version 0.1.0**, built against Soulshale `0.1.0-beta.37` for Minecraft `26.4.1` (plugin API `1.0`).

| Page | What is in it |
|---|---|
| [docs/SHOPS.md](docs/SHOPS.md) | Everything a section, a page and an item can have |
| [docs/DEVELOPERS.md](docs/DEVELOPERS.md) | The trade event, how the plugin is built, how it stays cheap |
| [config.toml](config.toml) | All settings with comments: clicks, texts, buttons, sounds, discounts |
| [CHANGELOG.md](CHANGELOG.md) | What changed |

## Installation

1. Put `soulshop-<version>.soul` into the server's `plugins/` folder.
2. Install an economy plugin if the shop should trade in money. Without one, set `currency` in
   `config.toml` to `"levels"` or `"item:minecraft:emerald"`.
3. Start the server. `plugins/soulshop/` then has `config.toml`, `sections/` and `shops/` with
   11 sections and 410 items.
4. Players open the shop with `/shop`.

Optional: a permission plugin such as `soulshale-perms`, and
[soulshale-placeholders](https://github.com/MobilGame06/soulshale-placeholders) for placeholders in
the shop's own texts and for showing the shop's prices elsewhere.

## Commands and permissions

| Command | Permission | Default | What it does |
|---|---|---|---|
| `/shop` | `soulshop.shop` | everyone | Opens the main menu |
| `/shop <section>` | `soulshop.shop.<section>` | everyone | Opens a section |
| `/shop <section> <player>` | `soulshop.shop.others` | operators | Opens a section for somebody else |
| `/shop search <text>` | `soulshop.shop.search` | everyone | Finds items by their English name |
| `/sellall` | `soulshop.sellall` | everyone | Sells everything the shop buys |
| `/sellall hand` | `soulshop.sellall.hand` | everyone | Sells the stack in the hand |
| `/sellall <item>` | `soulshop.sellall.item` | everyone | Sells all of one item |
| `/sellgui` | `soulshop.sellgui` | everyone | A screen to put items in; they are sold when it closes |
| `/shopgive <section> <item> [amount] [player]` | `soulshop.admin.give` | operators | Gives a shop item for free |
| `/sreload` | `soulshop.admin.reload` | operators | Reads all files again |
| `/editshop ...` | `soulshop.admin.edit` | operators | Changes the shop files, see below |

`/soulshop reload`, `/soulshop give` and `/soulshop edit` do the same as the last three.

More permissions:

| Permission | Default | What it does |
|---|---|---|
| `soulshop.shop.<section>` | everyone | Buy and sell in a section. Section names are in lower case here |
| `soulshop.discount.<group>` | nobody | The discounts of a group in `config.toml` |
| `soulshop.multiplier.<group>` | nobody | The sell multipliers of a group in `config.toml` |
| the `permission` of an item | nobody | Only players with it see and trade the item |

Section permissions also count for `/sellall`, `/sellgui` and the search.

### Editing in the game

```
/editshop additem <section> <material> <buy> <sell>
/editshop addhanditem <section> <buy> <sell>
/editshop setprice <section> <item> <buy> <sell>
/editshop setfield <section> <item> <field> <value>
/editshop deleteitem <section> <item>
/editshop addsection <name> <material> [title]
/editshop disablesection <section>
/editshop import <section> <file.yml>
```

- A price of `-1` means that the item cannot be bought or sold.
- `<item>` is the item's place in the file, `page1.items.7`, or only its last part, `7`.
- `addhanditem` keeps the name, enchantments and all other data of the item in your hand.
- `import` reads the prices of an Essentials `worth.yml` that lies in `plugins/soulshop/`.
- Comments and the order of a file are kept. A layout the editor does not understand is refused and
  the file stays as it is.

## Placeholders

They work wherever Soulshale placeholders do. `<item>` is `<section>.<place>`, for example
`Blocks.page1.items.7` or `Blocks.7`, or an item id such as `diamond` for its first offer.

| Placeholder | Value |
|---|---|
| `%soulshop_buyprice_<item>%`, `%soulshop_sellprice_<item>%` | The player's price, with the currency; `-` when it is not traded |
| `%soulshop_buyprice-raw_<item>%`, `%soulshop_sellprice-raw_<item>%` | The same as a number |
| `%soulshop_discount_<section>%` | The player's discount in percent |
| `%soulshop_multiplier_<section>%` | The player's sell multiplier |
| `%soulshop_stock_<item>%` | What is left in stock, or `unlimited` |
| `%soulshop_buy-left_<item>%`, `%soulshop_sell-left_<item>%` | What the player can still buy or sell, or `unlimited` |
| `%soulshop_restock_<item>%` | Time until limits start again, or `-` |
| `%soulshop_sections%`, `%soulshop_items%`, `%soulshop_items_<section>%` | How many there are |

EconomyShopGUI's `%esgui_buyprice_...%`, `%esgui_sellprice_...%`, `%esgui_discount_...%` and
`%esgui_sell_multiplier_...%` answer too. `economyshopgui-placeholders = false` turns them off
(after a restart).

## Coming from EconomyShopGUI

Copy `sections/*.yml` and `shops/*.yml` into `plugins/soulshop/` and run `/sreload`. Items and values
the plugin cannot read are named in the server's log with file and place. Fields that are not in
[docs/SHOPS.md](docs/SHOPS.md) are ignored, so compare a few items with your old shop. `config.yml`
and the language files are not read; their settings are in `config.toml`.

Not included: rotating shops, shop stands, Bedrock forms, Discord messages, seasonal prices,
transaction rankings, experience points as a currency (levels work) and selling what is inside
shulker boxes.

## Good to know

- **Only plain items are sold.** Named or enchanted items are kept unless the shop has exactly that
  item. Damaged tools are bought for the matching part of their price (`sell-damaged`).
- **Default prices** were checked against all crafting, smelting, stonecutting and smithing recipes
  of 26.4.1: nothing sells for more than its ingredients cost. Villager trades and your own changes
  are not part of that check.
- **Dynamic prices** reward buying low and selling high. Leave enough room between `buy` and `sell`.
- **Creative and spectator players** cannot trade (`blocked-gamemodes`).

## License

MIT, see [LICENSE](LICENSE). SoulShop is not affiliated with EconomyShopGUI.
