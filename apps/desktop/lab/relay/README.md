# The relay lab

Reach this computer from anywhere, for the slim account: signing in gives you the relay, free (no Pro step), and nothing else yet. It's on the app's own Settings tab and the kit (the window's bar, your account's card on top as the account lab picked it, the quick cards, `SettingsLayout`, `Computers`, `Switch`, `Light`, the home's print, Connect a home's drawing board), with the real dialogs: the kit's `PairPhone` and `AddWorkerDialog`, and the app's own `ConnectHome`. The phone stands beside the window, drawn in the phone app's own tokens and words (althar-mobile's `src/ui/tokens.ts`, `HomeRow`, the header's strip, the Homes and Why sheets): the phone app is React Native and doesn't run in this page. Sources: althar-cloud's `docs/user-flows.md` ("Reach this computer from anywhere", "The phone") and `docs/relay.md`. Nothing reaches a cloud or a relay: it's all played in `relay.ts`. Mara Okafor of Kestrel Labs, as in the first-run sign-in.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/relay/vite.config.ts
```

At `http://localhost:6174` (Run › Relay lab). The bar along the bottom, or its keys, swaps in place:

- **A / B / C** the direction: Light, Wire, Reach
- **G / K** your account, or Computers
- **1–7** the moment: signed out, off, connecting, on, the pass lapsed (with the sign-in here), this Mac removed (unlinked from another computer), its relay key copied
- **Y** while the code waits: the browser confirms it, you're signed in, and the relay comes on
- **P / L / H** Pair a phone, Add a Linux worker, Connect a home, each with the relay offered at its foot
- **E** the phone told the Mac it couldn't reach it from away
- **W** the phone away from the Mac's Wi-Fi, on 5G; **S** the phone's sheet (Homes, Why); **M** the phone shown or not
- **T** light or dark

Everything clicks through: the switch on the card, the band's press, every dialog's offer (signed out, the code waits in place), Make a new key; take the phone away and bring it back (back home from away with no relay, it tells the Mac it tried). `?still=1` turns CSS motion off for pictures; the light rises on its own clock, so give it two seconds.

## Second round (6 December)

The first round placed the setting three ways (on your account, beside the phones, a quick card). The setting stays on your account, where it read best; beside the phones looked out of place. Asked for: more decoration and more vibe in the setting and in Pair a phone, the same in adding a Linux worker and a home, and Computers more prominent while this Mac isn't reached from anywhere yet, perhaps taking you to your account to turn it on.

So now:

- **The setting is a card on your account's page,** under who you are, above your computers: a drawing on top, then Reach this Mac from anywhere, its line and its switch. Signed out, the card sits under the sign-in, drawn off, and says it comes with your account, free; the sign-in above is the one press.
- **Computers opens on a band** while this Mac is reached only on its Wi-Fi, stopped, or its key was copied: the drawing, what's true ("Phones reach This Mac only on its Wi-Fi", or a phone's failed try), and one press.
- **Each dialog that joins something to this Mac offers it at its foot**, drawn: Pair a phone, Add a Linux worker, and Connect a home (there the relay is the new home's: signed in, it's on for it as it's set up).

The three directions are three ways to draw it, each from what the kit already draws with, and each takes a different stance on Computers' band:

- **A · Light.** Althar's own light (the launch's and the welcome's) stands low in the card while this Mac is reached only on its Wi-Fi, and rises and drifts once it's on, the Mac's print lit over it. In the band and the dialogs it runs behind the whole strip, the words over it. Computers' band **takes you to your account**, the card lit there for a moment, and says nothing once it's on. *Gives* the most atmosphere and the most Althar: the same light that opens the app means "it's reachable now". *Costs* it says least about how it works; the light is a mood, not a picture of the route; and the band sends you away for what one press could do in place (the house rule is to act in place).
- **B · Wire.** Connect a home's drawing board: this Mac, Althar's relay and your phone, joined by lines drawn as the link stands: pencilled while off, marching as it links, inked in cobalt with work travelling along them once on, broken (in red, "displaced") where the key was copied. Computers' band **acts in place** (Reach it from anywhere, or the sign-in's code right there). *Gives* the clearest picture of what the relay is and where it fails, in a language the app already uses for connecting. *Costs* it's a diagram, more explanation than vibe; and three nodes need width, so the band and the dialogs draw them by their marks only.
- **C · Reach.** Rings of dots around this Mac's print: one ring, its Wi-Fi, while that's all; out past the card's edges once it's on, rippling, your phone and your other Mac on the far rings. Computers' band **acts in place and stays**, slim, once it's on. *Gives* a picture of the idea itself (reach growing from here to anywhere) that reads at a glance at every size, and a live mark that it works. *Costs* the most invented of the three (rings and devices placed on them aren't real geography); and a band that stays on Computers once it's on is one more thing there.

## What every direction shares

- **Signing in turns it on, at once,** as the first-run sign-in has it, unless you turned it off yourself before. Free; there's no plan to check.
- **States:** off, connecting (Connecting to the relay…), on. Signed out, the way in is the sign-in; the code waits in place wherever you pressed it.
- **What goes wrong never takes away its own network,** and each says so with the one way on: the pass lapsed with the sign-in here (sign in again, and it comes back by itself); this Mac unlinked from another computer, from where and when (sign in again); its relay key copied by another computer, phones away can't reach it but nobody got in (Make a new key). The bar's line, from the account lab, says a sign-in ended; the account card's dot says something wants you.
- **Never nagging:** no notification, banner over the window or badge on the gear. The band sits on Computers only; the offers sit at the foot of dialogs the person opened, and say nothing once the relay is on (Pair a phone's line of where phones reach it says it).
- **The phone:** away with the relay on, it's Live, and Homes says Through Althar's relay. Away with no relay, its strip says "MacBook Pro can't be reached right now", and Why says what it can know: with no relay names, that the Mac is reachable only on its own Wi-Fi and how to turn the relay on there; with them, that it may be asleep or offline, or its relay is off.

## Open

- **Workers through the relay:** relay.md lists carrying workers as a non-goal ("Workers connect to their home as today"). Add a Linux worker's offer draws it as if a worker on another network could reach this Mac through the relay; keeping that offer means changing that decision.
- **Connect a home** assumes a home set up or connected from here can be linked to your account and have its relay turned on as it's set up.

## Not drawn here

- The first-run sign-in, which turns the relay on: its own prototype (`packages/ui/prototypes/signIn`).
- The email when a relay key is copied, or a computer removed: the account's emails are another task's.

## Pictures

With the lab running, `bunx playwright screenshot --viewport-size=1440,860 --wait-for-timeout 2600 "http://localhost:6174/?d=a&m=on&s=account" lab/relay/shots/a-on.png` (from `apps/desktop`). `shots/` is ignored by git.
