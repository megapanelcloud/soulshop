//! Items that are only shown, and their names and lore.

use soulshale_plugin::{ItemStack, Result};

use crate::text::{Template, Values};

/// An item that is only shown. Without placeholders its stack is finished.
#[derive(Debug)]
pub struct Icon {
    stack: ItemStack,
    /// Name and lore, when they have placeholders.
    texts: Option<Box<(Template, Template)>>,
}

/// A stack to show, borrowed from the catalog or made for this screen.
#[derive(Debug)]
pub enum Drawn<'a> {
    Fixed(&'a ItemStack),
    Made(ItemStack),
}

impl Drawn<'_> {
    pub fn handle(&self) -> soulshale_plugin::abi::ItemStack {
        match self {
            Drawn::Fixed(stack) => stack.handle(),
            Drawn::Made(stack) => stack.handle(),
        }
    }
}

impl Icon {
    pub fn new(stack: ItemStack, name: Template, lore: Template) -> Result<Icon> {
        let fixed = |t: &Template| t.is_empty() || t.fixed().is_some();
        if fixed(&name) && fixed(&lore) {
            set_texts(&stack, name.fixed(), lore.fixed())?;
            return Ok(Icon { stack, texts: None });
        }
        Ok(Icon {
            stack,
            texts: Some(Box::new((name, lore))),
        })
    }

    pub fn draw(&self, values: &dyn Values) -> Result<Drawn<'_>> {
        let Some((name, lore)) = self.texts.as_deref() else {
            return Ok(Drawn::Fixed(&self.stack));
        };
        let write = |t: &Template| {
            let mut out = String::new();
            t.write(&mut out, values);
            out
        };
        let (name, lore) = (write(name), write(lore));
        let stack = self.stack.try_clone()?;
        set_texts(&stack, some(&name), some(&lore))?;
        Ok(Drawn::Made(stack))
    }
}

fn some(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Sets a name and lore lines given as JSON.
pub fn set_texts(stack: &ItemStack, name: Option<&str>, lore: Option<&str>) -> Result<()> {
    if let Some(name) = name {
        stack.set_component("minecraft:custom_name", name)?;
    }
    if let Some(lore) = lore {
        stack.set_component("minecraft:lore", &format!("[{lore}]"))?;
    }
    Ok(())
}
