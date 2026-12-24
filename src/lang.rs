//! The texts of `lang/`, per language. They stand in for the texts of `config.toml` and of the
//! shipped sections that were left as they are.

use std::collections::HashMap;

use yaml_rust2::{Yaml, YamlLoader};

use crate::config::Problems;

/// The languages the plugin ships; English comes first.
pub const SHIPPED: [(&str, &str); 2] = [
    ("en_us", include_str!("../lang/en_us.json")),
    ("de_de", include_str!("../lang/de_de.json")),
];

/// The texts of one language by their key. A list of lines has `\n` between them.
pub type Table = HashMap<String, String>;

/// Every language: its code and texts, English first.
#[derive(Debug)]
pub struct Languages {
    codes: Vec<Box<str>>,
    tables: Vec<Table>,
}

/// JSON reads as YAML, so no parser of its own is needed.
fn parse(text: &str) -> Result<Table, String> {
    let docs = YamlLoader::load_from_str(text).map_err(|e| e.to_string())?;
    let Some(Yaml::Hash(entries)) = docs.into_iter().next() else {
        return Err("it is no object of keys and texts".to_owned());
    };
    entries
        .into_iter()
        .map(|entry| match entry {
            (Yaml::String(key), Yaml::String(value)) => Ok((key, value)),
            (key, _) => Err(format!("{} is no text", key.as_str().unwrap_or("a key"))),
        })
        .collect()
}

impl Languages {
    /// The shipped texts overlaid with the server's files (language, content). A language
    /// without a text reads the English one. What is wrong with a file goes to `problems`.
    pub fn new(files: &[(String, String)], problems: &mut Problems) -> Languages {
        let mut own: Vec<(String, Table)> = SHIPPED
            .iter()
            .map(|(code, text)| ((*code).to_owned(), parse(text).unwrap_or_default()))
            .collect();
        for (name, text) in files {
            let code = name.to_ascii_lowercase();
            match parse(text) {
                Ok(table) => match own.iter_mut().find(|(c, _)| *c == code) {
                    Some((_, shipped)) => shipped.extend(table),
                    None => own.push((code, table)),
                },
                Err(e) => problems.push(format!("lang/{name}.json is not used: {e}")),
            }
        }
        let english = own.first().map(|(_, t)| t.clone()).unwrap_or_default();
        let (codes, tables) = own
            .into_iter()
            .map(|(code, texts)| {
                let mut table = english.clone();
                table.extend(texts);
                (code.into_boxed_str(), table)
            })
            .unzip();
        Languages { codes, tables }
    }

    pub fn codes(&self) -> &[Box<str>] {
        &self.codes
    }

    /// The texts of each language, English first.
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }
}

impl Default for Languages {
    /// The shipped texts alone.
    fn default() -> Languages {
        Languages::new(&[], &mut Problems::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(table: &Table) -> Vec<&str> {
        let mut keys: Vec<&str> = table.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    #[test]
    fn the_shipped_languages_have_the_same_keys() {
        let english = parse(SHIPPED[0].1).unwrap();
        for (code, text) in SHIPPED {
            assert_eq!(keys(&parse(text).unwrap()), keys(&english), "{code}");
        }
    }

    /// The server reads a package's `lang/` as strict JSON with one text per key.
    #[test]
    fn the_shipped_files_are_json_with_texts() {
        for (code, text) in SHIPPED {
            let lines = text.trim().lines().filter(|l| !l.is_empty());
            for line in lines.filter(|l| !matches!(*l, "{" | "}")) {
                let line = line.trim_end_matches(',');
                assert!(
                    line.starts_with("  \"") && line.ends_with('"'),
                    "{code}: {line}"
                );
            }
        }
    }

    #[test]
    fn a_server_file_changes_single_texts_and_adds_languages() {
        let files = [
            (
                "de_de".to_owned(),
                r#"{"messages.failed": "Nein."}"#.to_owned(),
            ),
            (
                "fr_fr".to_owned(),
                r#"{"messages.failed": "Non."}"#.to_owned(),
            ),
            ("es_es".to_owned(), "{".to_owned()),
        ];
        let mut problems = Problems::new();
        let languages = Languages::new(&files, &mut problems);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let codes: Vec<&str> = languages.codes().iter().map(|c| &**c).collect();
        assert_eq!(codes, ["en_us", "de_de", "fr_fr"]);
        let [english, german, french] = languages.tables() else {
            panic!("three languages");
        };
        assert_eq!(german["messages.failed"], "Nein.");
        assert_eq!(french["messages.failed"], "Non.");
        assert_eq!(french["messages.no-room"], english["messages.no-room"]);
    }
}
