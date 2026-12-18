# The WSL lab

A prototype: a Linux distro in WSL as somewhere Althar runs, on a PC with Windows, in four directions against today's
app. It's the whole desktop app (its router, tabs and screens, the real kit) on made-up data with no runtime, with
`window.althar.platform` said as `win32` before anything loads (`windows.ts`), so the kit says This PC and Ctrl and
draws Windows' caption buttons. A few **seams** in the source as it is served (`vite.config.ts`) put each direction
where the real thing is drawn. A seam names the words it replaces and fails loudly once they're gone. Nothing outside
`lab/wsl` changes.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/wsl/vite.config.ts   # http://localhost:6198
```

```bash
cd apps/desktop && SCALE=2 node lab/wsl/shoot.mjs   # every shot, light, into lab/wsl/shots (git-ignored); CHROMIUM=… names a browser
```

`vp build --config lab/wsl/vite.config.ts` makes a copy to share, in `lab/wsl/dist`, served from any folder. Where a
frame refuses it storage, the lab keeps what it would store in memory.

## The bar along the bottom

- **0** is today's app on a PC: no WSL anywhere. **A**, **B**, **C** and **D** are the directions below.
- **M** crowds the PC: four distros (Ubuntu running and the default, Debian and kali-linux stopped, Ubuntu-20.04 still
  on WSL 1) and a server, studio, saved as a home. **E** is WSL with no distro in it yet. **N** narrows the window to
  the app's narrowest, **T** turns it dark.
- The address picks too, for a screenshot: `?d=b&many=1`, `&none=1`, `&dialog=1` for A's dialog open,
  `&ubuntu=setting&at=2` for a setup on its third step, `&ubuntu=home&wsl=1` for the window on Ubuntu,
  `&to=/projects/p_api` for any place in the window, `&shot=1` to stop motion.

## What's made up

This PC has storefront and docs-site, at `C:\Users\maya\code`. Ubuntu, once it's a home, has api and infra, at
`/home/maya/code`. Setting a distro up walks its five steps on a timer (start it, look it over, put althar-host there,
start it, find its agents); nothing runs.

## A distro is a home (A, B, C)

A, B and C are three ways in to the same thing: a distro becomes a **home**, as a server reached over SSH is, but
reached through `wsl.exe` on this PC, with althar-host from Althar's own installer. Once it is, the window on it is
the same as any home's: the chip says Ubuntu with a terminal's glyph, Home has its projects, Manage homes lists it as
"WSL on this PC". They can be combined.

- **A · A way to connect**: Connect a home's ways gain **WSL**, first and marked Easiest where the PC has a distro.
  Continue opens a dialog: the distros as cards (the default picked; a stopped one says it'll be started; one on WSL 1
  says how to move it to WSL 2 and can't be picked), the setup's steps once it's going, and **Open Ubuntu** at the end.
  With no distro it says how to install one and **Look again**.
- **B · Found in the menu**: the homes menu lists the PC's distros under **WSL on this PC**, each with what choosing it
  does (Set up, Start and set up, WSL 1), so there's nothing to look for. Choosing one sets it up in place, its steps in
  the chip, and opens it.
- **C · The folder says**: on New project, a folder picked under `\\wsl.localhost\Ubuntu` is answered where it was
  picked: its code is in Linux, so Althar offers to set Ubuntu up and make it a project there.

## Runs in, per project (D)

- **D · Runs in, per project**: no home of its own. A folder in WSL stays a project on This PC's home, with **Runs in:
  Windows | Ubuntu** on New project; Home's rows say "In Ubuntu ·". Every command it runs (git, the agent, a terminal)
  goes through `wsl.exe` across the folder share. It's the shape other tools had first, and are leaving.

## The seams

- `features/homes/Drawing.tsx`, `ConnectHome.tsx`: A's way to connect, its detail, and Continue opening the lab's
  dialog (`directions/WslDialog.tsx`, on the kit's `Dialog`, `SetupBoard` and `SetupSteps`).
- `features/homes/HomeConnections.tsx`: B's group in the menu and its chip; a WSL home's glyph and where it is.
- `features/homes/ManageHomes.tsx`: a WSL home's glyph and where it is.
- `features/newProject/SetupSide.tsx`: C's offer and D's Runs in, under a folder picked in WSL.
- `packages/ui/src/home/ProjectList/ProjectList.tsx`: D's "In Ubuntu ·" on a row.
