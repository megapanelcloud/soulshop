//! A section and its pages.

use super::Icon;
use crate::currency::Currency;
use crate::logic::language::PerLanguage;
use crate::text::Template;

#[derive(Debug)]
pub struct Page {
    pub title: Option<Template>,
    pub rows: u8,
    /// Its items in [`Catalog::items`].
    pub first: u32,
    pub len: u32,
}

#[derive(Debug)]
pub struct Section {
    pub name: Box<str>,
    /// The permission to open it.
    pub node: Box<str>,
    /// How it looks, per language.
    pub faces: PerLanguage<Face>,
    /// Its place in the main menu; `None`: hidden.
    pub slot: Option<u8>,
    pub currency: Currency,
    pub fill: Option<Icon>,
    /// Its pages in [`Catalog::pages`] and items in [`Catalog::items`].
    pub first_page: u16,
    pub pages: u16,
    pub first: u32,
    pub len: u32,
}

/// What a section shows of itself.
#[derive(Debug)]
pub struct Face {
    /// Its name for placeholders and messages, without colours.
    pub plain_title: Box<str>,
    pub title: Template,
    pub icon: Icon,
}
