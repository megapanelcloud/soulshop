use super::look::rgb;
use super::*;
use crate::config::Problems;

fn names() -> Names {
    let list: Vec<String> = [
        "air",
        "stone",
        "grass_block",
        "diamond_sword",
        "enchanted_book",
        "potion",
        "spawner",
        "leather_helmet",
    ]
    .iter()
    .map(|n| format!("minecraft:{n}"))
    .collect();
    Names::new(&list)
}

const SECTION: &str = "enable: true\nslot: 10\ntitle: '&8Blocks'\nitem:\n  material: GRASS_BLOCK\n  displayname: '&aBlocks'\n";

fn shop(items: &str) -> (Vec<RawPage>, Problems) {
    let mut problems = Vec::new();
    let text = format!("pages:\n  page1:\n    gui-rows: 2\n    items:\n{items}");
    let section = read("Blocks", SECTION, Some(&text), &names(), &mut problems);
    (section.map(|s| s.pages).unwrap_or_default(), problems)
}

#[test]
fn a_plain_item_reads() {
    let (pages, problems) = shop(
        "      1:\n        material: STONE\n        buy: 1.5\n        sell: 0.25\n      2:\n        material: stone\n        buy: -1\n        sell: 1\n",
    );
    assert!(problems.is_empty(), "{problems:?}");
    let [one, two] = &pages[0].items[..] else {
        panic!()
    };
    assert_eq!((one.path.as_str(), one.slot), ("page1.items.1", 0));
    assert_eq!((one.look.id, one.buy, one.sell), (1, 1.5, 0.25));
    assert!(one.look.meta.is_empty() && one.rules.is_empty() && one.give);
    assert_eq!((two.slot, two.buy, two.sell), (1, 0.0, 1.0));
    assert_eq!((one.min_buy, one.max_buy), (1, MAX_AMOUNT));
}

#[test]
fn a_rich_item_reads() {
    let (pages, problems) = shop(concat!(
        "      sword:\n",
        "        material: DIAMOND_SWORD\n",
        "        name: '&bCutter'\n",
        "        lore: ['one', '&7two']\n",
        "        displaylore: 'only here %buy%'\n",
        "        enchantments: ['DAMAGE_ALL:5', 'minecraft:unbreaking:3']\n",
        "        buy: 100\n",
        "        max-buy: 1\n",
        "        stock-limit-player: 2\n",
        "        restock: 1d\n",
        "        dynamic-pricing: {step: 1, rise: 20, fall: 10, recovery: 1h}\n",
        "        buy-commands: ['say %player%']\n",
        "        slot: 13\n",
    ));
    assert!(problems.is_empty(), "{problems:?}");
    let item = &pages[0].items[0];
    assert_eq!((item.slot, item.max_buy), (13, 1));
    assert_eq!(item.look.plain_name.as_deref(), Some("Cutter"));
    assert_eq!(item.rules.buy_limit, Some(2));
    assert_eq!(item.rules.restock, 86_400);
    let d = item.rules.dynamic.unwrap();
    assert_eq!((d.step, d.up, d.down, d.recovery), (0.01, 0.2, 0.1, 3600));
    let meta = |name: &str| {
        let found = item.look.meta.iter().find(|(n, _)| n == name);
        found.map(|(_, snbt)| snbt.clone()).unwrap_or_default()
    };
    assert!(meta("minecraft:enchantments").contains("sharpness"));
    assert!(meta("minecraft:enchantments").contains("unbreaking"));
    assert!(meta("minecraft:custom_name").contains("Cutter"));
    assert!(!item.look.lore.is_empty());
}

#[test]
fn mistakes_are_named_with_their_place() {
    let (pages, problems) = shop(concat!(
        "      a: {material: STOONE, buy: 1}\n",
        "      b: {buy: 1}\n",
        "      c: {material: STONE, buy: cheap, slot: 99}\n",
        "      d: {material: STONE, buy: 1e99}\n",
        "      e: {material: STONE, buy: 2, min-buy: 5, max-buy: 2}\n",
        "      f: {material: STONE, buy: 2, action: DANCE}\n",
    ));
    assert_eq!(problems.len(), 6, "{problems:#?}");
    assert!(problems[0].starts_with("shops/Blocks.yml: page1.items.a: "));
    assert_eq!(pages[0].items.len(), 2);
}

#[test]
fn items_fill_the_slots_above_the_buttons() {
    let mut items = String::new();
    for i in 0..9 {
        items.push_str(&format!("      {i}: {{material: STONE, buy: 1}}\n"));
    }
    items.push_str("      fill: {material: GRASS_BLOCK, slot: 3-4}\n");
    let (pages, problems) = shop(&items);
    let slots: Vec<u8> = pages[0].items.iter().map(|i| i.slot).collect();
    assert_eq!(slots, [0, 1, 2, 5, 6, 7, 8, 3, 4]);
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn switched_off_and_broken_files_are_left_out() {
    let mut problems = Vec::new();
    assert!(read("A", "enable: false", None, &names(), &mut problems).is_none());
    assert!(problems.is_empty());
    assert!(read("A", "a: [", None, &names(), &mut problems).is_none());
    assert!(read("A", "", None, &names(), &mut problems).is_none());
    assert!(read("A", SECTION, None, &names(), &mut problems).is_none());
    assert_eq!(problems.len(), 3, "{problems:?}");
}

#[test]
fn colours_read() {
    assert_eq!(
        rgb("#ff8800").map(|c| c.value() & 0xff_ffff),
        Some(0xff_8800)
    );
    assert_eq!(
        rgb("255,136,0").map(|c| c.value() & 0xff_ffff),
        Some(0xff_8800)
    );
    assert!(rgb("red").is_none() && rgb("1,2").is_none());
}

#[test]
fn a_currency_that_is_none_leaves_the_section_out() {
    let mut problems = Vec::new();
    let section = format!("{SECTION}economy: gold\n");
    let shop = "pages:\n  page1:\n    items:\n      1: {material: STONE, buy: 1}\n";
    assert!(read("A", &section, Some(shop), &names(), &mut problems).is_none());
    assert_eq!(problems.len(), 1, "{problems:?}");
}
