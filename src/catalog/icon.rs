//! Items that are only shown, and their names and lore.

use soulshale_plugin::{ItemStack, Result};

use crate::text::{Template, Values};

/// An item that is only shown. Without placeholders its stack is finished.
#[derive(Debug)]
pub struct Icon {
    stack: ItemStack,
    name: Template,
    lore: Template,
    /// Whether the stack has its texts already.
    fixed: bool,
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

fn write(template: &Template, values: &dyn Values) -> String {
    let mut out = String::new();
    template.write(&mut out, values);
    out
}

impl Icon {
    pub fn new(stack: ItemStack, name: Template, lore: Template) -> Result<Icon> {
        let done = |t: &Template| t.is_empty() || t.fixed().is_some();
        let fixed = done(&name) && done(&lore);
        if fixed {
            set_texts(&stack, name.fixed(), lore.fixed())?;
        }
        Ok(Icon {
            stack,
            name,
            lore,
            fixed,
        })
    }

    pub fn draw(&self, values: &dyn Values) -> Result<Drawn<'_>> {
        if self.fixed {
            return Ok(Drawn::Fixed(&self.stack));
        }
        self.make(values, write(&self.lore, values))
    }

    /// The icon with further lines below its own.
    pub fn draw_with(&self, values: &dyn Values, more: &Template) -> Result<Drawn<'_>> {
        let mut lore = write(&self.lore, values);
        if !lore.is_empty() && !more.is_empty() {
            lore.push(',');
        }
        more.write(&mut lore, values);
        self.make(values, lore)
    }

    fn make(&self, values: &dyn Values, lore: String) -> Result<Drawn<'_>> {
        let name = write(&self.name, values);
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
