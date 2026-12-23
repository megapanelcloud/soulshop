//! `sections/<name>.yml` and `shops/<name>.yml`, laid out as EconomyShopGUI's files. Reading
//! them needs no server, only the names of the items.

use std::collections::HashMap;
use std::fmt::Display;

use soulshale_plugin::{Color, ItemMeta, Potion, Profile};
use yaml_rust2::{Yaml, YamlLoader};

use crate::config::{Money, Problems};
use crate::market::{Dynamic, Rules};
use crate::price::MAX_MONEY;
use crate::text::{self, Template};

/// The most items one trade may ask for: a full inventory of stacks of 99.
pub const MAX_AMOUNT: u32 = 36 * 99;

/// The items of this server, by name.
#[derive(Debug, Default)]
pub struct Names(HashMap<Box<str>, u32>);

impl Names {
    /// `list` has the ids in the order of their numbers.
    pub fn new(list: &[String]) -> Names {
        Names(
            list.iter()
                .zip(0..)
                .map(|(name, id)| (name.as_str().into(), id))
                .collect(),
        )
    }

    /// The full id and number of `STONE`, `stone` or `minecraft:stone`.
    pub fn find(&self, material: &str) -> Option<(String, u32)> {
        let mut name = material
            .trim()
            .to_ascii_lowercase()
            .replace([' ', '-'], "_");
        if !name.contains(':') {
            name.insert_str(0, "minecraft:");
        }
        let id = *self.0.get(name.as_str())?;
        Some((name, id))
    }
}

/// How an item looks and what it is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// The item's full id and number.
    pub material: String,
    pub id: u32,
    /// Its components as `(name, SNBT)`, without those only the shop shows.
    pub meta: Vec<(String, String)>,
    /// A whole stack as SNBT instead of `material` and `meta`.
    pub stack: Option<String>,
    /// What the shop shows instead of the item's own name.
    pub shown_name: Option<Template>,
    /// Lines of the item itself, then lines only the shop shows.
    pub lore: Template,
    /// The name for messages, when it has one of its own.
    pub plain_name: Option<Box<str>>,
}

/// What a click on an item does when it is not for trading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Act {
    #[default]
    None,
    Close,
    Back,
    PageBack,
    PageNext,
    /// Opens another section.
    Section(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawItem {
    /// `page1.items.7`.
    pub path: String,
    pub slot: u8,
    pub look: Look,
    /// 0: not for sale, not bought.
    pub buy: f64,
    pub sell: f64,
    /// The amount the amount screen starts with.
    pub amount: u32,
    pub min_buy: u32,
    pub max_buy: u32,
    pub min_sell: u32,
    pub max_sell: u32,
    pub hidden: bool,
    pub give: bool,
    pub close: bool,
    pub permission: Option<String>,
    pub buy_commands: Vec<String>,
    pub sell_commands: Vec<String>,
    pub rules: Rules,
    pub act: Act,
}

#[derive(Debug)]
pub struct RawPage {
    pub title: Option<Template>,
    pub rows: u8,
    pub items: Vec<RawItem>,
}

#[derive(Debug)]
pub struct RawSection {
    pub name: String,
    /// Where it is in the main menu; `None`: the next free slot.
    pub slot: Option<u8>,
    pub title: String,
    pub icon: Look,
    pub hidden: bool,
    pub money: Option<Money>,
    pub fill: Option<Look>,
    pub pages: Vec<RawPage>,
}

/// Reads fields and notes what is wrong with them.
struct Reader<'a> {
    names: &'a Names,
    /// `shops/Blocks.yml: page1.items.3`.
    at: String,
    problems: &'a mut Problems,
}

/// A scalar as text, however YAML read it.
fn scalar(value: &Yaml) -> Option<String> {
    Some(match value {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(n) => n.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        _ => return None,
    })
}

