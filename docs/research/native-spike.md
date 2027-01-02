# GPUI against the window, on the same thread

Two throwaway spikes, run on 20 December 2026 on Linux under Xvfb, both drawing
in software (Mesa's lavapipe): what a native window would cost and what it
would lack. They led to [the native plan](../plans/native.md).

## The first: GPUI alone, beside a plain Electron page

One conversation of 279 items (81,000 characters of what the person asked,
the agent's answers, code blocks and tool rows), drawn by GPUI 0.3.0 and by a
plain Electron 44 page from the same JSON.

| | GPUI 0.3 | Electron 44, plain DOM |
|---|---|---|
| Idle, thread open | 130 MB (1 process) | 265 MB (6 processes) |
| After scrolling the whole thread | 139 MB | 271 MB |
| First frame, warm | 108–138 ms | 121–157 ms |
| First frame, cold | 424 ms | 1,313 ms |
| On disk | 28 MB binary | 284 MB unpacked |

GPUI alone had no text selection in a message, no multi-line input, no
markdown, no syntax highlighting and no spell check.

## The second: gpui-component, reading a real runtime

The test-hooks desktop app ran with fake agents. A task's thread was seeded
with the same items (282 with the task's own), with headings, lists, emphasis,
code spans and fenced code in the agent's messages. A GPUI window built on
gpui-component 1.0 read it through the contract's `GetThread`, over the
runtime's local socket, with a Rust client of 180 lines: the endpoint file,
4-byte big-endian frames, the Hello with the launch's secret, then Effect
RPC's worker messages in the contract's tagged JSON. It worked the first time
it ran.

| | Althar's real window (Electron) | GPUI + gpui-component |
|---|---|---|
| Thread open, settled | 371 MB (renderer 143, main 119, GPU 57, network 25, zygotes 26) | 132 MB (1 process) |
| After scrolling the whole thread | 416 MB (renderer 197, main 106, GPU 60, network 25, zygotes 26) | 134 MB |
| Thread read through the API and drawn | | 396–461 ms after launch, of which the read is 187–213 ms |
| Binary, stripped | | 45 MB |
| Clean release build, 4 cores | | 7 min 16 s; seconds after a change |

The runtime beside either window held 122–157 MB and is left out of both.
The read's time is the runtime's: the TypeScript client takes the same 50–100
ms a page of 100 items.

What gpui-component gave, checked by hand: markdown with headings, lists,
emphasis, code spans and fenced code; selecting across a message and copying
it; a composer that grows, takes Shift+Return, and shows accented text,
Japanese and colour emoji. Code blocks weren't coloured (its tree-sitter
features are off by default), the jump-to-latest button drew without its
icon, and the look was gpui-component's own, not Althar's.

## What to keep in mind

- The real window holds the whole app; the spike held one conversation. A
  whole app in GPUI weighs more.
- About 55 MB of the GPUI figure is the software Vulkan driver, which a real
  GPU's driver replaces. Nothing here was measured on a Mac.
- The local socket gives only the command line's role; a native window needs
  the window's, so it has to start the runtime itself.
