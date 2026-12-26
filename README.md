# SoulShop

A GUI shop for [Soulshale](https://soulshale.org) servers: buy and sell screens, `/sellall`, a
sell screen, stock, limits, dynamic prices, discounts and an in-game editor. It is a native plugin
written in Rust. The files use the layout and field names of the Paper plugin
[EconomyShopGUI](https://www.spigotmc.org/resources/economyshopgui.69927/) by Gypopo; the code is an
independent implementation.
Players with a German client read the shop in German, everyone else in English.

**Version 0.4.0**, built against Soulshale `0.1.0-beta.39` for Minecraft `26.4.1` (plugin API `1.0`).
It needs that release or a newer one.

![The main menu with eleven sections](docs/images/shop.png)

*The main menu (`/shop`) with the default files.*

> [!TIP]
> **Need a Minecraft server?** Host your Soulshale server at [MegaPanel](https://megapanel.cloud/): free Soulshale package, plugins, console and backups in one panel.

| Section | Buy screen | Sell screen |
|---|---|---|
| ![The section Ores and minerals](docs/images/section.png) | ![The screen to choose how many to buy](docs/images/amount.png) | ![The sell screen with five stacks in it](docs/images/sell.png) |
| A section page: back, close and your balance are always in the same place. | Choosing the amount of a purchase. | `/sellgui`: what is in it is sold when it closes. |

![The chat message after a sale: the sum and what was sold](docs/images/sold.png)

*After a sale: the sum, and what was sold.*

![The chat help in German](docs/images/german.png)

*`/shop help` for a player with a German client.*

| Page | What is in it |
|---|---|
| [docs/SHOPS.md](docs/SHOPS.md) | Everything a section, a page and an item can have |
| [docs/DEVELOPERS.md](docs/DEVELOPERS.md) | The trade event, how the plugin is built, how it stays cheap |
| [config.toml](config.toml) | All settings with comments: clicks, texts, buttons, sounds, discounts |
| [lang/](lang/) | The English and German texts |
| [CHANGELOG.md](CHANGELOG.md) | What changed |

## Installation

1. Put `soulshop-<version>.soul` (from the releases of this repository; Linux x86_64) into the server's `plugins/` folder.
2. Install an economy plugin if the shop should trade in money. Without one, set `currency` in
   `config.toml` to `"levels"` or `"item:minecraft:emerald"`.
3. Start the server. `plugins/soulshop/` then has `config.toml`, `lang/`, `sections/` and `shops/` with
   11 sections and 410 items.
4. Players open the shop with `/shop`.

Optional: a permission plugin such as `soulshale-perms`, and
[soulshale-placeholders](https://github.com/MobilGame06/soulshale-placeholders), see
[Placeholders](#placeholders).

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
`/soulshop` and `/shop help` list the commands the player may use; a click types one into the chat
(a section called `help` keeps `/shop help` for itself).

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

## Looks and sounds

- Every screen has the same places for **previous**, **back**, **close**, **your balance** and
  **next**; `[buttons]` in `config.toml` moves or changes them.
- Items and buttons say what a click does. The confirm button of the buy and sell screens says
  when something is in the way: not enough money, a full inventory, nothing to sell, a used-up limit.
- A section a player may not open shows as locked (`hide-forbidden-sections` hides it).
- Chat messages start with `messages.prefix`; `""` removes it.
- `[sounds]` sets every sound, `enabled = false` switches all of them off.

## Languages

Every player reads the shop in the language of their client: German for a German client (also
Austrian and Swiss), English for all others. That covers menu titles, buttons, tooltips, messages,
the help and the names of the shipped categories. The client names the items itself.

- **Your own texts win.** A text you changed in `config.toml` or in a shipped file of `sections/`
  is shown to everyone. Only texts left as shipped follow the player's language.
- `plugins/soulshop/lang/` holds `en_us.json` and `de_de.json`. Edit a text there to change it for
  one language, or add a file such as `fr_fr.json` for another one; a text it does not have is
  English. A new line in a tooltip is written `\n`. `/sreload` applies changes.
- Categories of your own, item names and titles in `shops/` show as you wrote them.
- `/shop search` looks for English item names or names of your own.
- The answers of `/editshop`, `/shopgive` and `/sreload` and the server's log are in English.
- A player who was online while the plugin was reloaded reads English until they join again.

## Placeholders

The shop's own texts may use placeholders of other plugins, and it offers its own to them. With
[soulshale-placeholders](https://github.com/MobilGame06/soulshale-placeholders), for example,
`/papi parse me %soulshop_buyprice_diamond%` answers `150.00 coins` (the text depends on your
economy plugin). The plugin also runs without it.

`<item>` is `<section>.<place>`, for example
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

## AI agents (SoulMCP)

With [SoulMCP](https://github.com/hthoene/SoulMCP) installed, an AI agent can look at the shop and
change its prices. Without SoulMCP nothing changes. SoulShop offers the functions as
`soulshop:tools`; SoulMCP shows an agent what its key allows.

| Function | Class | What it does |
|---|---|---|
| `sections` | read | The sections with their currency and number of items |
| `items` | read | Offers with prices, stock and limits: all, of a section, or of an item id |
| `price.set` | danger | Changes the buy price, the sell price or both, as `/editshop setprice` |
| `item.add` | danger | Adds a plain item with its prices, as `/editshop additem` |
| `item.delete` | danger | Removes an item that has only a material and prices |
| `reload` | danger | As `/sreload`, and names what is wrong in the files |

- For a `danger` function SoulMCP asks a person first, unless the key was told otherwise.
- **No money loops.** `price.set` and `item.add` are refused when an offer would pay more than it
  asks, or when players could earn money by buying and selling in a circle. The check counts the
  best discount and sell multiplier, the limits of dynamic pricing, other offers of the item, and
  shops that trade in items. All currencies of the economy plugin count as one. It is strict with
  dynamic prices; `/editshop` is not limited. Prices that only make earning harder (a higher buy
  price, a lower sell price) are always accepted.
- The check cannot see that an item is crafted into another one.
- An agent cannot buy or sell for a player, give items, or set commands, permissions or any other
  setting of an item.
- The server's log names who changed what, with the prices before.
- Other native plugins can call the same functions. A plugin in a sandbox needs the owner's
  approval.

## Coming from EconomyShopGUI

Copy `sections/*.yml` and `shops/*.yml` into `plugins/soulshop/` and run `/sreload`. Items and values
the plugin cannot read are named in the server's log with file and place. Fields that are not in
[docs/SHOPS.md](docs/SHOPS.md) are ignored, so compare a few items with your old shop. `config.yml`
and its language files are not read; their settings are in `config.toml` and `lang/`.

Not included: rotating shops, shop stands, Bedrock forms, Discord messages, seasonal prices,
transaction rankings, experience points as a currency (levels work) and selling what is inside
shulker boxes.

## Money and safety

- **A broken `config.toml` is not applied.** If it cannot be read, or names a currency that does not
  exist, `/sreload` refuses and the shop keeps running as before. At the start of the server the shop
  stays empty until the file is fixed. A section with an unknown `economy` is left out.
- **Item currencies pay into the inventory,** and at most 100 stacks more are dropped at the player's
  feet. A sale that would pay more than that is refused as a whole.
- **Player names in item commands** are only used when they are 1 to 16 letters, digits and `_`.
  Others cannot trade such an item, see [docs/SHOPS.md](docs/SHOPS.md#commands).
- **Levels and items are whole units.** A sale worth less than one unit is refused.
- **Death with `/sellgui` open** sells nothing: the items drop where the player died.
- **`market.tsv`** (stock and limits) is never silently thrown away: when lines cannot be read, a
  copy is kept as `market.tsv.bad`.
- **Loops between offers** are named in the log: one offer that sells for more than another offer of
  the same item costs. `never-sell-above-buy` only looks at each offer alone.

## Good to know

- **Only plain items are sold.** Named or enchanted items are kept unless the shop has exactly that
  item. Damaged tools are bought for the matching part of their price (`sell-damaged`).
- **Default prices** were checked against all crafting, smelting, stonecutting and smithing recipes
  of 26.4.1: nothing sells for more than its ingredients cost. Villager trades and your own changes
  are not part of that check.
- **The same item in sections with different currencies:** `/sellall` and `/sellgui` pick the offer
  with the highest number and do not convert between currencies.
- **`search` and `others`** cannot be section names: they are used by `/shop` and its permissions.
- **Dynamic prices** reward buying low and selling high. Leave enough room between `buy` and `sell`.
- **Creative and spectator players** cannot trade (`blocked-gamemodes`).

## License

MIT, see [LICENSE](LICENSE). The MegaPanel name and logo are not covered by the MIT license. The
package also holds the licence texts of the libraries it contains
([THIRD_PARTY_LICENSES](THIRD_PARTY_LICENSES)). SoulShop is not affiliated with EconomyShopGUI or
Gypopo.

---
Made by [MegaPanel](https://megapanel.cloud/) · Host your Soulshale server now at [megapanel.cloud](https://megapanel.cloud/)

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
