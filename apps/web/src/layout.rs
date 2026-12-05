use super::*;

pub(super) fn restore_web_tabs(vault: &VaultData, items: &[serde_json::Value]) -> Vec<Tab> {
    items
        .iter()
        .filter_map(|item| {
            let mode = item
                .get("mode")
                .and_then(serde_json::Value::as_str)
                .and_then(PaneKind::parse)
                .unwrap_or(PaneKind::EDITOR);
            if !is_web_pane(mode) {
                return None;
            }
            let mut history = item
                .get("history")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.get("file")?.as_str()?.to_owned();
                    let node = vault.lookup(&path).ok()?;
                    if !vault.node(node).is_some_and(|entry| {
                        matches!(
                            &entry.kind,
                            NodeKind::File(meta) if is_web_openable_file(meta.kind)
                        )
                    }) {
                        return None;
                    }
                    let entry_mode = entry
                        .get("mode")
                        .and_then(serde_json::Value::as_str)
                        .and_then(PaneKind::parse)
                        .unwrap_or(mode);
                    if !is_web_pane(entry_mode) {
                        return None;
                    }
                    let offset = entry
                        .get("offset")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0) as usize;
                    Some(tft_app::workspace::HistoryEntry::with_node(
                        node, path, entry_mode, offset,
                    ))
                })
                .collect::<Vec<_>>();
            let mut tab = if history.is_empty() {
                if let Some(path) = item.get("file").and_then(serde_json::Value::as_str) {
                    let node = vault.lookup(path).ok()?;
                    if !vault.node(node).is_some_and(|entry| {
                        matches!(
                            &entry.kind,
                            NodeKind::File(meta) if is_web_openable_file(meta.kind)
                        )
                    }) {
                        return None;
                    }
                    let mut tab = Tab::unloaded(path.to_owned(), mode);
                    tab.node = Some(node);
                    if let Some(entry) = tab.history.last_mut() {
                        entry.node = Some(node);
                    }
                    tab
                } else {
                    Tab::empty(mode)
                }
            } else {
                let history_ix = item
                    .get("historyIx")
                    .and_then(serde_json::Value::as_u64)
                    .map(|ix| ix as usize)
                    .unwrap_or(history.len())
                    .clamp(1, history.len());
                let current = history[history_ix - 1].clone();
                let mut tab = Tab::unloaded(current.path.clone(), current.mode);
                tab.history = std::mem::take(&mut history);
                tab.history_ix = history_ix;
                tab.node = current.node;
                tab.path = Some(current.path);
                tab.mode = current.mode;
                tab
            };
            tab.pinned = item
                .get("pinned")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            tab.view_state = item.get("viewState").cloned();
            Some(tab)
        })
        .collect()
}

/// Tabs the Web host can paint. Terminal and Browser exist only in Desktop;
/// a restored tab that names one is left out rather than translated.
pub(super) fn is_web_pane(mode: PaneKind) -> bool {
    matches!(mode, PaneKind::EDITOR | PaneKind::SEARCH | PaneKind::PDF)
}

pub(super) fn is_web_openable_file(kind: tft_formats::FileKind) -> bool {
    matches!(
        kind,
        tft_formats::FileKind::Markdown
            | tft_formats::FileKind::Pdf
            | tft_formats::FileKind::Image
            | tft_formats::FileKind::Audio
            | tft_formats::FileKind::Video
    )
}

pub(super) fn web_tab_value(tab: &Tab, active_offset: Option<usize>) -> serde_json::Value {
    let active_history = tab.history_ix.checked_sub(1);
    serde_json::json!({
        "file": tab.path,
        "mode": tab.mode.as_str(),
        "pinned": tab.pinned,
        "viewState": tab.view_state,
        "historyIx": tab.history_ix,
        "history": tab.history.iter().enumerate().map(|(index, entry)| serde_json::json!({
            "file": entry.path,
            "mode": entry.mode.as_str(),
            "offset": if Some(index) == active_history { active_offset.unwrap_or(entry.offset) } else { entry.offset },
        })).collect::<Vec<_>>(),
    })
}

pub(super) fn parse_web_layout(value: &serde_json::Value) -> Option<Layout> {
    if let Some(id) = value.get("group").and_then(serde_json::Value::as_u64) {
        return Some(Layout::Group(id));
    }
    let direction = SplitDirection::parse(value.get("direction").and_then(|v| v.as_str()));
    let children = value
        .get("children")
        .and_then(serde_json::Value::as_array)?
        .iter()
        .map(parse_web_layout)
        .collect::<Option<Vec<_>>>()?;
    match children.len() {
        0 => None,
        1 => children.into_iter().next(),
        _ => {
            let mut node = serde_json::Map::from_iter([
                ("id".to_owned(), serde_json::json!(0)),
                ("type".to_owned(), serde_json::json!("split")),
            ]);
            if let Some(dimensions) = value.get("dimensions") {
                node.insert("dimensions".to_owned(), dimensions.clone());
            }
            Some(Layout::split_with_node(direction, children, node))
        }
    }
}

pub(super) fn layout_group_ids(layout: &Layout) -> Vec<u64> {
    let mut ids = Vec::new();
    layout.groups(&mut ids);
    ids
}

pub(super) fn layout_matches_group_ids(layout: &Layout, expected: &[u64]) -> bool {
    let mut actual = layout_group_ids(layout);
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    actual == expected && actual.windows(2).all(|pair| pair[0] != pair[1])
}

pub(super) fn web_layout_value(layout: &Layout) -> serde_json::Value {
    match layout {
        Layout::Group(id) => serde_json::json!({ "group": id }),
        Layout::Split {
            direction,
            children,
            node,
        } => serde_json::json!({
            "direction": direction.as_str(),
            "dimensions": node.get("dimensions"),
            "children": children.iter().map(web_layout_value).collect::<Vec<_>>(),
        }),
    }
}

pub(super) fn vault_resolver(vault: &VaultData) -> LinkResolver {
    LinkResolver::new(vault.files().iter().map(|file| file.path.clone()))
}
