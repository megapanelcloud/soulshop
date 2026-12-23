//! Changes to shop files that keep everything else as its author wrote it, comments included.
//! A change works on lines, and its result must read as the same file with just that change;
//! a layout this cannot handle is refused, never damaged.

use yaml_rust2::yaml::Hash;
use yaml_rust2::{Yaml, YamlLoader};

type Result<T> = std::result::Result<T, String>;

const BY_HAND: &str = "this file's layout cannot be changed from here, please edit it by hand";

/// One change of a file.
#[derive(Clone, Debug)]
pub enum Change<'a> {
    /// Sets the text of `key` below `path`, or adds it. The value is YAML on one line.
    Set {
        path: &'a [&'a str],
        key: &'a str,
        value: &'a str,
    },
    /// Adds `key` below `path` with a block of lines, indented as if they stood alone.
    Add {
        path: &'a [&'a str],
        key: &'a str,
        block: &'a str,
    },
    /// Removes what is at `path`.
    Remove { path: &'a [&'a str] },
}

/// The lines of a mapping's entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    /// Its first line and the one after its last.
    first: usize,
    end: usize,
    indent: usize,
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn is_blank(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('#')
}

/// The key of a line `key: ...` and what follows the colon.
fn split_key(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start();
    for quote in ['"', '\''] {
        if let Some(rest) = line.strip_prefix(quote) {
            let (key, rest) = rest.split_once(quote)?;
            return Some((key.to_owned(), rest.trim_start().strip_prefix(':')?));
        }
    }
    let at = line.match_indices(':').map(|(i, _)| i).find(|&i| {
        line.get(i + 1..)
            .is_some_and(|r| r.is_empty() || r.starts_with(' '))
    })?;
    Some((line.get(..at)?.trim_end().to_owned(), line.get(at + 1..)?))
}

/// The entries of the mapping whose lines are `from..to`.
fn entries(lines: &[String], from: usize, to: usize) -> Vec<(String, Entry)> {
    let mut out: Vec<(String, Entry)> = Vec::new();
    let mut level = None;
    let mut last = from;
    for (i, line) in lines.iter().enumerate().take(to).skip(from) {
        if is_blank(line) {
            continue;
        }
        let depth = indent(line);
        let level = *level.get_or_insert(depth);
        if depth == level
            && !line.trim_start().starts_with("- ")
            && let Some((key, _)) = split_key(line)
        {
            if let Some((_, entry)) = out.last_mut() {
                entry.end = last;
            }
            out.push((
                key,
                Entry {
                    first: i,
                    end: to,
                    indent: depth,
                },
            ));
        }
        last = i + 1;
    }
    if let Some((_, entry)) = out.last_mut() {
        entry.end = last;
    }
    out
}

fn find(lines: &[String], path: &[&str]) -> Option<Entry> {
    let (mut from, mut to) = (0, lines.len());
    let mut found = None;
    for key in path {
        let (_, entry) = entries(lines, from, to)
            .into_iter()
            .find(|(k, _)| k == key)?;
        (from, to) = (entry.first + 1, entry.end);
        found = Some(entry);
    }
    found
}

fn parse(text: &str) -> Result<Yaml> {
    let docs = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    match docs.into_iter().next() {
        Some(doc @ Yaml::Hash(_)) => Ok(doc),
        _ => Err("the file is empty".into()),
    }
}

/// A key as YAML reads it, `1` being a number.
fn yaml(text: &str) -> Yaml {
    Yaml::from_str(text)
}

fn walk<'y>(doc: &'y mut Yaml, path: &[&str]) -> Option<&'y mut Hash> {
    let mut node = doc;
    for key in path {
        let Yaml::Hash(map) = node else { return None };
        node = map.get_mut(&yaml(key))?;
    }
    if matches!(node, Yaml::Null) {
        *node = Yaml::Hash(Hash::new());
    }
    match node {
        Yaml::Hash(map) => Some(map),
        _ => None,
    }
}

