use super::*;

impl WebWorkspace {
    pub(super) fn publish_web_debug(&self, cx: &App) {
        use wasm_bindgen::JsValue;
        let active = self.model.active().and_then(|group| group.active());
        let node = active.and_then(|tab| tab.node);
        let node_ix = node.map_or(-1, |node| node.0 as i32);
        let vault_text = node
            .and_then(|node| self.vault.text(node))
            .map_or(0, |text| text.len());
        let editor_text = self.active_editor().read(cx).text().len();
        let mode = active.map_or("none", |tab| match tab.mode {
            ViewMode::Reading => "reading",
            ViewMode::LivePreview => "live-preview",
            ViewMode::Source => "source",
            ViewMode::Graph => "graph",
            ViewMode::Search => "search",
            ViewMode::Terminal => "terminal",
            ViewMode::Browser => "browser",
        });
        let state = js_sys::Object::new();
        let tree_paths = js_sys::Array::new();
        for row in self.tree.rows() {
            tree_paths.push(&JsValue::from_str(&row.path));
        }
        for (key, value) in [
            (
                "activePath",
                JsValue::from_str(active.and_then(|tab| tab.path.as_deref()).unwrap_or("")),
            ),
            ("activeNode", JsValue::from_f64(node_ix as f64)),
            ("mode", JsValue::from_str(mode)),
            ("vaultText", JsValue::from_f64(vault_text as f64)),
            ("editorText", JsValue::from_f64(editor_text as f64)),
            (
                "tableWidgets",
                JsValue::from_f64(self.active_editor().read(cx).table_widget_count() as f64),
            ),
            (
                "activeLoaded",
                JsValue::from_bool(node.is_some_and(|node| self.loaded_texts.contains(&node))),
            ),
            (
                "requestedText",
                JsValue::from_f64(self.requested_text.len() as f64),
            ),
            (
                "loadingFolders",
                JsValue::from_f64(self.loading_folders.len() as f64),
            ),
            (
                "treeRows",
                JsValue::from_f64(self.tree.rows().count() as f64),
            ),
            ("treePaths", tree_paths.into()),
            (
                "folders",
                JsValue::from_f64(self.vault.folders().len() as f64),
            ),
            ("files", JsValue::from_f64(self.vault.files().len() as f64)),
            ("groups", JsValue::from_f64(self.model.groups.len() as f64)),
            ("dockVisible", JsValue::from_bool(self.model.sidebar.visible)),
            (
                "lastAction",
                JsValue::from_str(self.last_web_action.as_str()),
            ),
            ("narrowDock", JsValue::from_bool(self.narrow_sidebar_open)),
            (
                "tabDropZone",
                JsValue::from_f64(self.tab_drop_zone.map_or(-1.0, |(group, zone)| {
                    group as f64 + zone as i32 as f64 / 10.0
                })),
            ),
        ] {
            let _ = js_sys::Reflect::set(&state, &JsValue::from_str(key), &value);
        }
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__tftWebDebug"),
            &state,
        );
    }

    pub(super) fn publish_test_state(&self) {
        #[cfg(all(feature = "browser-test", target_arch = "wasm32"))]
        {
            use wasm_bindgen::JsValue;
            let state = js_sys::Object::new();
            let tabs = js_sys::Array::new();
            let search_results = js_sys::Array::new();
            let visible_paths = js_sys::Array::new();
            for row in self.tree.rows() {
                visible_paths.push(&JsValue::from_str(&row.path));
            }
            for hit in &self.search_hits {
                search_results.push(&JsValue::from_str(&hit.path));
            }
            if let Some(group) = self.model.active() {
                for tab in &group.tabs {
                    tabs.push(&JsValue::from_str(tab.path.as_deref().unwrap_or("")));
                }
            }
            let active = self.model.active().and_then(|group| group.active());
            let path = active.and_then(|tab| tab.path.as_deref()).unwrap_or("");
            let node = active
                .and_then(|tab| tab.node)
                .map_or(-1, |node| node.0 as i32);
            let mode = active.map_or("source", |tab| match tab.mode {
                ViewMode::Reading => "reading",
                ViewMode::LivePreview => "live-preview",
                ViewMode::Source => "source",
                ViewMode::Graph => "graph",
                ViewMode::Search => "search",
                ViewMode::Terminal => "terminal",
                ViewMode::Browser => "browser",
            });
            let left_tab = match self.model.sidebar.tab {
                SidebarTab::Files => "files",
                SidebarTab::Search => "search",
            };
            let last_link = self.last_link_event.clone();
            let vault_text = active
                .and_then(|tab| tab.node)
                .map_or_else(String::new, |node| document_text(&self.vault, node));
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("activePath"),
                &JsValue::from_str(path),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("activeNode"),
                &JsValue::from_f64(node as f64),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("vaultText"),
                &JsValue::from_str(&vault_text),
            );
            let _ = js_sys::Reflect::set(&state, &JsValue::from_str("tabs"), &tabs);
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("leftTab"),
                &JsValue::from_str(left_tab),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("leftVisible"),
                &JsValue::from_bool(self.model.sidebar.visible),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("sortOrder"),
                &JsValue::from_str(self.tree.sort().as_str()),
            );
            let _ =
                js_sys::Reflect::set(&state, &JsValue::from_str("visiblePaths"), &visible_paths);
            let _ =
                js_sys::Reflect::set(&state, &JsValue::from_str("searchResults"), &search_results);
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("selectedSearchHit"),
                &self
                    .selected_search_hit
                    .map(|index| JsValue::from_f64(index as f64))
                    .unwrap_or(JsValue::NULL),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("activeMode"),
                &JsValue::from_str(mode),
            );
            let _ = js_sys::Reflect::set(
                &state,
                &JsValue::from_str("lastLinkEvent"),
                &JsValue::from_str(&last_link),
            );
            let _ = js_sys::Reflect::set(
                &js_sys::global(),
                &JsValue::from_str("__tftWorkspaceState"),
                &state,
            );
        }
    }
}

