//! Texts: `&` codes and `MiniMessage` markup, and templates compiled once per reload, so that
//! drawing a page only splices numbers into finished JSON.

use std::borrow::Cow;

use soulshale_plugin::{Player, Text, Uuid, services};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    /// Item names and lore, which the client shows in italics unless told otherwise.
    Item,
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

/// Turns `&a`, `&#ff8800`, `&x&f&f&8&8&0&0` and the same with `§` into `MiniMessage` tags.
fn codes(text: &str, style: Style) -> Cow<'_, str> {
    let (base, reset) = match style {
        Style::Plain => ("", "<reset>"),
        Style::Item => ("<!i><white>", "<reset><!i><white>"),
    };
    if base.is_empty() && !text.contains(['&', '§']) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + base.len() + 16);
    out.push_str(base);
    let mut rest = text;
    while let Some(at) = rest.find(['&', '§']) {
        let (before, code) = rest.split_at(at);
        out.push_str(before);
        let mut chars = code.chars();
        let sign = chars.next().unwrap_or('&');
        let after = chars.as_str();
        if let Some((tag, tail)) = hex(after, sign) {
            out.push_str(reset);
            out.push_str("<#");
            out.push_str(&tag);
            out.push('>');
            rest = tail;
        } else if let Some((tag, color)) = chars.next().and_then(code_tag) {
            if color {
                out.push_str(reset);
            }
            out.push_str(if tag == "reset" { reset } else { "<" });
            if tag != "reset" {
                out.push_str(tag);
                out.push('>');
            }
            rest = chars.as_str();
        } else {
            // `§` alone would make the whole text plain.
            if sign == '&' {
                out.push('&');
            }
            rest = after;
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// A hex colour after the sign, `#rrggbb` or `x` with a sign before each digit.
fn hex(after: &str, sign: char) -> Option<(String, &str)> {
    let is_hex = |s: &str| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(tail) = after.strip_prefix('#') {
        let digits = tail.get(..6).filter(|d| is_hex(d))?;
        return Some((digits.to_owned(), tail.get(6..)?));
    }
    let mut tail = after.strip_prefix(['x', 'X'])?;
    let mut digits = String::with_capacity(6);
    for _ in 0..6 {
        tail = tail.strip_prefix(sign)?;
        let digit = tail.chars().next().filter(char::is_ascii_hexdigit)?;
        digits.push(digit);
        tail = tail.get(1..)?;
    }
    Some((digits, tail))
}

/// The tag of a code and whether it is a colour.
fn code_tag(code: char) -> Option<(&'static str, bool)> {
    Some(match code.to_ascii_lowercase() {
        '0' => ("black", true),
        '1' => ("dark_blue", true),
        '2' => ("dark_green", true),
        '3' => ("dark_aqua", true),
        '4' => ("dark_red", true),
        '5' => ("dark_purple", true),
        '6' => ("gold", true),
        '7' => ("gray", true),
        '8' => ("dark_gray", true),
        '9' => ("blue", true),
        'a' => ("green", true),
        'b' => ("aqua", true),
        'c' => ("red", true),
        'd' => ("light_purple", true),
        'e' => ("yellow", true),
        'f' => ("white", true),
        'k' => ("obfuscated", false),
        'l' => ("bold", false),
        'm' => ("strikethrough", false),
        'n' => ("underlined", false),
        'o' => ("italic", false),
        'r' => ("reset", false),
        _ => return None,
    })
}

/// A text without `§` and `&` codes and without `MiniMessage` tags.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let after = rest.get(c.len_utf8()..).unwrap_or_default();
        if matches!(c, '&' | '§') {
            if let Some((_, tail)) = hex(after, c) {
                rest = tail;
                continue;
            }
            if let Some(code) = after.chars().next().filter(|&c| code_tag(c).is_some()) {
                rest = after.get(code.len_utf8()..).unwrap_or_default();
                continue;
            }
        }
        if c == '<'
            && let Some((tag, tail)) = after.split_once('>')
            && is_tag(tag)
        {
            rest = tail;
            continue;
        }
        out.push(c);
        rest = after;
    }
    out
}

fn is_tag(tag: &str) -> bool {
    let tag = tag.trim_start_matches(['/', '!', '#']);
    !tag.is_empty()
        && tag
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && !tag.contains(['<', ' '])
}

/// Appends `value` as the inside of a JSON string, which reads as SNBT too.
pub fn escape(value: &str, out: &mut String) {
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            // Other control characters have no place in a name or a message.
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
}

/// `value` as a JSON string.
pub fn quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    escape(value, &mut out);
    out.push('"');
    out
}

/// `stone_bricks` as "Stone Bricks".
pub fn pretty(id: &str) -> String {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    let mut out = String::with_capacity(id.len());
    for word in id.split(['_', '/', ' ']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let small = matches!(word, "of" | "and" | "the" | "on" | "a" | "with");
        let mut chars = word.chars();
        match chars.next() {
            Some(first) if !small || out.is_empty() => out.extend(first.to_uppercase()),
            Some(first) => out.push(first),
            None => {}
        }
        out.push_str(chars.as_str());
    }
    out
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

    #[test]
    fn legacy_codes_become_tags() {
        let codes = |s| codes(s, Style::Plain).into_owned();
        assert_eq!(codes("&aHi"), "<reset><green>Hi");
        assert_eq!(codes("§lHi&r!"), "<bold>Hi<reset>!");
        assert_eq!(codes("&#ff8800x"), "<reset><#ff8800>x");
        assert_eq!(codes("&x&f&f&8&8&0&0x"), "<reset><#ff8800>x");
        assert_eq!(codes("Fish & Chips"), "Fish & Chips");
        assert_eq!(codes("&"), "&");
        assert_eq!(codes("ü&zß"), "ü&zß");
    }

    #[test]
    fn plain_text_is_stripped() {
        assert_eq!(strip("&a<bold>Stone</bold> &#ff8800Bricks"), "Stone Bricks");
        assert_eq!(strip("1 < 2 & 3 > 2"), "1 < 2 & 3 > 2");
    }

    #[test]
    fn ids_read_as_names() {
        assert_eq!(pretty("minecraft:stone_bricks"), "Stone Bricks");
        assert_eq!(pretty("lily_of_the_valley"), "Lily of the Valley");
    }
}
