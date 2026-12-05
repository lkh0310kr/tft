//! Decisions shared by the file operations Desktop and Web run against
//! different backends. The host still performs the write and its effects.

/// What a rename or move does about links that point at the old path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkUpdateDecision {
    /// Rewrite without asking.
    Update,
    /// Leave the links alone.
    Skip,
    /// Ask with these counts.
    Ask { files: usize, links: usize },
}

pub fn link_update_decision(
    update_automatically: bool,
    files: usize,
    links: usize,
) -> LinkUpdateDecision {
    if links == 0 {
        LinkUpdateDecision::Skip
    } else if update_automatically {
        LinkUpdateDecision::Update
    } else {
        LinkUpdateDecision::Ask { files, links }
    }
}

/// The path change a duplicate makes and whether the copy is the thing to
/// show next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicatePlan {
    pub from: String,
    pub to: String,
    pub open_copy: bool,
}

pub fn duplicate_plan(from: &str, to: String, is_folder: bool) -> DuplicatePlan {
    DuplicatePlan {
        from: from.to_owned(),
        to,
        open_copy: !is_folder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_links_skips_even_when_automatic_is_on() {
        assert_eq!(link_update_decision(true, 0, 0), LinkUpdateDecision::Skip);
        assert_eq!(link_update_decision(false, 0, 0), LinkUpdateDecision::Skip);
    }

    #[test]
    fn automatic_updates_and_otherwise_asks() {
        assert_eq!(link_update_decision(true, 2, 3), LinkUpdateDecision::Update);
        assert_eq!(
            link_update_decision(false, 2, 3),
            LinkUpdateDecision::Ask { files: 2, links: 3 }
        );
    }

    #[test]
    fn a_file_copy_opens_but_a_folder_copy_does_not() {
        let file = duplicate_plan("A.md", "A 1.md".into(), false);
        assert!(file.open_copy);
        let folder = duplicate_plan("A", "A 1".into(), true);
        assert!(!folder.open_copy);
    }
}
