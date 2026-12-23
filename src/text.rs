//! Templates compiled once per reload, so that drawing a page only splices numbers into
//! finished JSON.

use std::borrow::Cow;

use soulshale_plugin::{Player, Text, Uuid, services};

use crate::logic::markup::{Style, codes, escape, quote, strip};

/// The first private-use character that stands for a placeholder while markup is compiled.
const MARK: u32 = 0xE000;

/// How many private-use characters are used as marks (the whole private-use area).
const MARKS: u32 = 0x1900;

/// The longest value a placeholder of another plugin puts into a text, in characters.
const MAX_FOREIGN: usize = 256;

/// The values a template can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Var {
    Amount,
    Balance,
    Buy,
    BuyLeft,
    Discount,
    Item,
    Items,
    Kept,
    Limit,
    Multiplier,
    Page,
    Pages,
    Player,
    Query,
    Reason,
    Restock,
    Section,
    Sell,
    SellLeft,
    Stock,
    Total,
}

impl Var {
    fn of(name: &str) -> Option<Var> {
        Some(match name {
            "amount" => Var::Amount,
            "balance" => Var::Balance,
            "buy" => Var::Buy,
            "buy-left" => Var::BuyLeft,
            "discount" => Var::Discount,
            "item" => Var::Item,
            "items" => Var::Items,
            "kept" => Var::Kept,
            "limit" => Var::Limit,
            "multiplier" => Var::Multiplier,
            "page" => Var::Page,
            "pages" => Var::Pages,
            "player" => Var::Player,
            "query" => Var::Query,
            "reason" => Var::Reason,
            "restock" => Var::Restock,
            "section" => Var::Section,
            "sell" => Var::Sell,
            "sell-left" => Var::SellLeft,
            "stock" => Var::Stock,
            "total" => Var::Total,
            _ => return None,
        })
    }
}

/// What a template is filled with.
pub trait Values {
    /// The value of a placeholder of SoulShop.
    fn var(&self, var: Var) -> Cow<'_, str>;
    /// The value of another plugin's placeholder, written `%namespace_params%`.
    fn foreign(&self, token: &str) -> String;
}

/// Values gathered in a list, with the player that other plugins' placeholders are about.
#[derive(Debug)]
pub struct Vals<'a> {
    player: Option<Uuid>,
    set: Vec<(Var, Cow<'a, str>)>,
}

impl<'a> Vals<'a> {
    pub fn new(player: Uuid) -> Vals<'a> {
        Vals {
            player: Some(player),
            set: Vec::new(),
        }
    }

    /// Sets a value; an earlier one is replaced.
    pub fn set(&mut self, var: Var, value: impl Into<Cow<'a, str>>) -> &mut Self {
        let value = value.into();
        match self.set.iter_mut().find(|(v, _)| *v == var) {
            Some(entry) => entry.1 = value,
            None => self.set.push((var, value)),
        }
        self
    }

    pub fn number(&mut self, var: Var, value: u32) -> &mut Self {
        self.set(var, value.to_string())
    }
}

impl Values for Vals<'_> {
    fn var(&self, var: Var) -> Cow<'_, str> {
        if let Some((_, value)) = self.set.iter().find(|(v, _)| *v == var) {
            return Cow::Borrowed(value);
        }
        match (var, self.player) {
            (Var::Player, Some(player)) => Player::new(player).name().unwrap_or_default().into(),
            _ => Cow::Borrowed(""),
        }
    }

    fn foreign(&self, token: &str) -> String {
        services::resolve_placeholders(self.player, token).unwrap_or_else(|_| token.to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Lit(Box<str>),
    Var(Var),
    Foreign(Box<str>),
}

/// A text as finished JSON with gaps for its placeholders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template(Box<[Part]>);

impl Template {
    /// Compiles a title or message.
    pub fn text(markup: &str) -> Template {
        Template::compile(&[markup], Style::Plain)
    }

    /// Compiles an item's name.
    pub fn name(markup: &str) -> Template {
        Template::compile(&[markup], Style::Item)
    }

    /// Compiles lines of lore: their JSON texts with commas between them.
    pub fn lore<S: AsRef<str>>(lines: &[S]) -> Template {
        Template::compile(lines, Style::Item)
    }

    /// JSON or SNBT that is finished already.
    pub fn raw(json: &str) -> Template {
        if json.is_empty() {
            Template::default()
        } else {
            Template([Part::Lit(json.into())].into())
        }
    }

    fn compile<S: AsRef<str>>(lines: &[S], style: Style) -> Template {
        let mut parts = Vec::new();
        let mut lit = String::new();
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                lit.push(',');
            }
            let (marked, vars) = mark(line.as_ref());
            for c in json(&marked, style).chars() {
                let found = u32::from(c)
                    .checked_sub(MARK)
                    .and_then(|i| vars.get(i as usize));
                match found {
                    Some(part) => {
                        if !lit.is_empty() {
                            parts.push(Part::Lit(std::mem::take(&mut lit).into()));
                        }
                        parts.push(part.clone());
                    }
                    None => lit.push(c),
                }
            }
        }
        if !lit.is_empty() {
            parts.push(Part::Lit(lit.into()));
        }
        Template(parts.into())
    }

    /// Whether it holds no text at all.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether other plugins fill in a part of it, so that it may change at any time.
    pub fn is_live(&self) -> bool {
        self.0.iter().any(|part| matches!(part, Part::Foreign(_)))
    }

    /// The JSON when nothing in it changes.
    pub fn fixed(&self) -> Option<&str> {
        match &*self.0 {
            [Part::Lit(lit)] => Some(lit),
            _ => None,
        }
    }

    /// Writes the JSON with the values of `values`.
    pub fn write(&self, out: &mut String, values: &dyn Values) {
        for part in &self.0 {
            match part {
                Part::Lit(lit) => out.push_str(lit),
                Part::Var(var) => escape(&values.var(*var), out),
                Part::Foreign(token) => {
                    let value = values.foreign(token);
                    let value: String = strip(&value).chars().take(MAX_FOREIGN).collect();
                    escape(&value, out);
                }
            }
        }
    }

    /// The text with the values of `values`.
    pub fn render(&self, values: &dyn Values) -> Text {
        match self.fixed() {
            Some(json) => Text::json(json),
            None => {
                let mut out = String::with_capacity(128);
                self.write(&mut out, values);
                Text::json(out)
            }
        }
    }
}