impl WebWorkspace {
    pub(super) fn emit_workspace_state(&self, cx: &mut Context<Self>) {
        let Some(group) = self.model.active() else {
            return;
        };
        let editor_offsets = self
            .model
            .groups
            .iter()
            .filter_map(|group| {
                let tab = group.active()?;
                Some((group.id, self.document_view_offset(group.id, tab.mode, cx)))
            })
            .collect::<HashMap<_, _>>();
        let tabs_value = |group: &TabGroup| {
            group
                .tabs
                .iter()
                .enumerate()
                .map(|(index, tab)| {
                    let offset = (index == group.active_tab)
                        .then(|| editor_offsets.get(&group.id).copied())
                        .flatten();
                    web_tab_value(tab, offset)
                })
                .collect::<Vec<_>>()
        };
        let canvas_viewports = self
            .canvas_viewports
            .iter()
            .filter_map(|(node, viewport)| {
                let path = self.vault.path(*node)?;
                Some((
                    path.to_owned(),
                    serde_json::json!({ "zoom": viewport.zoom, "pan": viewport.pan }),
                ))
            })
            .collect::<serde_json::Map<_, _>>();
        let state = serde_json::json!({
            "version": 2,
            "tabs": tabs_value(group),
            "activeTab": group.active_tab,
            "activeGroup": self.model.active_group,
            "groups": self.model.groups.iter().map(|group| serde_json::json!({
                "id": group.id,
                "activeTab": group.active_tab,
                "tabs": tabs_value(group),
            })).collect::<Vec<_>>(),
            "layout": web_layout_value(&self.model.layout),
            "leftVisible": self.model.sidebar.visible,
            "dockWidth": self.sidebar_width,
            "leftTab": match self.model.sidebar.tab { SidebarTab::Files => "files", SidebarTab::Search => "search" },
            "sortOrder": self.tree.sort().as_str(),
            "recentFiles": self.recent_files,
            "expandedFolders": self.tree.expanded_folders(),
            "graphConfig": &self.graph_config,
            "graphPanelOpen": self.graph_panel_open,
            "graphLocalCenter": self.graph_local_center,
            "graphScope": self.graph_scope,
            "graphLocalOptions": {
                "jumps": self.graph_local_options.jumps,
                "backlinks": self.graph_local_options.backlinks,
                "forelinks": self.graph_local_options.forelinks,
                "interlinks": self.graph_local_options.interlinks,
            },
            "canvasViewports": canvas_viewports,
        });
        cx.emit(WebWorkspaceEvent::WorkspaceStateChanged(state.to_string()));
    }
}