impl Reader<'_> {
    fn problem(&mut self, what: impl Display) {
        self.problems.push(format!("{}: {what}", self.at));
    }

    /// The first of `keys` that is there.
    fn field<'y>(map: &'y Yaml, keys: &[&str]) -> Option<&'y Yaml> {
        keys.iter()
            .map(|&key| &map[key])
            .find(|v| !matches!(v, Yaml::BadValue | Yaml::Null))
    }

    fn text(&mut self, map: &Yaml, keys: &[&str]) -> Option<String> {
        let value = Self::field(map, keys)?;
        let text = scalar(value);
        if text.is_none() {
            self.problem(format_args!("{} must be a text", keys.join("/")));
        }
        text
    }

    fn lines(&mut self, map: &Yaml, keys: &[&str]) -> Vec<String> {
        let Some(value) = Self::field(map, keys) else {
            return Vec::new();
        };
        let lines = match value {
            Yaml::Array(lines) => lines.iter().map(scalar).collect(),
            one => scalar(one).map(|line| vec![line]),
        };
        lines.unwrap_or_else(|| {
            self.problem(format_args!("{} must be a list of texts", keys.join("/")));
            Vec::new()
        })
    }

    fn bool(&mut self, map: &Yaml, keys: &[&str], default: bool) -> bool {
        match self.text(map, keys).as_deref() {
            None => default,
            Some("true" | "yes" | "on") => true,
            Some("false" | "no" | "off") => false,
            Some(other) => {
                self.problem(format_args!(
                    "{} must be true or false, not {other}",
                    keys.join("/")
                ));
                default
            }
        }
    }

    fn number(&mut self, map: &Yaml, keys: &[&str]) -> Option<f64> {
        let text = self.text(map, keys)?;
        let number = text
            .trim()
            .trim_end_matches('%')
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite());
        if number.is_none() {
            self.problem(format_args!(
                "{} must be a number, not {text}",
                keys.join("/")
            ));
        }
        number
    }

    /// A price; absent or negative: none.
    fn price(&mut self, map: &Yaml, key: &str) -> f64 {
        match self.number(map, &[key]) {
            Some(n) if n > MAX_MONEY => {
                self.problem(format_args!("{key} is too high"));
                0.0
            }
            Some(n) => n.max(0.0),
            None => 0.0,
        }
    }

    /// A whole number; absent, or negative as in EconomyShopGUI's files: none.
    fn count(&mut self, map: &Yaml, keys: &[&str]) -> Option<u32> {
        let n = self.number(map, keys)?;
        if n < 0.0 {
            return None;
        }
        if n.fract() != 0.0 || n > f64::from(u32::MAX) {
            self.problem(format_args!("{} must be a whole number", keys.join("/")));
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        Some(n as u32)
    }

    fn duration(&mut self, map: &Yaml, keys: &[&str]) -> Option<u32> {
        let text = self.text(map, keys)?;
        let seconds = seconds(&text);
        if seconds.is_none() {
            self.problem(format_args!(
                "{} must be a time such as 30m, 12h or 1d, not {text}",
                keys.join("/")
            ));
        }
        seconds
    }

    fn material(&mut self, map: &Yaml) -> Option<(String, u32)> {
        let Some(material) = self.text(map, &["material"]) else {
            self.problem("material is missing");
            return None;
        };
        let found = self.names.find(&material);
        if found.is_none() {
            self.problem(format_args!("there is no item {material}"));
        }
        found
    }

    fn look(&mut self, map: &Yaml) -> Option<Look> {
        if let Some(stack) = self.text(map, &["stack"]) {
            let mut look = Look {
                stack: Some(stack),
                ..Look::default()
            };
            self.shown(map, &mut look, &[]);
            return Some(look);
        }
        let (material, id) = self.material(map)?;
        let mut meta = ItemMeta::new();
        let mut plain_name = None;
        if let Some(name) = self.text(map, &["name"]) {
            meta = meta.component("minecraft:custom_name", text::item_json(&name));
            plain_name = Some(text::strip(&name).into());
        }
        let lore = self.lines(map, &["lore"]);
        if !lore.is_empty() {
            let lines: Vec<String> = lore.iter().map(|l| text::item_json(l)).collect();
            meta = meta.component("minecraft:lore", format!("[{}]", lines.join(",")));
        }
        meta = self.enchantments(map, &material, meta);
        meta = self.special(map, meta);
        if let Some(components) = Self::field(map, &["components"]) {
            match components {
                Yaml::Hash(all) => {
                    for (name, snbt) in all {
                        match (scalar(name), scalar(snbt)) {
                            (Some(name), Some(snbt)) => meta = meta.component(&name, snbt),
                            _ => self.problem("components must be names with SNBT texts"),
                        }
                    }
                }
                Yaml::Array(all) => {
                    for line in all {
                        match scalar(line).as_deref().and_then(|l| l.split_once('=')) {
                            Some((name, snbt)) => meta = meta.component(name.trim(), snbt.trim()),
                            None => self.problem("components must be texts such as name={...}"),
                        }
                    }
                }
                _ => self.problem("components must be a list"),
            }
        }
        let mut look = Look {
            material,
            id,
            meta: meta.components(),
            plain_name,
            ..Look::default()
        };
        self.shown(map, &mut look, &lore);
        Some(look)
    }

    fn shown(&mut self, map: &Yaml, look: &mut Look, lore: &[String]) {
        if let Some(name) = self.text(map, &["displayname", "display-name"]) {
            look.plain_name
                .get_or_insert_with(|| text::strip(&name).into());
            look.shown_name = Some(Template::name(&name));
        }
        let extra = self.lines(map, &["displaylore", "display-lore"]);
        let lines: Vec<&String> = lore.iter().chain(&extra).collect();
        look.lore = Template::lore(&lines);
    }

    fn enchantments(&mut self, map: &Yaml, material: &str, mut meta: ItemMeta) -> ItemMeta {
        for line in self.lines(map, &["enchantments"]) {
            let (name, level) = line.split_once(':').unwrap_or((&line, "1"));
            // `minecraft:sharpness:5` has the level behind the last colon.
            let (name, level) = if name == "minecraft" {
                level.split_once(':').unwrap_or((level, "1"))
            } else {
                (name, level)
            };
            let Some(level) = level.trim().parse::<u32>().ok().filter(|l| *l <= 255) else {
                self.problem(format_args!("bad enchantment {line}, write sharpness:5"));
                continue;
            };
            let name = format!("minecraft:{}", enchantment(name.trim()));
            meta = if material == "minecraft:enchanted_book" {
                meta.store_enchant(&name, level)
            } else {
                meta.enchant(&name, level)
            };
        }
        meta
    }

    fn special(&mut self, map: &Yaml, mut meta: ItemMeta) -> ItemMeta {
        if let Some(potion) = self.lines(map, &["potiontypes", "potion"]).first() {
            let mut name = potion.to_ascii_lowercase();
            for (bukkit, vanilla) in [
                ("speed", "swiftness"),
                ("jump", "leaping"),
                ("regen", "regeneration"),
                ("instant_heal", "healing"),
                ("instant_damage", "harming"),
            ] {
                if name.strip_prefix("minecraft:").unwrap_or(&name) == bukkit {
                    vanilla.clone_into(&mut name);
                }
            }
            if !name.contains(':') {
                name.insert_str(0, "minecraft:");
            }
            meta = meta.potion(&Potion::of(&name));
        }
        if let Some(mob) = self.text(map, &["spawnertype", "spawner"]) {
            let mob = mob.to_ascii_lowercase();
            let mob = mob.strip_prefix("minecraft:").unwrap_or(&mob);
            if mob.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                meta = meta.component(
                    "minecraft:block_entity_data",
                    format!(
                        "{{id:\"minecraft:mob_spawner\",\
                         SpawnData:{{entity:{{id:\"minecraft:{mob}\"}}}}}}"
                    ),
                );
            } else {
                self.problem(format_args!("bad spawnertype {mob}"));
            }
        }
        if let Some(owner) = self.text(map, &["skullowner"]) {
            meta = meta.profile(&Profile::named(owner));
        }
        if let Some(texture) = self.text(map, &["skull-texture"]) {
            meta = meta.profile(&Profile::textures(texture));
        }
        if let Some(color) = self.text(map, &["armorcolor", "color"]) {
            match rgb(&color) {
                Some(color) => meta = meta.color(color),
                None => self.problem(format_args!("bad colour {color}, write #ff8800")),
            }
        }
        if let Some(data) = self.number(map, &["CustomModelData", "custom-model-data"]) {
            #[expect(clippy::cast_possible_truncation, reason = "model data is a float")]
            let data = data as f32;
            meta = meta.custom_model_data(data);
        }
        if let Some(model) = self.text(map, &["item-model"]) {
            meta = meta.model(&model);
        }
        if self.bool(map, &["enchantment-glint"], false) {
            meta = meta.glint(true);
        }
        if self.bool(map, &["unbreakable"], false) {
            meta = meta.unbreakable();
        }
        for flag in self.lines(map, &["item-flags"]) {
            let component = match flag.to_ascii_uppercase().as_str() {
                "HIDE_ENCHANTS" => "minecraft:enchantments",
                "HIDE_STORED_ENCHANTS" => "minecraft:stored_enchantments",
                "HIDE_ATTRIBUTES" => "minecraft:attribute_modifiers",
                "HIDE_UNBREAKABLE" => "minecraft:unbreakable",
                "HIDE_DYE" => "minecraft:dyed_color",
                "HIDE_ARMOR_TRIM" => "minecraft:trim",
                "HIDE_ADDITIONAL_TOOLTIP" | "HIDE_POTION_EFFECTS" => "minecraft:potion_contents",
                _ => {
                    self.problem(format_args!("unknown item flag {flag}"));
                    continue;
                }
            };
            meta = meta.hide(component);
        }
        meta
    }

    fn rules(&mut self, map: &Yaml) -> Rules {
        let dynamic = match Self::field(map, &["dynamic-pricing"]) {
            None | Some(Yaml::Boolean(false)) => None,
            Some(value) => {
                let mut part = |keys: &[&str], default: f64, max: f64| {
                    let value = self.number(value, keys).unwrap_or(default);
                    value.clamp(0.0, max) / 100.0
                };
                Some(Dynamic {
                    step: part(&["step"], 0.05, 100.0),
                    up: part(&["rise"], 50.0, 10_000.0),
                    // Falling by all of it would give the item away.
                    down: part(&["fall"], 50.0, 99.0),
                    recovery: self.duration(value, &["recovery"]).unwrap_or(12 * 3600),
                })
            }
        };
        let rules = Rules {
            stock: self.count(map, &["stock-limit-global", "stock"]),
            buy_limit: self.count(map, &["stock-limit-player", "buy-limit"]),
            sell_stock: self.count(map, &["sell-limit-global"]),
            sell_limit: self.count(map, &["sell-limit-player", "sell-limit"]),
            restock: self.duration(map, &["restock"]).unwrap_or(0),
            dynamic,
        };
        if rules.restock > 0
            && rules
                == (Rules {
                    restock: rules.restock,
                    ..Rules::default()
                })
        {
            self.problem("restock does nothing without a limit");
        }
        rules
    }

    fn act(&mut self, map: &Yaml) -> Act {
        if let Some(section) = self.text(map, &["section"]) {
            return Act::Section(section);
        }
        match self
            .text(map, &["action"])
            .map(|a| a.to_ascii_uppercase())
            .as_deref()
        {
            None => Act::None,
            Some("CLOSE") => Act::Close,
            Some("BACK") => Act::Back,
            Some("PAGE_BACK") => Act::PageBack,
            Some("PAGE_NEXT") => Act::PageNext,
            Some(other) => {
                self.problem(format_args!("unknown action {other}"));
                Act::None
            }
        }
    }

    fn item(&mut self, map: &Yaml, path: String) -> Option<RawItem> {
        let look = self.look(map)?;
        let (buy, sell) = (self.price(map, "buy"), self.price(map, "sell"));
        let limit =
            |n: Option<u32>, default: u32| n.filter(|&n| n > 0).unwrap_or(default).min(MAX_AMOUNT);
        let item = RawItem {
            path,
            slot: 0,
            look,
            buy,
            sell,
            amount: limit(self.count(map, &["stack-size"]), 1),
            min_buy: limit(self.count(map, &["min-buy"]), 1),
            max_buy: limit(self.count(map, &["max-buy"]), MAX_AMOUNT),
            min_sell: limit(self.count(map, &["min-sell"]), 1),
            max_sell: limit(self.count(map, &["max-sell"]), MAX_AMOUNT),
            hidden: self.bool(map, &["hidden"], false),
            give: self.bool(map, &["giveItem", "give-item"], true),
            close: self.bool(map, &["close-menu"], false),
            permission: self.text(map, &["permission"]),
            buy_commands: self.lines(map, &["buy-commands"]),
            sell_commands: self.lines(map, &["sell-commands"]),
            rules: self.rules(map),
            act: self.act(map),
        };
        if item.min_buy > item.max_buy || item.min_sell > item.max_sell {
            self.problem("the smallest amount is above the largest");
            return None;
        }
        Some(item)
    }
}

