//! `/editshop` for sections, and the import of prices.

use std::path::Path;

use soulshale_plugin::{ArgType, Ctx, Error, Invocation, Result};

use super::super::{Node, Reply, arg, change, literal, section, word};
use super::section_name;
use crate::SoulShop;
use crate::logic::amounts::is_name;
use crate::logic::edit::{self, Change};
use crate::storage::shops;

pub fn add_node() -> Node {
    literal("addsection").then(
        word("name").then(
            Node::argument("material", ArgType::Resource("minecraft:item"))
                .executes(add_section)
                .then(Node::argument("title", ArgType::GreedyString).executes(add_section)),
        ),
    )
}

pub fn disable_node() -> Node {
    literal("disablesection").then(section().executes(|this, _, inv| {
        let name = section_name(this, inv)?;
        let done = format!(
            "Section {name} is switched off. Its files are kept; \
             set enable: true in sections/{name}.yml to bring it back."
        );
        change(&this.core, Reply::to(inv), done, move |dir: &Path| {
            let off = Change::Set {
                path: &[],
                key: "enable",
                value: "false",
            };
            shops::rewrite(dir, "sections", &name, &[off])
        })?;
        Ok(1)
    }))
}

pub fn import_node() -> Node {
    literal("import").then(
        section().then(
            Node::argument("file", ArgType::GreedyString).executes(|this, _, inv| {
                let name = section_name(this, inv)?;
                let file = arg(inv, "file")?.to_owned();
                let done = format!("Imported the prices of {file} into {name}.");
                change(&this.core, Reply::to(inv), done, move |dir: &Path| {
                    shops::import(dir, &name, &file)
                })?;
                Ok(1)
            }),
        ),
    )
}

fn add_section(this: &SoulShop, _: &Ctx<'_>, inv: &Invocation<'_>) -> Result<i32> {
    let name = arg(inv, "name")?.to_owned();
    if !is_name(&name) {
        return Err(Error::msg(
            "A section's name has up to 48 letters, digits, _ and -, and is not search or others.",
        ));
    }
    let title = inv.string("title").unwrap_or(&name);
    let material = arg(inv, "material")?;
    let section = format!(
        "enable: true\ntitle: {title}\nitem:\n  material: {material}\n  displayname: {title}\n",
        title = edit::quoted(title),
    );
    let done = format!("Added the section {name}. Fill it with /editshop additem {name} ...");
    change(&this.core, Reply::to(inv), done, move |dir: &Path| {
        shops::create_section(dir, &name, &section)
    })?;
    Ok(1)
}