/// The text as a JSON component.
fn json(markup: &str, style: Style) -> String {
    let markup = codes(markup, style);
    let text = Text::mini(&markup);
    if text.is_json() {
        text.as_str().to_owned()
    } else {
        quote(text.as_str())
    }
}

/// Markup of a name or lore line as a JSON component without placeholders.
pub fn item_json(markup: &str) -> String {
    json(markup, Style::Item)
}

/// Replaces `%placeholders%` by marks; what is none stays as it is.
fn mark(text: &str) -> (String, Vec<Part>) {
    let mut out = String::with_capacity(text.len());
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%') {
        out.push_str(before);
        let token = after.split_once('%').and_then(|(name, tail)| {
            let part = match Var::of(name) {
                Some(var) => Part::Var(var),
                None if is_foreign(name) => Part::Foreign(format!("%{name}%").into()),
                None => return None,
            };
            Some((part, tail))
        });
        let mark = u32::try_from(parts.len())
            .ok()
            .filter(|&n| n < MARKS)
            .and_then(|n| char::from_u32(MARK + n));
        match (token, mark) {
            (Some((part, tail)), Some(mark)) => {
                if part == Part::Var(Var::Item) {
                    // A translation key, so that every player reads the item's name in their
                    // own language; a custom name is no key and shows as it is.
                    out.push_str("<lang:");
                    out.push(mark);
                    out.push('>');
                } else {
                    out.push(mark);
                }
                parts.push(part);
                rest = tail;
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    (out, parts)
}

/// Whether `name` reads as `namespace` or `namespace_params` of another plugin.
fn is_foreign(name: &str) -> bool {
    let (namespace, params) = name.split_once('_').unwrap_or((name, ""));
    !namespace.is_empty()
        && !params.is_empty()
        && name.len() <= 200
        && namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed;

    impl Values for Fixed {
        fn var(&self, var: Var) -> Cow<'_, str> {
            match var {
                Var::Buy => Cow::Borrowed("$1.50"),
                Var::Item => Cow::Borrowed("The \"Best\" \\ <red>"),
                _ => Cow::Borrowed("?"),
            }
        }

        fn foreign(&self, token: &str) -> String {
            format!("§a[{token}]")
        }
    }

    fn write(t: &Template) -> String {
        let mut out = String::new();
        t.write(&mut out, &Fixed);
        out
    }

    #[test]
    fn values_are_spliced_into_the_json() {
        let t = Template::name("&aPrice: <gold>%buy%");
        assert!(t.fixed().is_none());
        let json = write(&t);
        assert!(json.contains("$1.50"), "{json}");
        assert!(json.contains("gold") && json.contains("green"), "{json}");
        assert!(!json.contains('%') && !json.contains("&a"), "{json}");
    }

    #[test]
    fn values_cannot_break_out_of_the_json() {
        let json = write(&Template::text("Bought %item%!"));
        assert!(json.contains(r#"The \"Best\" \\ <red>"#), "{json}");
    }

    #[test]
    fn foreign_placeholders_are_kept_and_stripped_of_codes() {
        let json = write(&Template::text("Hi %player_name%"));
        assert!(json.contains("[%player_name%]"), "{json}");
        assert!(!json.contains('§'), "{json}");
    }

    #[test]
    fn percent_signs_that_are_no_placeholder_stay() {
        let t = Template::text("50% off, 100%");
        assert!(t.fixed().is_some_and(|j| j.contains("50% off, 100%")));
        let json = write(&Template::text("%discount%% off"));
        assert!(json.contains("?% off"), "{json}");
    }

    #[test]
    fn lore_lines_are_a_json_list() {
        let json = write(&Template::lore(&["a", "", "%buy%"]));
        assert!(
            json.starts_with('{') || json.starts_with('"') || json.starts_with('['),
            "{json}"
        );
        let whole = format!("[{json}]");
        // Balanced and with one element per line.
        let (mut depth, mut commas, mut inside, mut skip) = (0, 0, false, false);
        for c in whole.chars() {
            if std::mem::take(&mut skip) {
                continue;
            }
            match c {
                '\\' if inside => skip = true,
                '"' => inside = !inside,
                '[' | '{' if !inside => depth += 1,
                ']' | '}' if !inside => depth -= 1,
                ',' if !inside && depth == 1 => commas += 1,
                _ => {}
            }
        }
        assert_eq!((depth, commas), (0, 2), "{whole}");
        assert!(Template::lore::<&str>(&[]).is_empty());
    }
}
