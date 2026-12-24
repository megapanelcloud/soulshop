# Shop files

A shop has two files with the same name in `plugins/soulshop/`:

- `sections/<name>.yml`: how the section looks in the main menu
- `shops/<name>.yml`: its pages and items

The file name is the section's name: up to 48 letters, digits, `_` and `-`. `/sreload` applies
changes. Mistakes are named in the server's log and in the chat; everything else keeps working.

Texts take MiniMessage (`<gold>Hi`), `&` codes (`&6Hi`) and placeholders of other plugins.

In the shipped sections, a `title`, `displayname` or `lore` left as it is follows the player's
language (`lang/`, keys `section.<name>.*`); one you change is shown to everyone.

## Sections

```yaml
enable: true
slot: 10
title: '<dark_gray>Blocks (%page%/%pages%)'
economy: levels
item:
  material: grass_block
  displayname: '<green>Blocks'
  lore:
    - '<gray>Click to open'
fill-item:
  material: black_stained_glass_pane
```

| Field | Meaning | Default |
|---|---|---|
| `enable` | `false` switches the section off | `true` |
| `slot` | Slot in the main menu, from 0 | the next free one |
| `hidden` | Not in the main menu; opens by command or from an item | `false` |
| `title` | Title of the pages, with `%page%` and `%pages%` | the name |
| `economy` | `economy`, `economy:<name>`, `levels` or `item:<id>` | `currency` of `config.toml` |
| `item` | The icon, with the [look fields](#how-an-item-looks) | required |
| `fill-item` | Goes into every free slot of the pages | none |

Money that is not whole is rounded for `levels` and `item:`: up when a player pays, down when a
player is paid. A section whose `economy` is unknown is left out and named in the log.

## Pages

```yaml
pages:
  page1:
    gui-rows: 6
    title: '<dark_gray>Stones'
    items:
      1:
        material: stone
        buy: 2
        sell: 0.3
```

An item with several slots is one offer: its stock and limits are shared between them.

Items without a `slot` fill the page in the order of the file. The last row holds the buttons, so a
page of 6 rows has room for 45 items; an item with a `slot` may also sit in the last row and then
replaces the button there.

## Items

### Prices and amounts

| Field | Meaning | Default |
|---|---|---|
| `buy`, `sell` | Price for one; absent or negative: not traded | none |
| `slot` | `4`, `0-8`, `1,3,5` or a list | the next free one |
| `stack-size` | Amount the buy and sell screens start with | `1` |
| `min-buy`, `max-buy`, `min-sell`, `max-sell` | Smallest and largest amount of one trade | `1`, `3564` |
| `permission` | Who sees and trades the item | everyone |
| `hidden` | Not shown, but `/sellall` still buys it | `false` |
| `close-menu` | Closes the shop after a trade | `false` |

### Stock and limits

```yaml
material: diamond
buy: 150
stock-limit-global: 500
stock-limit-player: 16
restock: 1d
```

| Field | Meaning |
|---|---|
| `stock-limit-global` | How many the whole server can buy |
| `stock-limit-player` | How many each player can buy |
| `sell-limit-global` | How many the whole server can sell |
| `sell-limit-player` | How many each player can sell |
| `restock` | When the limits start again after the first trade: `30m`, `12h`, `1d 6h`. Without it, never |

What is used up is kept in `market.tsv`, saved at most half a minute after a trade and when the
server stops. After a crash the last half minute can be missing.

### Dynamic prices

```yaml
dynamic-pricing:
  step: 0.05
  rise: 50
  fall: 50
  recovery: 12h
```

Every item bought raises both prices by `step` percent and every item sold lowers them, by at most
`rise` and `fall` percent. Without trades the prices drift back; `recovery` is how long that takes
from the far end. `dynamic-pricing: true` uses the values above.

A trade costs the average over its items, so one large trade costs the same as many small ones.
That also makes the first item half a step dearer than `buy`.

### Commands

```yaml
material: paper
displayname: '<gold>VIP for a day'
buy: 5000
giveItem: false
buy-commands:
  - 'lp user %player_name% parent addtemp vip 1d'
```

`buy-commands` and `sell-commands` run on the console once per trade. With `giveItem: false` only
the commands run. Use `max-buy: 1` when the command does not use the amount.

| Placeholder | Value |
|---|---|
| `%player%`, `%player_name%` | The player's name |
| `%uuid%` | The player's UUID, for example `069a79f4-44e9-4726-a5be-fca90e38aaf5` |
| `%amount%` | How many were traded |

A name is put into a command only if it is 1 to 16 letters, digits and `_`, like a Mojang name.
An offline server can let in other names, such as `@a`, which a command would read as every
player. Such a player cannot trade an item whose commands use `%player%` or `%player_name%`:
nothing is taken, they are told why and the server's log names them.

`%uuid%` works for every name. Vanilla's `give` and `experience` do not accept a UUID as their
target, so run them as the player:

```yaml
buy-commands:
  - 'execute as %uuid% run give @s minecraft:diamond %amount%'
  - 'execute as %uuid% run experience add @s 5 levels'
```

### Buttons

An item without prices can be decoration or a button:

| Field | Meaning |
|---|---|
| `section: Food` | Opens another section |
| `action: BACK` | Back to the main menu |
| `action: PAGE_BACK`, `action: PAGE_NEXT` | The page before or after |
| `action: CLOSE` | Closes the shop |

### How an item looks

These fields work for shop items, section icons and `fill-item`.

| Field | Meaning |
|---|---|
| `material` | The item's id, `stone` or `STONE` |
| `displayname`, `displaylore` | Name and lines that only the shop shows |
| `name`, `lore` | Name and lines the item itself has |
| `enchantments` | A list such as `sharpness:5`; enchanted books store them |
| `potion` | A potion's id such as `long_swiftness` |
| `spawnertype` | The mob of a spawner, `zombie` |
| `skullowner`, `skull-texture` | A player's name, or a texture value, for a head |
| `color` | Leather colour, `#ff8800` or `255,136,0` |
| `custom-model-data`, `item-model` | For resource packs |
| `enchantment-glint`, `unbreakable` | `true` or `false` |
| `item-flags` | A list such as `HIDE_ENCHANTS` |
| `components` | Any item components: a list of `name=SNBT`, or a map |
| `stack` | A whole item as SNBT instead of `material`; `/editshop addhanditem` writes it |

An item with its own name, lore, enchantments or other data is a product of its own: the shop buys
back only items that are the same in all of that.
