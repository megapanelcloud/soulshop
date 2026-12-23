//! The writes of `/editshop`: each change keeps the rest of a file as its author wrote it.

use std::path::Path;

use soulshale_plugin::{Error, ErrorCode, Result};

use super::{read_text, write};
use crate::logic::edit::{self, Change};

/// Applies changes to a file of a section and writes it when all of them work.
pub fn rewrite(dir: &Path, kind: &str, name: &str, changes: &[Change<'_>]) -> Result<()> {
    let path = dir.join(kind).join(format!("{name}.yml"));
    let fail = |e: String| Error::msg(format!("{kind}/{name}.yml: {e}"));
    let mut text = read_text(&path).map_err(|e| fail(e.to_string()))?;
    for change in changes {
        text = edit::apply(&text, change).map_err(fail)?;
    }
    write(&path, &text).map_err(|e| fail(e.to_string()))
}

/// Adds items to the last page of a section, or to new pages when that one is full.
pub fn add_items(dir: &Path, name: &str, blocks: &[String]) -> Result<()> {
    let path = dir.join("shops").join(format!("{name}.yml"));
    let fail = |e: String| Error::msg(format!("shops/{name}.yml: {e}"));
    let mut text = read_text(&path).map_err(|e| fail(e.to_string()))?;
    let mut pages = edit::keys(&text, &["pages"]).map_err(fail)?;
    for block in blocks {
        let last = pages.last().cloned().unwrap_or_default();
        let items = edit::keys(&text, &["pages", &last, "items"]).map_err(fail)?;
        let rows = edit::number(&text, &["pages", &last], "gui-rows").unwrap_or(6);
        let room = usize::try_from(rows.clamp(2, 6) - 1).unwrap_or(5) * 9;
        if items.len() < room {
            let key = edit::next_number(&items).to_string();
            let add = Change::Add {
                path: &["pages", &last, "items"],
                key: &key,
                block,
            };
            text = edit::apply(&text, &add).map_err(fail)?;
            continue;
        }
        let mut n = pages.len() + 1;
        while pages.contains(&format!("page{n}")) {
            n += 1;
        }
        let page = format!("page{n}");
        let lines: Vec<String> = block.lines().map(|l| format!("    {l}")).collect();
        let add = Change::Add {
            path: &["pages"],
            key: &page,
            block: &format!("gui-rows: 6\nitems:\n  1:\n{}", lines.join("\n")),
        };
        text = edit::apply(&text, &add).map_err(fail)?;
        pages.push(page);
    }
    write(&path, &text).map_err(|e| fail(e.to_string()))
}

/// Whether a folder has a file of this section, however its letters are written.
fn taken(dir: &Path, name: &str) -> bool {
    let file = format!("{name}.yml");
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().eq_ignore_ascii_case(&file))
    })
}

/// Writes the two files of a new, empty section.
pub fn create_section(dir: &Path, name: &str, section: &str) -> Result<()> {
    for kind in ["sections", "shops"] {
        if taken(&dir.join(kind), name) {
            return Err(Error::msg(format!("{kind}/{name}.yml exists already.")));
        }
    }
    let new = |kind: &str, text: &str| {
        write(&dir.join(kind).join(format!("{name}.yml")), text)
            .map_err(|e| Error::msg(format!("{kind}/{name}.yml: {e}")))
    };
    new(
        "shops",
        "pages:\n  page1:\n    gui-rows: 6\n    items: {}\n",
    )?;
    new("sections", section)
}

/// Adds every item of an Essentials `worth.yml` in the plugin's folder, to be sold only.
pub fn import(dir: &Path, name: &str, file: &str) -> Result<()> {
    let plain = Path::new(file).file_name().and_then(|f| f.to_str()) == Some(file);
    if !plain || !(file.ends_with(".yml") || file.ends_with(".yaml")) {
        return Err(Error::msg(
            "Put the .yml file into the plugin's folder and give its name only.",
        ));
    }
    let text = read_text(&dir.join(file))
        .map_err(|e| Error::new(ErrorCode::NotFound, format!("{file}: {e}")))?;
    let known = soulshale_plugin::registry_entries("minecraft:item")?;
    let blocks: Vec<String> = edit::worth(&text, &known)
        .map_err(|e| Error::msg(format!("{file}: {e}")))?
        .into_iter()
        .map(|(item, price)| format!("material: {item}\nsell: {price}"))
        .collect();
    if blocks.is_empty() {
        return Err(Error::msg(format!("{file} has no prices of known items.")));
    }
    add_items(dir, name, &blocks)
}
