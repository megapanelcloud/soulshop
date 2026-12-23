//! Reads single fields and notes what is wrong with them.

use std::fmt::Display;

use yaml_rust2::Yaml;

use super::Names;
use crate::config::Problems;
use crate::logic::duration::seconds;
use crate::logic::price::MAX_MONEY;

/// Reads fields and notes what is wrong with them.
pub struct Reader<'a> {
    pub names: &'a Names,
    /// `shops/Blocks.yml: page1.items.3`.
    pub at: String,
    pub problems: &'a mut Problems,
}

/// A scalar as text, however YAML read it.
pub fn scalar(value: &Yaml) -> Option<String> {
    Some(match value {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(n) => n.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        _ => return None,
    })
}

impl Reader<'_> {
    pub fn problem(&mut self, what: impl Display) {
        self.problems.push(format!("{}: {what}", self.at));
    }

    /// The first of `keys` that is there.
    pub fn field<'y>(map: &'y Yaml, keys: &[&str]) -> Option<&'y Yaml> {
        keys.iter()
            .map(|&key| &map[key])
            .find(|v| !matches!(v, Yaml::BadValue | Yaml::Null))
    }

    pub fn text(&mut self, map: &Yaml, keys: &[&str]) -> Option<String> {
        let value = Self::field(map, keys)?;
        let text = scalar(value);
        if text.is_none() {
            self.problem(format_args!("{} must be a text", keys.join("/")));
        }
        text
    }

    pub fn lines(&mut self, map: &Yaml, keys: &[&str]) -> Vec<String> {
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

    pub fn bool(&mut self, map: &Yaml, keys: &[&str], default: bool) -> bool {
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

    pub fn number(&mut self, map: &Yaml, keys: &[&str]) -> Option<f64> {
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
    pub fn price(&mut self, map: &Yaml, key: &str) -> f64 {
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
    pub fn count(&mut self, map: &Yaml, keys: &[&str]) -> Option<u32> {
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

    pub fn duration(&mut self, map: &Yaml, keys: &[&str]) -> Option<u32> {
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

    pub fn material(&mut self, map: &Yaml) -> Option<(String, u32)> {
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
}
