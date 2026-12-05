//! The Files tree's key vocabulary, shared by hosts that translate raw
//! keystrokes into tree movement rather than registering an action per key.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKey {
    Up,
    Down,
    SelectUp,
    SelectDown,
    Left,
    Right,
    Enter,
    Space,
    Delete,
    Escape,
    Tab,
}

pub fn parse(key: &str) -> Option<TreeKey> {
    Some(match key {
        "up" => TreeKey::Up,
        "down" => TreeKey::Down,
        "shift-up" => TreeKey::SelectUp,
        "shift-down" => TreeKey::SelectDown,
        "left" => TreeKey::Left,
        "right" => TreeKey::Right,
        "enter" => TreeKey::Enter,
        "space" => TreeKey::Space,
        // macOS fn+Backspace (Forward Delete) arrives as `delete`.
        "delete" => TreeKey::Delete,
        "escape" => TreeKey::Escape,
        "tab" => TreeKey::Tab,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tree_keys_cover_movement_selection_and_activation() {
        assert_eq!(parse("shift-down"), Some(TreeKey::SelectDown));
        assert_eq!(parse("enter"), Some(TreeKey::Enter));
        assert_eq!(parse("a"), None);
    }
}
