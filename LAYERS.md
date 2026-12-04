# Layers

`layers.json` assigns every workspace crate to one layer and lists the layers
it may depend on. `tools/check-layers.py` enforces the edges with
`cargo metadata`.

```
core        domain data and parsers. Depends on nothing above it.
engines     UI-independent feature engines used by more than one consumer.
shared-ui   gpui-facing shared app code (Theme, app model and views).
plugin-api  host <-> plugin contract: manifests, pane specs, commands.
plugins     feature plugins and their UI engines.
host        Workspace, registry, tabs/layout/session, VaultState loader.
apps        composition roots.
tools       standalone binaries and spikes.
```

## Rules

- A crate may depend only on its own layer and the layers listed in
  `layers.json`.
- `core` must not know about gpui, panes, plugins, or the host.
- `plugins` must not depend on `host` or on another plugin's UI crate.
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
