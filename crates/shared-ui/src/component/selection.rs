//! Shared selection behavior for keyboard-navigated lists.

/// Advances a selected list index. Non-wrapping lists clear when moving above
/// their first row; palette-style lists wrap around.
pub fn selection_step(
    selected: Option<usize>,
    item_count: usize,
    delta: isize,
    wrap: bool,
) -> Option<usize> {
    if item_count == 0 || delta == 0 {
        return None;
    }
    if wrap {
        let current = selected
            .map(|index| index % item_count)
            .unwrap_or(if delta > 0 { item_count - 1 } else { 0 });
        return Some(if delta > 0 {
            (current + 1) % item_count
        } else {
            current.checked_sub(1).unwrap_or(item_count - 1)
        });
    }
    match selected {
        None if delta > 0 => Some(0),
        None => None,
        Some(index) if delta < 0 && index == 0 => None,
        Some(index) if delta < 0 => Some(index - 1),
        Some(index) => Some((index + 1).min(item_count - 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::selection_step;

    #[test]
    fn wrapped_selection_uses_both_ends_and_ignores_empty_lists() {
        assert_eq!(selection_step(Some(0), 3, -1, true), Some(2));
        assert_eq!(selection_step(Some(2), 3, 1, true), Some(0));
        assert_eq!(selection_step(Some(0), 0, -1, true), None);
    }
}
