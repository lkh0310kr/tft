# Layers

`layers.json` assigns every workspace crate to one layer and lists the layers
it may depend on. `tools/check-layers.py` enforces the edges with
`cargo metadata`.

```
shared      universally reusable domain, parsing, model, and UI crates.
engines     UI-independent feature engines used by more than one consumer.
feature-ui  Feature-specific GPUI views such as the document editor.
application app state and use cases.
plugin-api  host <-> plugin contract: manifests, pane specs, commands and capabilities.
plugins     feature plugins and their UI engines.
host        Workspace, registry, tabs/layout/session, VaultState loader.
apps        composition roots.
tools       standalone binaries and spikes.
```

## Rules

- A crate may depend only on its own layer and the layers listed in
  `layers.json`.
- Any layer may depend on `shared`.
- `shared` contains both platform-independent foundations and GPUI shared UI;
  it may depend on `engines` for shared models such as `workspace-model`.
- `shared` must not depend on `application`, `plugins`, `host`, or `apps`.
- `plugins` must not depend on `host` or on another plugin's UI crate.
- A plugin may depend on `plugin-api`, shared UI crates, and its own feature
  engines. Shared non-UI internals are exposed through `plugin-api`.
- `plugin-api` and production plugin code must not depend on `application`.
- `host` may depend on plugins because it composes them; plugins may not
  depend back on the host.
- `apps` are composition roots and may depend on everything below.

## Current membership

The package-to-layer map is the source of truth. Run:

```sh
python3 tools/check-layers.py
```

Crate directories are not moved into layer folders yet; moving a crate keeps
its package name and only changes its workspace path. Until then the layer
check is what prevents an upward dependency.
