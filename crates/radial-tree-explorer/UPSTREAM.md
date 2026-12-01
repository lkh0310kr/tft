The radial focus tree engine and GPUI renderer were brought in from the
workspace-rust experiment at commit `e53206e` (2026-11). That repository was
removed after the port, so this crate is the remaining copy.

This crate keeps the UI-independent state and transition engine in `engine` and
the GPUI renderer in `tree_view`. It is wired into TFT as an optional
folder-tree view; the existing link graph remains separate. The bundled
Montserrat font license is in `assets/fonts/OFL.txt`.
