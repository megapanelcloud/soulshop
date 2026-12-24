//! Texts without the server: `&` codes, JSON strings and names.

use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    /// Item names and lore, which the client shows in italics unless told otherwise.
    Item,
}

/// Turns `&a`, `&#ff8800`, `&x&f&f&8&8&0&0` and the same with `§` into `MiniMessage` tags.
pub fn codes(text: &str, style: Style) -> Cow<'_, str> {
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
pub fn hex(after: &str, sign: char) -> Option<(String, &str)> {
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
pub fn code_tag(code: char) -> Option<(&'static str, bool)> {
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

pub fn is_tag(tag: &str) -> bool {
    let tag = tag.trim_start_matches(['/', '!', '#']);
    !tag.is_empty()
        && tag
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && !tag.contains(['<', ' '])
}

/// A section's title without its page count, as `Blocks (%page%/%pages%)` has one.
pub fn without_pages(title: &str) -> String {
    let title = title
        .replace("(%page%/%pages%)", "")
        .replace("%page%/%pages%", "")
        .replace("%page%", "")
        .replace("%pages%", "");
    title.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// The key of `{translate:"block.minecraft.stone"}`.
pub fn translation_key(snbt: &str) -> Option<String> {
    let (_, rest) = snbt.split_once("translate")?;
    let rest = rest.trim_start_matches(['"', '\'', ':', ' ']);
    let key: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    (!key.is_empty()).then_some(key)
}

pub fn uuid_text(n: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        n >> 96,
        n >> 80 & 0xffff,
        n >> 64 & 0xffff,
        n >> 48 & 0xffff,
        n & 0xffff_ffff_ffff
    )
}

/// Fills `%amount%` and `%currency%` of a currency format.
pub fn amount_text(format: &str, amount: &str, currency: &str) -> String {
    format
        .replace("%amount%", amount)
        .replace("%currency%", currency)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn section_names_have_no_page_count() {
        assert_eq!(without_pages("Blocks (%page%/%pages%)"), "Blocks");
        assert_eq!(without_pages("Ores and minerals"), "Ores and minerals");
    }

    #[test]
    fn ids_read_as_names() {
        assert_eq!(pretty("minecraft:stone_bricks"), "Stone Bricks");
        assert_eq!(pretty("lily_of_the_valley"), "Lily of the Valley");
    }
}
