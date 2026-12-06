# The account lab

Your Althar account in the desktop's Settings, in three directions, on the app's own Settings tab (the window's bar, the quick cards, the side list from `features/settings`, the kit's `SettingsLayout`, `SettingsNav`, `SettingGroup` and `SettingRow`, `EmptyState`, `Dialog`). The slice is an account you can sign into and nothing more: a profile (name, handle, picture), how you sign in, signing out here, and deleting it, with its 30 days and its banner; and Settings signed out. No organizations, billing, cloud homes or collaboration. The source is althar-cloud's `docs/user-flows.md` ("Your account [10]", "Leaving") and `docs/screens.md` item 10. Nothing reaches a cloud: the account is made up (`account.ts`).

```bash
cd apps/desktop && ../../node_modules/.bin/vp dev --config lab/account/vite.config.ts
```

At `http://localhost:6173` (Run › Account lab). The bar along the bottom, or its keys, swaps in place:

- **A / B / C** the direction
- **1–9** the moment: signed in, deleting (the dialog), deletion scheduled (the banner), signed out, signing in (the code), the code ran out, and signed out without choosing to: ended from another device, the sign-in ran out, this Mac unlinked from another
- **Y** while the code waits: the browser confirms it, and you're signed in
- **P** with a picture, **L** the longest name, **T** light or dark

Everything clicks through: sign out and in again, edit the name and handle (Enter or leaving the field keeps it, Escape puts it back; `admin` is taken), add a picture from a file, add a passkey, link Google or Apple, unlink GitHub, delete with a passkey and cancel it from the banner. `?still=1` turns motion off, for pictures.

## What every direction shares

- **Sign out is one press, at once,** with no question: it is undone by signing in again, and the row says beforehand that projects here keep working. Signed out, the offer says so again ("Signed out. Your projects here are as they were.").
- **Delete asks once,** in a dialog of facts (what's erased, what stays, the day it goes), with Cancel focused, and a passkey confirms it, as the flow's step-up does. Then a banner runs across Settings, "Your account will be deleted on 5 January.", with Cancel deletion. Delete itself sits apart at the foot, in the danger colour, and goes while the banner shows, so the date is said once.
- **How you sign in** lists the passkeys, the code by email (always there, so there is always a way in, and the "last way in" rule never bites), and the accounts linked; the ones that may be linked sit in one row of buttons under them, not a row each.
- **Signed out,** the sign-in is direction C of the first-run prototype: the app shows a code, the browser confirms it.

## The directions

- **A · A group of its own** (the direction althar-cloud picked). "Your account", a titled group at the top of the side list, with your handle beside it: Profile (picture, name, handle; Delete at its foot) and Signing in (the ways in; this Mac and Sign out). Signed out, the group keeps its place with one section, Sign in. *Gives* room to grow into the full list in screens.md (emails, sessions, linked computers, export) and a place beside it for each organization's group later. *Costs* two sections for very little today, and Sign out one section deep.
- **B · Your card on top.** Who you are, as a card above everything on the side, as System Settings has it on a Mac or phone; it opens one page with the whole account: profile, ways in, this Mac, Delete. Signed out, the card is the way in, and says Waiting for your browser while you're elsewhere. *Gives* your identity in sight on every section, and everything on one page. *Costs* the quick cards and Althar's own sections pushed down, and a page that grows long once emails, sessions and computers arrive; organizations would need a second shape.
- **C · Beside About.** One quiet section, Your account, in the last group beside About Althar. Its page reads who you are as a fact (picture, name, handle) with Edit profile… opening a dialog that saves at once, then the ways in, this Mac, Delete. *Gives* the calmest Settings, honest about an account that does little yet, and a handle that changes only on a deliberate Save. *Costs* finding it (it sits at the bottom of a long list, often below the fold), and it departs from the agreed group-at-the-top; organizations won't fit there.

**Picked: B** (6 December). The lab opens on it. Refined since: its page heads with who you are, the picture large (80px) beside the name and the handle, one size. Press the picture or drop one on it to change it; the round button on its edge changes or removes one already there. Signed out, the page keeps that shape: the circle holds Althar's mark, and the way in, then the code, sits beside it, so nothing jumps as you sign in or out. A and C stay in the bar, as they were, to compare.

Then two more, in B:

- **Your computers,** in place of On this Mac: each computer linked to the account, this Mac first, by its name, Online or when it was last seen, and Reachable from anywhere or Only on its own network (its relay on or off; the relay itself is drawn in its own prototype). This Mac signs out at its end; another is unlinked from its menu, after a dialog that says it signs out, can no longer be reached from anywhere, and keeps its projects.
- **Signed out without choosing to:** the session ended from another device, the sign-in ran out, or this Mac was unlinked from another. Never an error: each says why (from where and when, as the cloud says), that your projects here still work, and Sign in again. It shows on the account page (your picture stays, quieter, so it is plain whose account it was), on the card on top (your name, Signed out, and the dot of something to do), and in the window's bar, as the one line an agent's ended sign-in has there, wherever you are; its Sign in again opens the account with the code already started, and it can be put aside.

## Pictures

With the lab running, `bunx playwright screenshot --viewport-size=1280,760 --wait-for-timeout 600 "http://localhost:6173/?d=a&m=in&still=1" lab/account/shots/a-in.png` (from `apps/desktop`, outside an agent's sandbox). `shots/` is ignored by git.
