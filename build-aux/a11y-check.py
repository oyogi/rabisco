#!/usr/bin/env python3
"""lists the controls of a running rabisco window that screen readers cannot name.

run the app on a wayland or x11 display, then: build-aux/a11y-check.py [app-name]
exits with 1 when a visible control has no accessible name. it runs on the
system python, which has the at-spi bindings (PyGObject).
"""

from __future__ import annotations

import sys
from collections.abc import Iterator

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

CONTROLS = {
    "push button",
    "toggle button",
    "check box",
    "radio button",
    "menu item",
    "entry",
    "text",
    "slider",
    "combo box",
    "spin button",
    "page tab",
    "table cell",
    "list item",
}


def unnamed(node: Atspi.Accessible, path: tuple[str, ...] = ()) -> Iterator[str]:
    role = node.get_role_name()
    showing = node.get_state_set().contains(Atspi.StateType.SHOWING)
    here = (*path, role)
    if showing and role in CONTROLS and not (node.get_name() or "").strip():
        yield " > ".join(here[-4:])
    for i in range(node.get_child_count()):
        child = node.get_child_at_index(i)
        if child is not None:
            yield from unnamed(child, here)


def main() -> None:
    name = sys.argv[1] if len(sys.argv) > 1 else "rabisco"
    desktop = Atspi.get_desktop(0)
    apps = [desktop.get_child_at_index(i) for i in range(desktop.get_child_count())]
    apps = [a for a in apps if a is not None and name in (a.get_name() or "").lower()]
    if not apps:
        sys.exit(f"{name} is not running (or not on an accessible display)")
    problems = [p for app in apps for p in unnamed(app)]
    print("\n".join(problems) if problems else "every visible control has a name")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
