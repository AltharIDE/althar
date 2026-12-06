# The relay lab

Reach this computer from anywhere, for the slim account: signing in gives you the relay, free (no Pro step), and nothing else yet. Three directions for where its setting lives, on the app's own Settings tab and the kit (the window's bar, your account's card on top as the account lab picked it, the quick cards, `SettingsLayout`, `SettingRow` and `SettingSwitch`, `Computers`, `KeepAwake`, the kit's `PairPhone` and `PhoneList` in the Pair a phone dialog, `SignInEnds`, `Problem`, `ControlToggle`). The phone stands beside the window, drawn in the phone app's own tokens and words (althar-mobile's `src/ui/tokens.ts`, `HomeRow`, the header's strip, the Homes and Why sheets): the phone app is React Native and doesn't run in this page. Sources: althar-cloud's `docs/user-flows.md` ("Reach this computer from anywhere", "The phone") and `docs/relay.md`. Nothing reaches a cloud or a relay: it's all played in `relay.ts`. Mara Okafor of Kestrel Labs, as in the first-run sign-in.

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/relay/vite.config.ts
```

At `http://localhost:6174` (Run › Relay lab). The bar along the bottom, or its keys, swaps in place:

- **A / B / C** the direction
- **1–7** the moment: signed out, off, connecting, on, the pass lapsed (with the sign-in here), this Mac removed (unlinked from another computer), its relay key copied
- **Y** while the code waits: the browser confirms it, you're signed in, and the relay comes on
- **P** Pair a phone…, the dialog with its one line that offers the relay
- **E** the phone told the Mac it couldn't reach it from away
- **W** the phone away from the Mac's Wi-Fi, on 5G; **S** the phone's sheet (Homes, Why); **M** the phone shown or not
- **T** light or dark

Everything clicks through: sign in from the setting, the pairing dialog or the bar and confirm with Y; turn the relay on and off; Make a new key; take the phone away and bring it back (back home from away with no relay, it tells the Mac it tried); tap the phone's print for Homes, or Why on its strip. `?still=1` turns motion off, for pictures.

## What every direction shares

- **Signing in turns it on, at once,** as the first-run sign-in has it, unless you turned it off yourself before: then it stays off. Free; there's no plan to check.
- **The setting:** Reach this Mac from anywhere, a switch, with one line on what it does ("Your phone and other computers reach it away from its Wi-Fi, through Althar's relay, encrypted end to end"). Turned on, the line is a spinner and Connecting to the relay… while this Mac makes its key, gets its pass and links; then on, and the switch says so. Signed out, one line and Sign in ("Free with an Althar account."), and the code waits under it, in place.
- **What goes wrong never takes away its own network,** and each says so with the one way on:
  - *The pass lapsed:* the sign-in here ran out, and the pass with it. "Stopped when your sign-in here ran out. Phones on its Wi-Fi still reach it." Sign in again, and it comes back by itself. The bar's line (the account lab's) says the sign-in ran out.
  - *This Mac removed:* unlinked from another computer, which signs it out and revokes its pass. "Stopped: this Mac was unlinked from your account, from Mac mini today at 13:40. Phones on its Wi-Fi still reach it." Sign in again.
  - *The key copied:* another computer linked with this Mac's relay key (a restored backup, a migration) and took its place. The switch stays on; under it, in the danger colour, that phones away can't reach it, that nobody got in (phones still check this Mac's own key), and Make a new key, which shuts the copy out and links again.
- **The entry points are small and never nag:** no notification, banner or badge on the gear.
  - *Pair a phone…:* one line at the dialog's foot, only where it adds something. Signed out: "Sign in, and your phone reaches this Mac away from its Wi-Fi too. Free." with Sign in (the code then waits in that line). Signed in and off: "Your phone reaches this Mac only on its Wi-Fi." with Reach it from anywhere, which turns it on there and then. On: nothing more; the line of where phones reach it says "…and from anywhere through Althar's relay".
  - *A phone that couldn't reach it from away:* the phone remembers it tried, with no relay to try, and tells the Mac once it's back on its Wi-Fi. The Mac says it once, beside the switch that would have let it ("Mara's iPhone couldn't reach it away from its Wi-Fi, today at 08:12."), and on the phone's row in Phones. It goes once the relay is on.
  - *Your account's card* carries the dot of something to do when the key was copied, or when you were signed out without choosing to; *Your computers* on the account page reads each computer as Reachable from anywhere or Only on its own network.
- **The phone:** at home it reaches the Mac directly. Away with the relay on, it's Live, and Homes says Through Althar's relay; Why says the relay passes it on, encrypted end to end to the key the phone paired with. Away with no relay, the strip under its header says "MacBook Pro can't be reached right now", and Why says what it can know: with no relay names, that the Mac is reachable only on its own Wi-Fi and how to turn the relay on there; with relay names (the relay was on once), that it may be asleep or offline, or its relay is off. It reads no reason into a relay's refusal, as relay.md asks.

## The directions

- **A · On your account.** The relay is the first thing the account brings: a row right under who you are, above Your computers. Signed out, the account's own offer says it ("Reach this Mac from anywhere, free."), so there's no second Sign in. *Gives* one place for what an account brings, where the first-run sign-in has just put you, and each computer's reach read beside it. *Costs* distance from the phones it's for (they're paired in Computers); only this Mac's switch can live there (a computer makes its own key), so the page mixes one switch with computers you can only read; and the account page grows once emails, sessions and organizations arrive.
- **B · Beside the phones.** In Computers, at the head of Phones, above the phones it's for and beside Pair a phone…. *Gives* the relay where you think of phones, a phone's failed try on its own row right under the switch that fixes it, and the pairing dialog and the section saying the same thing in the same place. *Costs* the fold: it sits under the home's readings and workers (every entry point opens it brought into view); an account feature with its own Sign in outside the account; and other computers reach it too, not only phones.
- **C · A quick card.** "From anywhere" as a round switch among the quick cards, on Settings' side and in the bar's quick settings, with its setting in Work on this Mac, right above Keep this Mac awake. *Gives* it in sight everywhere and one press; a problem shows as the card's violet line (Key copied, Sign in again) without opening anything; and keeping the Mac awake sits right under it, which answers relay.md's open question (a sleeping Mac can't be reached) by nearness, with no extra words. *Costs* a quick card for something set once and left, a fifth card pushing Settings' sections down, two words for a problem whose detail is a press away, and a switch whose circle starts a sign-in when signed out.

**Leaning: B**, with the account page reading each computer's reach as the account lab already has it: the relay is for phones, and B keeps it with them and with a phone's failed try. The fold is its cost, and the entry points bring it into view. The person decides.

## Not drawn here

- The first-run sign-in, which turns the relay on: its own prototype (`packages/ui/prototypes/signIn`).
- A desktop window opening another computer's home through the relay (a laptop at home reaching the Mac mini at the office).
- The email when a relay key is copied, or a computer removed: the account's emails are another task's.
- Keep this Mac awake while on power, offered beside the relay: C places the two together; nothing new is asked.

## Pictures

With the lab running, `bunx playwright screenshot --viewport-size=1440,860 --wait-for-timeout 800 "http://localhost:6174/?d=b&m=on&away=1&still=1" lab/relay/shots/b-on.png` (from `apps/desktop`). `shots/` is ignored by git.
