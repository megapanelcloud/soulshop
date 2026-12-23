//! `/sreload`.

use super::{Node, Reply, change, literal};

pub fn reload(name: &str) -> Node {
    literal(name)
        .requires("soulshop.admin.reload")
        .executes(|this, _, inv| {
            change(
                &this.core,
                Reply::to(inv),
                "The shop was reloaded.".into(),
                |_| Ok(()),
            )?;
            Ok(1)
        })
}
