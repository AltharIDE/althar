"""What a Linux screen reader has of Althar, over the desktop's own accessibility bus (AT-SPI): says the window's parts, a line
each, as a role and a name; or, given a role and a name, presses that part as a screen reader does. Exits 1 where it isn't there."""

import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

Atspi.init()


def parts(part):
    yield part
    for at in range(part.get_child_count()):
        child = part.get_child_at_index(at)
        if child is not None:
            yield from parts(child)


desktop = Atspi.get_desktop(0)
apps = (desktop.get_child_at_index(at) for at in range(desktop.get_child_count()))
here = [app for app in apps if app is not None and (app.get_name() or "").lower().startswith("althar")]
if not here:
    sys.exit(1)
if len(sys.argv) == 1:
    for part in parts(here[0]):
        print(f"{part.get_role_name()} {part.get_name()}")
else:
    role, name = sys.argv[1:]
    asked = (part for part in parts(here[0]) if part.get_role_name() == role and part.get_name() == name)
    part = next(asked, None)
    if part is None:
        sys.exit(1)
    # What has no press of its own takes the focus, as Orca has it.
    sys.exit(0 if (part.do_action(0) if part.get_n_actions() else part.grab_focus()) else 1)
