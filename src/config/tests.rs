use toml::Table;

use super::read::find;
use super::{
    Button, Click, DEFAULT, Knob, Lore, Money, Msg, Problems, Settings,
    economyshopgui_placeholders, superseded, unusable,
};
use crate::lang::Languages;
use crate::text::Template;

fn read(text: &str, problems: &mut Problems) -> (Settings, Vec<Button>) {
    super::read(text, &Languages::default(), problems)
}

/// The index of German among the shipped languages.
const GERMAN: usize = 1;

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
    assert!(s.words.get(0).message(Msg::Bought).is_some());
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
        for language in [0, GERMAN] {
            let (old, new) = (settings.words.get(language), new.words.get(language));
            assert_eq!(old.message(*message), new.message(*message), "{key}");
        }
    }
    for ((knob, key), (a, b)) in Knob::ALL.iter().zip(buttons.iter().zip(&new_buttons)) {
        let names = |x: &Button| x.texts.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        assert_eq!((a.slot, names(a)), (b.slot, names(b)), "{knob:?} {key}");
    }
    assert!(superseded(old) > 20);
    assert_eq!(superseded(DEFAULT), 0);
}

#[test]
fn values_of_the_owner_stay() {
    let mut problems = Vec::new();
    let text = "[messages]\nno-room = \"Full.\"\nprefix = \"\"\n[buttons.back]\nslot = 2\n";
    let (s, buttons) = read(text, &mut problems);
    for language in [0, GERMAN] {
        let words = s.words.get(language);
        assert_eq!(words.message(Msg::NoRoom), Some(&Template::text("Full.")));
    }
    assert_eq!(buttons[Knob::Back as usize].slot, 2);
    assert_eq!(superseded(text), 0);
}

#[test]
fn sounds_can_be_switched_off_at_once() {
    let (s, _) = read("[sounds]\nenabled = false\n", &mut Vec::new());
    assert!(s.trade_sound.is_none() && s.refuse_sound.is_none());
    assert!(s.click_sound.is_none() && s.page_sound.is_none());
}

#[test]
fn every_text_of_the_file_is_in_the_english_language_file() {
    fn texts<'t>(table: &'t Table, path: &str, out: &mut Vec<(String, &'t toml::Value)>) {
        for (key, value) in table {
            let path = format!("{path}{key}");
            match value {
                toml::Value::Table(inner) => texts(inner, &format!("{path}."), out),
                value => out.push((path, value)),
            }
        }
    }
    let languages = Languages::default();
    let english = &languages.tables()[0];
    let default: Table = DEFAULT.parse().unwrap();
    let mut all = Vec::new();
    texts(&default, "", &mut all);
    let shown = |key: &str| {
        let group = [
            "item-lore.",
            "messages.",
            "help.",
            "screens.",
            "currency-format.",
        ];
        group
            .iter()
            .any(|g| key.starts_with(g) && key != "currency-format.economy")
            || key.ends_with(".title")
            || (key.starts_with("buttons.") && (key.ends_with(".name") || key.ends_with(".lore")))
    };
    for (key, value) in all.iter().filter(|(key, _)| shown(key)) {
        let written = match value {
            toml::Value::Array(lines) => lines
                .iter()
                .filter_map(toml::Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            line => line.as_str().unwrap().to_owned(),
        };
        assert_eq!(english.get(key), Some(&written), "{key}");
    }
}

#[test]
fn untouched_texts_follow_the_language_and_changed_ones_stay() {
    let text = "[messages]\nno-room = \"Full.\"\n[screens]\nbuy = \"<dark_gray>Buy %item%\"\n";
    let (s, buttons) = read(text, &mut Vec::new());
    let (english, german) = (s.words.get(0), s.words.get(GERMAN));
    assert_eq!(german.message(Msg::NoRoom), english.message(Msg::NoRoom));
    assert_ne!(german.message(Msg::NoMoney), english.message(Msg::NoMoney));
    assert_ne!(german.buy_title, english.buy_title);
    assert_ne!(german.lore(Lore::Buy), english.lore(Lore::Buy));
    assert_eq!(&*german.levels_format, "%amount% Level");
    let back = &buttons[Knob::Back as usize].texts;
    assert_eq!(back[0].0, Template::name("<white>Back"));
    assert_eq!(back[GERMAN].0, Template::name("<white>Zurück"));
}