/// `30s`, `15m`, `12h`, `1d`, `1w`, combined as in `1d12h`, or seconds alone.
pub fn seconds(text: &str) -> Option<u32> {
    let text = text.trim();
    if let Ok(n) = text.parse() {
        return Some(n);
    }
    let mut total = 0u32;
    let mut digits = String::new();
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            'w' => 604_800,
            _ => return None,
        };
        let n: u32 = digits.parse().ok()?;
        digits.clear();
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    (digits.is_empty() && !text.is_empty()).then_some(total)
}

/// Seconds as `1d 2h`, the two largest units.
pub fn time_left(seconds: u64) -> String {
    let units = [(86_400, 'd'), (3600, 'h'), (60, 'm'), (1, 's')];
    let mut rest = seconds;
    let mut out = String::new();
    let mut shown = 0;
    for (size, name) in units {
        let n = rest / size;
        rest %= size;
        if n > 0 {
            if shown > 0 {
                out.push(' ');
            }
            out.push_str(&n.to_string());
            out.push(name);
            shown += 1;
        }
        if shown == 2 {
            break;
        }
    }
    if out.is_empty() { "0s".into() } else { out }
}

/// `#ff8800`, or `255,136,0` as EconomyShopGUI writes it.
fn rgb(text: &str) -> Option<Color> {
    let value = if let Some(hex) = text.trim().strip_prefix('#') {
        u32::from_str_radix(hex, 16)
            .ok()
            .filter(|_| hex.len() == 6)?
    } else {
        let mut parts = text.split([',', ' ']).filter(|p| !p.is_empty());
        let mut value = 0;
        for _ in 0..3 {
            value = value << 8 | u32::from(parts.next()?.trim().parse::<u8>().ok()?);
        }
        parts.next().is_none().then_some(value)?
    };
    Some(Color::rgb(value))
}

