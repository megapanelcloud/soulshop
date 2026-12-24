//! The texts of a shipped section in another language, for those its file left as shipped.

use yaml_rust2::{Yaml, YamlLoader};

use super::reader::{Reader, scalar};
use crate::lang::Table;

/// The page counter a title may end with; releases added and removed it.
const COUNTER: &str = " (%page%/%pages%)";

/// What a section's file says about how it looks.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Face {
    title: Option<String>,
    name: Option<String>,
    lore: Vec<String>,
}

impl Face {
    pub fn read(text: &str) -> Face {
        let Some(doc) = YamlLoader::load_from_str(text)
            .ok()
            .and_then(|docs| docs.into_iter().next())
        else {
            return Face::default();
        };
        let field = |map: &Yaml, keys: &[&str]| Reader::field(map, keys).and_then(scalar);
        let lines = |map: &Yaml, keys: &[&str]| match Reader::field(map, keys) {
            Some(Yaml::Array(lines)) => lines.iter().filter_map(scalar).collect(),
            one => one.and_then(scalar).into_iter().collect::<Vec<_>>(),
        };
        let item = &doc["item"];
        let mut lore = lines(item, &["lore"]);
        lore.extend(lines(item, &["displaylore", "display-lore"]));
        Face {
            title: field(&doc, &["title"]),
            name: field(item, &["displayname", "display-name"]),
            lore,
        }
    }
}

/// What a section shows in one language; `None` and empty: what its file says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub title: Option<String>,
    pub name: Option<String>,
    pub lore: Vec<String>,
}

/// The texts of `table` for the section `name`, where `file` still says what `shipped` says.
pub fn said(name: &str, file: &Face, shipped: &Face, table: &Table) -> Said {
    let text = |what: &str| table.get(&format!("section.{name}.{what}"));
    let base = |title: &str| title.strip_suffix(COUNTER).unwrap_or(title).to_owned();
    let title = file
        .title
        .as_deref()
        .filter(|t| shipped.title.as_deref().map(base) == Some(base(t)))
        .and_then(|t| {
            let counter = if t.ends_with(COUNTER) { COUNTER } else { "" };
            Some(format!("{}{counter}", text("title")?))
        });
    Said {
        title,
        name: text("name")
            .filter(|_| file.name == shipped.name && file.name.is_some())
            .cloned(),
        lore: text("lore")
            .filter(|_| file.lore == shipped.lore && !file.lore.is_empty())
            .map(|lore| lore.split('\n').map(str::to_owned).collect())
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Languages;
    use crate::storage;

    #[test]
    fn the_shipped_english_sections_are_the_shipped_files() {
        let languages = Languages::default();
        let english = &languages.tables()[0];
        for (name, section, _) in storage::DEFAULTS {
            let shipped = Face::read(section);
            let said = said(name, &shipped, &shipped, english);
            assert_eq!(said.title, shipped.title, "{name}");
            assert_eq!(said.name, shipped.name, "{name}");
            assert_eq!(said.lore, shipped.lore, "{name}");
        }
    }

    #[test]
    fn only_untouched_texts_are_translated() {
        let languages = Languages::default();
        let german = &languages.tables()[1];
        let shipped = Face::read(storage::shipped_section("blocks").unwrap().1);
        let mut file = Face::read(
            "title: '<dark_gray>Blocks'\nitem:\n  displayname: '<red>Mine'\n  \
             lore:\n    - '<gray>Click to open'\n",
        );
        let german_said = said("Blocks", &file, &shipped, german);
        assert_eq!(german_said.title.as_deref(), Some("<dark_gray>Blöcke"));
        assert_eq!(german_said.name, None);
        assert_eq!(german_said.lore, ["<gray>Klick zum Öffnen"]);
        file.title = Some("<dark_gray>Stones (%page%/%pages%)".to_owned());
        assert_eq!(said("Blocks", &file, &shipped, german).title, None);
    }
}
