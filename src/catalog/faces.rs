//! What differs between the languages of a catalog.

use crate::lang::Table;
use crate::logic::language::PerLanguage;
use crate::shopfile::{self, Look};
use crate::storage;
use crate::text::Template;

/// A section's title and icon in each language.
pub fn translate(
    name: &str,
    file: &str,
    raw: &shopfile::RawSection,
    languages: &[Table],
) -> Vec<(String, Look)> {
    let shipped =
        storage::shipped_section(name).map(|(name, text)| (name, shopfile::Face::read(text)));
    let file = shopfile::Face::read(file);
    languages
        .iter()
        .map(|table| {
            let (mut title, mut look) = (raw.title.clone(), raw.icon.clone());
            let Some((name, shipped)) = &shipped else {
                return (title, look);
            };
            let said = shopfile::said(name, &file, shipped, table);
            if let Some(said) = said.title {
                title = said;
            }
            if let Some(said) = said.name {
                look.shown_name = Some(Template::name(&said));
            }
            if !said.lore.is_empty() {
                look.lore = Template::lore(&said.lore);
            }
            (title, look)
        })
        .collect()
}

/// Values in the order of the languages, English first.
pub fn per_language<T>(values: Vec<T>) -> Option<PerLanguage<T>> {
    let mut values = values.into_iter();
    let english = values.next()?;
    Some(PerLanguage::new(english, values.collect()))
}