/// An enchantment's id; the old Bukkit names are known too.
fn enchantment(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "protection_environmental" => "protection",
        "protection_fire" => "fire_protection",
        "protection_fall" => "feather_falling",
        "protection_explosions" => "blast_protection",
        "protection_projectile" => "projectile_protection",
        "oxygen" => "respiration",
        "water_worker" => "aqua_affinity",
        "damage_all" => "sharpness",
        "damage_undead" => "smite",
        "damage_arthropods" => "bane_of_arthropods",
        "loot_bonus_mobs" => "looting",
        "loot_bonus_blocks" => "fortune",
        "sweeping" => "sweeping_edge",
        "dig_speed" => "efficiency",
        "durability" => "unbreaking",
        "arrow_damage" => "power",
        "arrow_knockback" => "punch",
        "arrow_fire" => "flame",
        "arrow_infinite" => "infinity",
        "luck" => "luck_of_the_sea",
        other => other,
    }
    .to_owned()
}

/// The slots of `7`, `0-8` or a list of both.
fn slots(value: &Yaml) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut add = |text: &str| -> Option<()> {
        for part in text.split(',') {
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let (first, last): (u8, u8) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
            if first > last || last >= 54 {
                return None;
            }
            out.extend(first..=last);
        }
        Some(())
    };
    match value {
        Yaml::Array(parts) => {
            for part in parts {
                add(&scalar(part)?)?;
            }
        }
        one => add(&scalar(one)?)?,
    }
    Some(out)
}

