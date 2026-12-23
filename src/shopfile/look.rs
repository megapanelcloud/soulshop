//! What an item looks like and what it is made of.

use soulshale_plugin::{Color, ItemMeta, Potion, Profile};
use yaml_rust2::Yaml;

use super::Look;
use super::reader::{Reader, scalar};
use crate::logic::markup;
use crate::text::{self, Template};

impl Reader<'_> {
    pub fn look(&mut self, map: &Yaml) -> Option<Look> {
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
            plain_name = Some(markup::strip(&name).into());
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

    pub fn shown(&mut self, map: &Yaml, look: &mut Look, lore: &[String]) {
        if let Some(name) = self.text(map, &["displayname", "display-name"]) {
            look.plain_name
                .get_or_insert_with(|| markup::strip(&name).into());
            look.shown_name = Some(Template::name(&name));
        }
        let extra = self.lines(map, &["displaylore", "display-lore"]);
        let lines: Vec<&String> = lore.iter().chain(&extra).collect();
        look.lore = Template::lore(&lines);
    }

    pub fn enchantments(&mut self, map: &Yaml, material: &str, mut meta: ItemMeta) -> ItemMeta {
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

    pub fn special(&mut self, map: &Yaml, mut meta: ItemMeta) -> ItemMeta {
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
}

/// `#ff8800`, or `255,136,0` as EconomyShopGUI writes it.
pub fn rgb(text: &str) -> Option<Color> {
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
pub fn enchantment(name: &str) -> String {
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
