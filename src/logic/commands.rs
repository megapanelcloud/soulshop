//! The console commands of an item, and which player names may stand in them.

/// Whether a name can go into a console command: 1 to 16 letters, digits and `_`, like a
/// Mojang name. An offline server also lets in names such as `@a`, which a command reads as
/// every player.
fn is_plain_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The command of `line` for one trade. `None`: the line names the player, and the name must
/// not go into a command.
pub fn fill(line: &str, name: &str, uuid: &str, amount: u32) -> Option<String> {
    let named = line.contains("%player%") || line.contains("%player_name%");
    if named && !is_plain_name(name) {
        return None;
    }
    Some(
        line.trim_start_matches('/')
            .replace("%player%", name)
            .replace("%player_name%", name)
            .replace("%uuid%", uuid)
            .replace("%amount%", &amount.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

    #[test]
    fn mojang_names_are_plain() {
        for name in ["a", "Steve", "x_X_42", "abcdefghij123456"] {
            assert!(is_plain_name(name), "{name}");
        }
    }

    #[test]
    fn selectors_spaces_and_signs_are_not_plain() {
        for name in [
            "",
            "@a",
            "@e[type=cow]",
            "a b",
            "Steve;op",
            ".Bedrock",
            "a\nop",
            "Jos\u{e9}",
            "%amount%",
            "abcdefghij1234567",
        ] {
            assert!(!is_plain_name(name), "{name:?}");
        }
    }

    #[test]
    fn placeholders_are_filled_in() {
        assert_eq!(
            fill("/give %player% stone %amount%", "Steve", UUID, 3).as_deref(),
            Some("give Steve stone 3")
        );
        assert_eq!(
            fill("lp user %player_name% info", "Steve", UUID, 1).as_deref(),
            Some("lp user Steve info")
        );
        assert_eq!(
            fill("execute as %uuid% run say hi", "Steve", UUID, 1),
            Some(format!("execute as {UUID} run say hi"))
        );
    }

    #[test]
    fn a_line_that_names_the_player_refuses_an_odd_name() {
        assert_eq!(fill("kill %player%", "@a", UUID, 1), None);
        assert_eq!(fill("kill %player_name%", "@a", UUID, 1), None);
        // Without the name there is nothing it could change.
        assert_eq!(
            fill("xp add %uuid% %amount%", "@a", UUID, 2),
            Some(format!("xp add {UUID} 2"))
        );
    }
}
