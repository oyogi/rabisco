# 7. GNOME Files extension in C

**Context.** GNOME Files loads extensions into its own process. A Python extension would load an interpreter into every file manager window.

**Decision.** A ~150-line C extension adds the menu items and hands the selection to Rabisco through `GAppInfo` (D-Bus activation). No engine code runs inside GNOME Files.

**Consequences.** No measurable cost for GNOME Files; the extension needs a system install (packages, or `meson install`).
