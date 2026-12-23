//! A section and its pages.

use yaml_rust2::{Yaml, YamlLoader};

use super::reader::{Reader, scalar};
use super::{Names, RawItem, RawPage, RawSection};
use crate::config::{Money, Problems};
use crate::text::Template;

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
    // Its prices are meant for that currency: in another one they would be wrong.
    let money = match r.text(&doc, &["economy"]).map(|m| m.parse::<Money>()) {
        None => None,
        Some(Ok(money)) => Some(money),
        Some(Err(e)) => {
            r.problem(format_args!("{e}; the section is left out"));
            return None;
        }
    };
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
