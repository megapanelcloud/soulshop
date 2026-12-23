use toml::Table;

use super::read::find;
use super::*;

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
    assert!(s.click_sound.is_none() && s.trade_sound.is_some());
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
