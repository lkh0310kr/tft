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
    Rename,
    Delete,
    Escape,
    Tab,
}

/// What a tree key asks the host to do. Both hosts share this mapping; they
/// differ only in the effects behind each intent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeIntent {
    MoveVertical { down: bool, extend: bool },
    MoveHorizontal { right: bool },
    Rename,
    Open,
    ToggleFolder,
    Delete,
    Leave,
}

pub fn intent(key: TreeKey, secondary: bool) -> TreeIntent {
    match key {
        TreeKey::Up => TreeIntent::MoveVertical {
            down: false,
            extend: false,
        },
        TreeKey::Down => TreeIntent::MoveVertical {
            down: true,
            extend: false,
        },
        TreeKey::SelectUp => TreeIntent::MoveVertical {
            down: false,
            extend: true,
        },
        TreeKey::SelectDown => TreeIntent::MoveVertical {
            down: true,
            extend: true,
        },
        TreeKey::Left => TreeIntent::MoveHorizontal { right: false },
        TreeKey::Right => TreeIntent::MoveHorizontal { right: true },
        TreeKey::Enter if secondary => TreeIntent::Open,
        TreeKey::Enter | TreeKey::Rename => TreeIntent::Rename,
        TreeKey::Space => TreeIntent::ToggleFolder,
        TreeKey::Delete => TreeIntent::Delete,
        TreeKey::Escape | TreeKey::Tab => TreeIntent::Leave,
    }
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
        "f2" => TreeKey::Rename,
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
    fn enter_renames_and_mod_enter_opens_on_both_hosts() {
        assert_eq!(intent(TreeKey::Enter, false), TreeIntent::Rename);
        assert_eq!(intent(TreeKey::Enter, true), TreeIntent::Open);
        assert_eq!(intent(TreeKey::Rename, false), TreeIntent::Rename);
        assert_eq!(intent(TreeKey::Space, false), TreeIntent::ToggleFolder);
        assert_eq!(parse("f2"), Some(TreeKey::Rename));
    }

    #[test]
    fn the_tree_keys_cover_movement_selection_and_activation() {
        assert_eq!(parse("shift-down"), Some(TreeKey::SelectDown));
        assert_eq!(parse("enter"), Some(TreeKey::Enter));
        assert_eq!(parse("a"), None);
    }
}