fn document(file: &str, text: &str, problems: &mut Problems) -> Option<Yaml> {
    match YamlLoader::load_from_str(text) {
        Ok(docs) => match docs.into_iter().next() {
            Some(doc @ Yaml::Hash(_)) => return Some(doc),
            _ => problems.push(format!("{file} is empty")),
        },
        Err(e) => problems.push(format!("{file} cannot be read: {e}")),
    }
    None
}

/// Reads a section and its shop. `None` when it is switched off or cannot be read.
pub fn read(
    name: &str,
    section: &str,
    shop: Option<&str>,
    names: &Names,
    problems: &mut Problems,
) -> Option<RawSection> {
    let file = format!("sections/{name}.yml");
    let doc = document(&file, section, problems)?;
    let mut r = Reader {
        names,
        at: file,
        problems,
    };
    if !r.bool(&doc, &["enable"], true) {
        return None;
    }
    let icon = match Reader::field(&doc, &["item"]) {
        Some(item) => r.look(item),
        None => {
            r.problem("item is missing");
            None
        }
    }?;
    let slot = match Reader::field(&doc, &["slot"]) {
        None => None,
        Some(slot) => match slots(slot).as_deref() {
            Some([slot]) => Some(*slot),
            _ => {
                r.problem("slot must be one number from 0 to 53");
                None
            }
        },
    };
    let money = r
        .text(&doc, &["economy"])
        .and_then(|m| match m.parse::<Money>() {
            Ok(money) => Some(money),
            Err(e) => {
                r.problem(e);
                None
            }
        });
    let title = r.text(&doc, &["title"]).unwrap_or_else(|| name.to_owned());
    let hidden = r.bool(&doc, &["hidden"], false);
    let fill = Reader::field(&doc, &["fill-item"])
        .cloned()
        .and_then(|fill| r.look(&fill));
    let pages = match shop {
        Some(text) => pages(name, text, names, r.problems),
        None => {
            r.problem(format_args!("shops/{name}.yml is missing"));
            Vec::new()
        }
    };
    if pages.is_empty() {
        return None;
    }
    Some(RawSection {
        name: name.to_owned(),
        slot,
        title,
        icon,
        hidden,
        money,
        fill,
        pages,
    })
}