/// The text of the file with the change.
pub fn apply(text: &str, change: &Change<'_>) -> Result<String> {
    let mut wanted = parse(text)?;
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    match *change {
        Change::Set { path, key, value } => {
            let new = parse(&format!("{key}: {value}"))?[key].clone();
            let map = walk(&mut wanted, path).ok_or(BY_HAND)?;
            // An entry that is there keeps its place; inserting it again would move it.
            match map.get_mut(&yaml(key)) {
                Some(old) => *old = new,
                None => drop(map.insert(yaml(key), new)),
            }
            let full: Vec<&str> = path.iter().copied().chain([key]).collect();
            match find(&lines, &full) {
                Some(entry) if entry.end == entry.first + 1 => {
                    let line = lines.get_mut(entry.first).ok_or(BY_HAND)?;
                    let (_, old) = split_key(line).ok_or(BY_HAND)?;
                    let comment = old.find(" #").and_then(|at| {
                        let start = old.get(..at)?.trim_end().len();
                        old.get(start..)
                    });
                    let comment = comment.unwrap_or("");
                    let start = line.len() - old.len();
                    let new = format!("{} {value}{comment}", line.get(..start).unwrap_or_default());
                    *line = new;
                }
                Some(_) => return Err(BY_HAND.into()),
                None => insert(&mut lines, path, &[format!("{key}: {value}")])?,
            }
        }
        Change::Add { path, key, block } => {
            let new = parse(block)?;
            let map = walk(&mut wanted, path).ok_or(BY_HAND)?;
            if map.insert(yaml(key), new).is_some() {
                return Err(format!("there is a {key} already"));
            }
            let mut added = vec![format!("{key}:")];
            added.extend(block.lines().map(|l| format!("  {l}")));
            insert(&mut lines, path, &added)?;
        }
        Change::Remove { path } => {
            let (key, parent) = path.split_last().ok_or(BY_HAND)?;
            let map = walk(&mut wanted, parent).ok_or(BY_HAND)?;
            map.remove(&yaml(key))
                .ok_or_else(|| format!("there is no {}", path.join(".")))?;
            let empty = map.is_empty();
            let entry = find(&lines, path).ok_or(BY_HAND)?;
            lines.drain(entry.first..entry.end);
            if empty {
                // `items:` without entries would read as nothing at all.
                let parent = find(&lines, parent).ok_or(BY_HAND)?;
                let line = lines.get_mut(parent.first).ok_or(BY_HAND)?;
                line.truncate(line.trim_end().len());
                line.push_str(" {}");
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    match parse(&out) {
        Ok(got) if got == wanted => Ok(out),
        _ => Err(BY_HAND.into()),
    }
}

/// Adds lines at the end of the mapping at `path`.
fn insert(lines: &mut Vec<String>, path: &[&str], added: &[String]) -> Result<()> {
    let (at, depth) = if path.is_empty() {
        (lines.len(), 0)
    } else {
        let parent = find(lines, path).ok_or(BY_HAND)?;
        let below = entries(lines, parent.first + 1, parent.end);
        if below.is_empty() {
            // `items: {}` or `items:`; anything else in there is not ours to change.
            let line = lines.get_mut(parent.first).ok_or(BY_HAND)?;
            let (_, value) = split_key(line).ok_or(BY_HAND)?;
            if !matches!(value.trim(), "" | "{}") {
                return Err(BY_HAND.into());
            }
            let end = line.len() - value.len();
            line.truncate(end);
        }
        let depth = below.first().map_or(parent.indent + 2, |(_, e)| e.indent);
        (parent.end, depth)
    };
    let pad = " ".repeat(depth);
    let added: Vec<String> = added.iter().map(|l| format!("{pad}{l}")).collect();
    lines.splice(at..at, added);
    Ok(())
}

/// The keys of the mapping at `path`, in order.
pub fn keys(text: &str, path: &[&str]) -> Result<Vec<String>> {
    let mut doc = parse(text)?;
    let map = walk(&mut doc, path).ok_or_else(|| format!("there is no {}", path.join(".")))?;
    Ok(map
        .keys()
        .filter_map(|k| match k {
            Yaml::String(s) => Some(s.clone()),
            Yaml::Integer(n) => Some(n.to_string()),
            _ => None,
        })
        .collect())
}

/// A whole number at `path`.
pub fn number(text: &str, path: &[&str], key: &str) -> Option<i64> {
    let mut doc = parse(text).ok()?;
    walk(&mut doc, path)?.get(&yaml(key))?.as_i64()
}

/// The prices of an Essentials `worth.yml`: `worth: {stone: 2.0, logoak: 2.0}`. Essentials
/// writes ids without `_`, so items are matched without it.
pub fn worth(text: &str, known: &[String]) -> Result<Vec<(String, f64)>> {
    let doc = parse(text)?;
    let prices = doc["worth"].as_hash().ok_or("worth is missing")?;
    let plain = |id: &str| id.replace(['_', '-'], "").to_ascii_lowercase();
    let mut out = Vec::new();
    for (name, price) in prices {
        // Old files have a price per data value, `log: {'0': 2.0}`; those ids are gone.
        let price = match price {
            Yaml::Integer(n) => n.to_string().parse().ok(),
            Yaml::Real(r) | Yaml::String(r) => r.parse::<f64>().ok(),
            _ => None,
        };
        let (Some(name), Some(price)) = (name.as_str(), price) else {
            continue;
        };
        let id = known
            .iter()
            .filter_map(|id| id.strip_prefix("minecraft:"))
            .find(|id| plain(id) == plain(name));
        if let Some(id) = id
            && price > 0.0
            && price.is_finite()
        {
            out.push((id.to_owned(), price));
        }
    }
    Ok(out)
}

/// The next free number for an entry called by numbers.
pub fn next_number(keys: &[String]) -> u32 {
    keys.iter()
        .filter_map(|k| k.parse::<u32>().ok())
        .max()
        .map_or(1, |n| n.saturating_add(1))
}

/// A text as a YAML scalar on one line.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''").replace(['\n', '\r'], " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\
# My blocks
pages:
  page1:
    gui-rows: 6 # all of them
    items:
      # cheap
      1:
        material: STONE
        buy: 1.5   # a bargain
        lore:
        - 'one: two'
        - three

      # dear
      '2':
        material: DIAMOND_BLOCK
        buy: 900
  page2:
    items: {}
";

    #[test]
    fn a_price_changes_and_its_comment_stays() {
        let path = &["pages", "page1", "items", "1"];
        let set = |key, value| apply(FILE, &Change::Set { path, key, value }).unwrap();
        assert_eq!(set("buy", "2"), FILE.replace("buy: 1.5   #", "buy: 2   #"));
        let sell = set("sell", "0.5");
        assert_eq!(
            sell,
            FILE.replace("        - three\n", "        - three\n        sell: 0.5\n")
        );
    }

    #[test]
    fn items_are_added_and_removed() {
        let block = "material: DIRT\nbuy: 1";
        let add = |page, key| {
            let path = &["pages", page, "items"];
            apply(FILE, &Change::Add { path, key, block })
        };
        assert_eq!(
            add("page1", "3").unwrap(),
            FILE.replace(
                "        buy: 900\n",
                "        buy: 900\n      3:\n        material: DIRT\n        buy: 1\n"
            )
        );
        let one = add("page2", "1").unwrap();
        assert!(one.ends_with("    items:\n      1:\n        material: DIRT\n        buy: 1\n"));
        assert!(add("page1", "1").is_err() && add("page9", "1").is_err());

        let gone = apply(
            &one,
            &Change::Remove {
                path: &["pages", "page2", "items", "1"],
            },
        );
        assert_eq!(gone.unwrap(), FILE);
        let path = &["pages", "page1", "items", "1"];
        let gone = apply(FILE, &Change::Remove { path }).unwrap();
        assert!(!gone.contains("STONE") && !gone.contains("three"));
        assert!(gone.contains("# dear") && gone.contains("DIAMOND_BLOCK"));
    }

    #[test]
    fn a_layout_it_does_not_know_is_refused() {
        for file in [
            "pages: {page1: {items: {1: {material: STONE, buy: 1}}}}\n",
            "pages:\n  page1:\n    items: {1: {material: STONE, buy: 1}}\n",
            "pages:\n  page1: &a\n    items:\n      1: {material: STONE,\n        buy: 1}\n",
        ] {
            let change = Change::Set {
                path: &["pages", "page1", "items", "1"],
                key: "buy",
                value: "2",
            };
            assert!(apply(file, &change).is_err(), "{file}");
        }
    }

    #[test]
    fn values_cannot_add_lines_of_their_own() {
        let path = &["pages", "page1", "items", "1"];
        let value = quoted("it's\n  evil: true");
        let out = apply(
            FILE,
            &Change::Set {
                path,
                key: "name",
                value: &value,
            },
        )
        .unwrap();
        assert!(out.contains("name: 'it''s   evil: true'\n"));
        let change = Change::Set {
            path,
            key: "buy",
            value: "1\nsell: 9",
        };
        assert!(apply(FILE, &change).is_err());
    }

    #[test]
    fn essentials_prices_are_read() {
        let known = ["minecraft:oak_log", "minecraft:stone"].map(str::to_owned);
        let text =
            "worth:\n  oaklog: 2.5\n  stone: 1\n  gone: 3\n  wool:\n    '0': 1\n  dirt: -1\n";
        let got = worth(text, &known).unwrap();
        assert_eq!(got, [("oak_log".into(), 2.5), ("stone".into(), 1.0)]);
        assert!(worth("a: 1", &known).is_err());
    }

    #[test]
    fn keys_are_listed() {
        let keys = keys(FILE, &["pages", "page1", "items"]).unwrap();
        assert_eq!(keys, ["1", "2"]);
        assert_eq!(next_number(&keys), 3);
        assert_eq!(next_number(&[]), 1);
    }
}
