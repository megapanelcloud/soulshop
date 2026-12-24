use toml::Table;

use super::read::find;
use super::*;
use crate::text::Template;

#[test]
fn the_shipped_file_is_complete() {
    let mut problems = Vec::new();
    let (s, buttons) = read(DEFAULT, &mut problems);
    assert_eq!(problems, Vec::<String>::new());
    let table: Table = DEFAULT.parse().unwrap();
    for (_, key) in Msg::ALL {
        assert!(find(&table, &["messages", key]).is_some(), "messages.{key}");
    }
    for (_, key) in Lore::ALL {
        assert!(
            find(&table, &["item-lore", key]).is_some(),
            "item-lore.{key}"
        );
    }
    for (_, key) in Knob::ALL {
        assert!(
            find(&table, &["buttons", key, "material"]).is_some(),
            "{key}"
        );
    }
    assert_eq!(buttons.len(), Knob::ALL.len());
    assert_eq!(s.money, Money::Economy(String::new()));
    assert_eq!(s.clicks.shift_right, Click::SellAll);
    assert_eq!(s.blocked_gamemodes, 0b1010);
    assert!(s.click_sound.is_some() && s.trade_sound.is_some());
    assert!(s.message(Msg::Bought).is_some());
    assert!(s.discounts.is_empty());
    assert!(economyshopgui_placeholders(DEFAULT));
}

#[test]
fn wrong_values_fall_back_and_are_named() {
    let mut problems = Vec::new();
    let (s, _) = read(
        "currency = \"gold\"\nsell-damaged = 3\nnope = 1\n[main-menu]\nrows = 9\n",
        &mut problems,
    );
    assert_eq!(s.money, Money::Economy(String::new()));
    assert!(s.sell_damaged);
    assert_eq!(s.menu_rows, 4);
    assert_eq!(problems.len(), 4, "{problems:?}");
    problems.clear();
    let (s, _) = read("not toml", &mut problems);
    assert_eq!((problems.len(), s.menu_rows), (1, 4));
}

#[test]
fn groups_have_values_per_section() {
    let mut problems = Vec::new();
    let (s, _) = read(
        "[discounts.VIP]\nall = 5\nBlocks = 10.5\n[discounts.bad]\nall = 101\n\
         [sell-multipliers.vip]\nFood = 2\n",
        &mut problems,
    );
    assert_eq!(problems.len(), 1, "{problems:?}");
    let vip = s
        .discounts
        .iter()
        .find(|g| g.node.ends_with("vip"))
        .unwrap();
    assert_eq!(&*vip.node, "soulshop.discount.vip");
    assert_eq!(vip.value("blocks"), Some(10.5));
    assert_eq!(vip.value("Food"), Some(5.0));
    assert_eq!(s.multipliers[0].value("Food"), Some(2.0));
    assert_eq!(s.multipliers[0].value("Blocks"), None);
}

#[test]
fn currencies_read_economyshopgui_names_too() {
    assert_eq!("VAULT".parse(), Ok(Money::Economy(String::new())));
    assert_eq!("economy:gems".parse(), Ok(Money::Economy("gems".into())));
    assert_eq!(
        "ITEM:minecraft:emerald".parse(),
        Ok(Money::Item("minecraft:emerald".into()))
    );
    assert!("item".parse::<Money>().is_err());
    assert!("EXP".parse::<Money>().is_err());
}

#[test]
fn a_file_that_would_charge_another_currency_is_unusable() {
    assert!(unusable(DEFAULT).is_none());
    assert!(unusable("currency = \"levels\"").is_none());
    assert!(unusable("currency = \"gold\"").is_some());
    assert!(unusable("currency = 3").is_some());
    assert!(unusable("currency = \"levels").is_some());
}

#[test]
fn untouched_values_of_an_older_file_take_the_new_defaults() {
    let old = include_str!("../../defaults/config-0.1.toml");
    let mut problems = Vec::new();
    let (settings, buttons) = read(old, &mut problems);
    assert_eq!(problems, Vec::<String>::new());
    let (new, new_buttons) = read(DEFAULT, &mut problems);
    for (message, key) in Msg::ALL {
        assert_eq!(settings.message(*message), new.message(*message), "{key}");
    }
    for ((knob, key), (a, b)) in Knob::ALL.iter().zip(buttons.iter().zip(&new_buttons)) {
        assert_eq!((a.slot, &a.name), (b.slot, &b.name), "{knob:?} {key}");
    }
    assert!(superseded(old) > 20);
    assert_eq!(superseded(DEFAULT), 0);
}

#[test]
fn values_of_the_owner_stay() {
    let mut problems = Vec::new();
    let text = "[messages]\nno-room = \"Full.\"\nprefix = \"\"\n[buttons.back]\nslot = 2\n";
    let (s, buttons) = read(text, &mut problems);
    assert_eq!(s.message(Msg::NoRoom), Some(&Template::text("Full.")));
    assert_eq!(buttons[Knob::Back as usize].slot, 2);
    assert_eq!(superseded(text), 0);
}

#[test]
fn sounds_can_be_switched_off_at_once() {
    let (s, _) = read("[sounds]\nenabled = false\n", &mut Vec::new());
    assert!(s.trade_sound.is_none() && s.refuse_sound.is_none());
    assert!(s.click_sound.is_none() && s.page_sound.is_none());
}