fn pages(name: &str, text: &str, names: &Names, problems: &mut Problems) -> Vec<RawPage> {
    let file = format!("shops/{name}.yml");
    let Some(doc) = document(&file, text, problems) else {
        return Vec::new();
    };
    let Some(pages) = doc["pages"].as_hash() else {
        problems.push(format!("{file}: pages is missing"));
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, page) in pages {
        let Some(key) = scalar(key) else { continue };
        let mut r = Reader {
            names,
            at: format!("{file}: {key}"),
            problems: &mut *problems,
        };
        let rows = r.count(page, &["gui-rows"]).unwrap_or(6).clamp(1, 6);
        let rows = u8::try_from(rows).unwrap_or(6);
        let title = r.text(page, &["title"]).map(|t| Template::text(&t));
        let mut items = Vec::new();
        for (item_key, item) in page["items"].as_hash().into_iter().flatten() {
            let Some(item_key) = scalar(item_key) else {
                continue;
            };
            let path = format!("{key}.items.{item_key}");
            r.at = format!("{file}: {path}");
            let places = match Reader::field(item, &["slot"]) {
                None => vec![None],
                Some(slot) => match slots(slot) {
                    Some(slots) => slots.into_iter().map(Some).collect(),
                    None => {
                        r.problem("slot must be numbers from 0 to 53 such as 4 or 0-8");
                        continue;
                    }
                },
            };
            if let Some(item) = r.item(item, path) {
                items.push((item, places));
            }
        }
        r.at = format!("{file}: {key}");
        let items = arrange(items, rows, &mut r);
        out.push(RawPage { title, rows, items });
    }
    out
}

/// Gives the items without a slot the free ones, in order, above the row of buttons.
fn arrange(items: Vec<(RawItem, Vec<Option<u8>>)>, rows: u8, r: &mut Reader<'_>) -> Vec<RawItem> {
    let size = rows * 9;
    let mut taken: u64 = 0;
    for slot in items.iter().flat_map(|(_, places)| places).flatten() {
        taken |= 1 << slot;
    }
    let buttons = if rows > 1 { size - 9 } else { size };
    let mut free = (0..buttons).filter(|slot| taken & (1 << slot) == 0);
    let mut out = Vec::new();
    let mut lost = 0;
    for (item, places) in items {
        for place in places {
            match place.or_else(|| free.next()) {
                Some(slot) if slot < size => out.push(RawItem {
                    slot,
                    ..item.clone()
                }),
                _ => lost += 1,
            }
        }
    }
    if lost > 0 {
        r.problem(format_args!(
            "{lost} items have no place on this page, move them to another one"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn times_read_and_show() {
        assert_eq!(seconds("90"), Some(90));
        assert_eq!(seconds("1d12h"), Some(129_600));
        assert_eq!(seconds("5x"), None);
        assert_eq!(seconds("m"), None);
        assert_eq!(seconds("99999999w"), None);
        assert_eq!(time_left(129_661), "1d 12h");
        assert_eq!(time_left(61), "1m 1s");
        assert_eq!(time_left(0), "0s");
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
}
