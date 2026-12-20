# Native: the wave-0 gates

> **Temporary**, beside [the plan](../plans/native.md). Each gate is a spike that could change the plan; this file
> says what each found, how it was run, and what the plan does about it. Delete it with the plan.

| Gate | Verdict | Changes to the plan |
|---|---|---|
| The tray and the global shortcut on Linux | **Passes** | None |
| Text metrics, letter-spacing, variable weights | Running | |
| A uniform scale at paint time | Running | |
| Web content: CEF drawn into a GPUI window | Running | |
| Memory on a real Mac and Windows | Needs GitHub's macOS and Windows runners | |
| Input methods and screen readers through AccessKit | Needs a person at each platform | |
| The runtime's native addons on the shipped Node | Running, with the runtime's native host | |

## The tray and the global shortcut on Linux

Electron shows Althar's tray on Linux only where a StatusNotifierWatcher is registered (KDE, or GNOME with an
extension), and registers one global shortcut, Ctrl+Shift+Escape, which stops computer use. The worry was that
`tray-icon` needs GTK's loop on Linux, which GPUI doesn't run.

Neither needs GTK. `ksni` 0.3 (Unlicense) serves the tray as a StatusNotifierItem with its menu over D-Bus on a
thread of its own, through `zbus`, with no C library; `global-hotkey` 0.11 (Apache-2.0 or MIT) grabs the key on X11 on
a thread of its own. Both only send events, which the app's loop takes.

Run on a private session bus and an Xvfb display, with a minimal watcher standing in for the desktop's
(`/home/user/tray-spike` at the time: `run.sh`):

- the item registered with the watcher 4–7 ms after it was asked;
- its title read back as "Althar", and its menu as Open, "2 waiting" (after the count changed while it ran), Quit;
- `Activate`, a click on Open, Ctrl+Shift+Escape pressed with `xdotool`, and a click on Quit each reached the app's
  loop, in order, and Quit ended it.

What remains for wave 4, not for the gate: whether the watcher exists is asked as Electron asks it
(`IsStatusNotifierHostRegistered`); the mark's light or dark variant follows the panel; on Wayland the shortcut goes
through the GlobalShortcuts portal (`ashpd`), which Electron's doesn't do either today; macOS and Windows use
`tray-icon` and `global-hotkey`, which need no GTK there.
