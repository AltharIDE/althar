# The switch

How everyone goes from the Electron app to the native one, in order: what does each step, what the owner does by hand or decides, and
what no one has tried. Walked on 24 December 2026, nothing published. The reasons are in
[Before the first release](../native.md#before-the-first-release) and [Moving from the Electron app](shell.md#moving-from-the-electron-app).

**Where it stands.** 0.13.1 is out, from 619df4e7b, since 26 December. It has the newest migration (0130), which 0.13.0 hasn't, but none of what an
update to the native app needs, so it isn't the last Electron version. Below, that one is **0.14.0** and the first native one **0.15.0**; the numbers are the owner's.

| | Who has it | Reads | Goes to |
| --- | --- | --- | --- |
| 0.13.1 and older | everyone today | `latest*.yml` | 0.14.0, then the native app at its next check, ten seconds after 0.14.0 opens |
| 0.14.0 | whoever updated | `althar*.yml` | the native app, tried first |
| 0.14.0 where the native app can't open | macOS 13.0 to 13.4, glibc before 2.34, no driver to draw with | both | stays, and hears of 0.14.1 and later (below) |
| The native app | | `althar*.yml` | the next version, whichever app it is |

## 1. Main takes the native app

**In three pull requests, of one commit each:** the squash would else carry the messages of 3,200 commits, 700 KB.
`node apps/native/scripts/landing.ts` makes the three branches here from the port's, again whenever it or main moves, and
pushes nothing.

1. **`land/shared`,** on main: what the native app shares with the Electron app, some 1,100 files, so every check sees each
   of them. It installs from the lockfile, `cargo metadata --locked` takes its Cargo files, and the measures and CI's
   scripts' tests pass.
2. **`land/native`,** on that: `apps/native`, its workflows, `release.yml`, which reads there which app goes out, and the
   tests that open its files. Some 3,900 files.
3. **`land/runtime`,** on that: the runtime in Rust (`apps/runtime`), `packages/runtime-conformance`, `runtime.yml`, and the
   tests, scripts and configs that open them. Some 1,900 files, and the tree is the port's own.

Not the app first: `native.yml` runs on any pull request with `apps/native` in it, and drives the app through the shared half.
No release is cut between the first two. The runtime comes last, as neither needs it, and the first two are made to stand
without it: the root `Cargo.toml` and `Cargo.lock`, `bun.lock` and the scripts name nothing that isn't there.

GitHub starts no workflow for a pull request's files past its first 3,000. In one, #1617 changes some 6,900, and in two,
`land/shared` had 3,015. Some workflows' last runs on it are old for that, and the gate on a pull request, which reads the
same list, wouldn't miss them; the merge queue reads git and would run them, then for the first time. `land/native` is past
them too, which is let be: GitHub lists files by path, so its workflows have started well before. `gh workflow run
post-merge.yml --ref <branch>` runs it all before.

**By hand:** the reviews and the merges. **After them:** `native-generated` runs on each merge, and the packages, the budget and the web
content each Sunday. `release.json` names no version, so a release stays Electron's.

## 2. The last Electron release, 0.14.0

**Before:** cut `release/0.13` at v0.13.1 (`gh workflow run cascade.yml -f cut=release/0.13 -f at=v0.13.1`), before step 1. It isn't there yet, and
until it is a 0.13.2 is cut from main, with all of the above in it.

**It carries** what [the table](shell.md#moving-from-the-electron-app) lists, once step 1 is in: `channel.ts`,
`runsHere.ts`, `trial.ts`, both names of each feed. And, found on this walk, `orPatches` in `channel.ts`: a computer the native app can't
open on is told of a later 0.14.x. Without it, no fix would ever reach those people, and it can't be added afterwards.

**How:** as any release, from main ([Cutting a release](../../../apps/desktop/README.md#cutting-a-release)). Publish it as the latest,
then cut `release/0.14`. From here to 0.15.0 **main takes no migration**: `storeKnown.ts` refuses a native release whose store 0.14.0 can't open.

**0.14.0 is the first version there is a tried way back to.** It has migration 0130, which 0.13.0 hasn't and the native app needs, so from
the native app a person goes back to 0.14.0 or later, never to 0.13.0. 0.13.1 has 0130 too, so should open what the native app left; nobody has tried. And 0.14.0 is the first to say what stands in the way: opened on data
a newer Althar moved on, it says "This Althar is older than your data", which version opened it last and where to download that one, and
leaves the data as it is. The native app says the same.

**Wait** until most people are on it. Whoever isn't goes through it anyway, one update later.

**The owner decides** how long 0.14.x is patched for those who can't leave it. A patch is published as not the latest and reaches them
with the next native release, whose `latest*.yml` names the newest Electron version.

## 3. The first native release, 0.15.0

1. **The host's release first,** if `apps/host`'s version was raised: `release.yml` refuses an app whose workers' release isn't out. As
   it is today, with either app.
2. **One pull request:** the version 0.15.0, its notes, the site's changelog, and `firstNative: "0.15.0"` in `apps/native/release.json`. The Mac's
   needs too, in the site's docs and the cask's page: 13.5. Homebrew knows only whole versions (`:ventura`), so on 13.0 to 13.4 it
   installs an app that doesn't open.
3. **On that commit, by hand,** each whole: `gh workflow run <workflow> --ref main` for `native.yml`, `native-package.yml`,
   `native-web.yml` and `native-budget.yml`, some hours of runners. `release.yml` waits for them beside `post-merge`, and asks that the CDN has
   the web engine. Main must hold still: a later commit wants its own.
4. **The tag** `v0.15.0`, and the reviewers' approval of the `release` environment. No new secret.
5. **The draft:** 23 files. Beside each installer, its symbols, by which a crash is named
   (`scripts/package/symbols.ts`); `althar*.yml` naming 0.15.0; `latest*.yml` naming 0.14.0, its files fetched from its own release.
6. **On a real Mac and a real Windows computer,** the draft's installers, and [what only a person can try](../native.md#what-only-a-person-can-try).
7. **Publish as a pre-release first.** No updater, no Download and no Homebrew sees one; testers take it from the Releases page. When it
   holds, untick the pre-release and set it as the latest. That is the moment it reaches everyone: published releases here are immutable,
   but [both flags can still change](https://docs.github.com/en/code-security/supply-chain-security/understanding-your-software-supply-chain/immutable-releases).
   Homebrew hears only a release being published, so then run `gh workflow run homebrew-tap.yml --ref main -f tag=v0.15.0`.

   **For the testers,** with a lead at work, what no runner can be put through ([the rest was](shell.md#what-a-computer-goes-through-while-althar-is-open)):
   - a real sleep of some hours, a Mac's lid closed and a Windows computer's, and the wake;
   - on Windows, a second monitor at another scale, plugged in and unplugged with the window on it; the Wi-Fi off and on; a real
     driver's reset (Win+Ctrl+Shift+B);
   - on a Mac with two graphics cards, the change from one to the other; on any, a real monitor rather than a virtual one.

**The web engine** is fetched from CEF's CDN when a page is first opened; all four archives were there on 27 December, and so were
its builds of 2016. The owner settled on staying there rather than hosting a copy, some 800 MB a version; an update can move the app to one.

## 4. What each person gets

| From | Linux (AppImage) | Windows | A Mac |
| --- | --- | --- | --- |
| 0.12.1 as published, to 0.14.0 by its own updater | tried here | in CI | by hand alone: only Althar's own signature passes |
| 0.13.0 as published, to 0.14.0 by its own updater | in CI | in CI | in CI, 0.14.0 dragged over it |
| 0.14.0, to the native app by its own updater | in CI | in CI | in CI, both signed by one made up there |
| The same, where the native app can't open | in CI | in CI | in CI |
| 0.13.0 straight to the native app, a harder move than it will make | tried here | `move-over`, in CI | by hand in CI |
| The native app, back to 0.14.0 by its own updater | in CI | in CI | in CI, signed as above |

**Walked as one person lives it** on 25 December, on each system's own packages (`e2e/theSwitch.spec.ts`, by `native-package.yml`'s `move`), 0.14.0 being
this branch's Electron app. In 0.13.0: a project, a task done, GitHub signed in with its token in the system's keyring, a schedule, a
notification turned off, dark, larger text, a phone let in, another computer paired and open in a window, and a message half written.
Then 0.14.0, the native app with a task run and other words half written, and back.

| Seconds, on CI's computers | Linux | Windows | A Mac |
| --- | --- | --- | --- |
| Restart in 0.13.0, until 0.14.0 is in its place | 3 | 16 to 38 | 2, dragged |
| 0.14.0 finds the native app, brings it down and tries it, unseen | 17 | 12 to 13, not tried yet | 27 to 31 |
| **Restart, until the native app has drawn** | 8 | **37 to 62** | 11 to 16 |
| Quit in the native app, until 0.14.0 is in its place | 5 | 22 to 41 | 6 |

- **All of it is there at each step, with nothing asked again,** and a task run in the native app is there in 0.14.0.
- **What is lost is one thing:** a message half written in one app isn't in the other after going back. Each keeps its own, so Electron's is as
  it was left. Tabs too.
- **On Windows a window of Althar's is on the screen meanwhile,** "Updating Althar. It opens by itself.", with a bar: from 2 seconds after Restart until
  the native app's own, 45 in all (`e2e/switchOnWindows.spec.ts`, which films it). Before, nothing was. Of the 45, on a runner: 1 for Electron to end, 1 for
  the installer to start, 2 to look round, 27 to unpack, 7 to have the disk keep each file, 2 for the trial, 1 to look for an Althar still open, 3 to
  trade the two folders and take the old one away, 1 to open. It unpacked twice, 10 seconds and 19; it does once now, where the app goes. That took a runner no less time: its first copy went to
  another disk, probably a faster one. A person has one disk, so should gain the ten seconds or more; nobody has measured it. The runner's scanner took no time at all, and a
  person's Defender will take some.
- **Althar opened again meanwhile breaks nothing.** After Restart it opens, is closed and the native one opens, tried by opening it every second and a
  half. After a plain quit it stays open, and the update goes in the next time it is quit.
- **0.14.0's own side:** the same window as it is put in after a Restart, which showed nothing for 16 to 38 seconds, is `customInit` in
  `apps/desktop/resources/installer.nsh`. The native app's installer needs it there too. It goes to main with the packages, before 0.14.0. It says electron-builder's
  "Installing, please wait". Built and walked here, not filmed. An Electron version opened again after a plain quit is closed as its update goes in, as today.

- **deb and rpm** don't update themselves, before or after: they are downloaded again. The native deb takes the Electron one's place.
- **A beta person: there is none.** Althar has no beta channel, and `release.yml` takes no version such as 0.15.0-beta.1. A tester is
  whoever installs step 3.7's pre-release by hand; published as it is, it is 0.15.0, so nothing more comes until 0.15.1.
- **It reaches everyone whose Althar is open within four hours of being the latest,** as each next checks. electron-updater can hold a feed to a share of
  people (`stagingPercentage`), but a published feed can't be changed, so widening it takes another release. Not built. **The owner decides** if the
  pre-release is enough.

**What no runner can do, by hand on the draft, in order; ten minutes a computer.** Use 0.13.0 as a person has it, with a project, a sign-in and a
message half written, pinned to the Dock or the taskbar.

1. *A Mac:* let 0.13.0 update to 0.14.0 by itself, and 0.14.0 to the native app: the only try of Althar's real signature. Nothing is asked for: no
   keychain, no microphone, no folder.
2. *Windows:* open 0.14.0's installer from the browser, unsigned as today: what SmartScreen says, and that "Run anyway" installs it. Then the update to
   the native app: count the seconds, with "Updating Althar" on the screen all through.
3. The pin opens the native app; the project, the sign-in and the message are there.
4. *Windows:* dictate a sentence by the microphone. A runner has none; a Mac's and Linux's are heard in CI, the speech model stood in for.
5. *Windows:* a task finishing while another app is in front shows a banner, and a press on it opens the task. A runner keeps it in its notification centre.
6. Quit, open 0.14.0's installer again, and all but the last half-written message is there.

## 5. Taking it back

**Stop it: a minute.** `gh release edit v0.14.0 --latest`. Every updater, the site's Download and, once its workflow is run with
`-f tag=v0.14.0`, Homebrew go by the latest release. Whoever hasn't updated stays. An update already brought down still goes in at the next quit.

**Reach those who have it.** The native app keeps asking, so any version newer than 0.15.0 reaches it:

- **A fix, 0.15.1,** native: as any release.
- **The Electron app again, 0.16.0:** set `firstNative` to null, raise the version, release. Its feed is read by both apps, and the native
  updater puts it in place as it would its own. Tried whole today with 0.13.0, on Linux as published and on Windows in CI: it opens on the
  same profile, with the draft Electron had. `move-over` tries it on each system's packages, a Mac's only in a signed release.
  What was done in the native app is kept, as the store is the same; drafts and tabs are as Electron left them.
  Main may have taken migrations by then, and 0.16.0 has them.

**Who can't be reached:** someone whose native app doesn't stay open for the ten seconds until it checks. They are told nothing, and
download 0.14.0 by hand, never 0.13.0: it opens on what the native app left, as long as no migration came between, and says which version to install where one did. The trial before the move is there to
make them few: it opens a window and has the runtime answer on an empty folder. A store of theirs the runtime can't move is told in the app itself. **What tells us:** crash reports and usage data, which say the version, from
whoever shares them. **The owner decides** what is bad enough to stop, before publishing.

**Going back by hand,** whatever way they came:

| Back to | From the native app | What a person finds |
| --- | --- | --- |
| 0.14.0 or a later Electron version | even where 0.14.0 was never opened, as from 0.13.0 straight to the native app | Everything, what was done in the native app too, but drafts and tabs, which are as Electron left them. Tried on 24 December: 0.13.0 built from its tag, the native app, then this branch's Electron app, which has 0130 |
| 0.13.0 or older | | It doesn't open, and says only "Althar's runtime keeps stopping (code 1). Open Althar again to carry on." That can't be mended, as it is out. Nothing is lost: 0.14.0 opens the same data. Never tell anyone to go back to it |

`update.spec` holds the words, in both apps, and that the data is left as it was; `movesFromElectron.spec` the way there and back.

## Found and mended on this walk

- **On Ubuntu 23.10 and later, no AppImage would have moved.** There the package says `--no-sandbox` before what it was asked, so the
  trial wasn't seen as one: the whole native app opened on the person's own profile, was stopped after 150 seconds, and the Electron app
  stayed, at every update. The app now reads past it (`trial.rs`).
- With the switch undone, the guards took 0.15.0 for the last Electron release.
- Those who can't leave Electron would have heard of no patch (step 2).
- **The trial never started the runtime,** the one failure nobody could be reached after. It does now.
- **Half of main's checks had never run on the branch,** nor Electron's end-to-end run. On 24 December `post-merge` passed whole there for the
  first time, at 1002dc987 (run 51660703343).
- **What the person sent and its answer could come in out of view,** in the Electron app, with no scrolling of theirs. Two faults: the
  browser's own move up was taken for the reader's (`endsSeen`, packages/ui/src/lib/dom/ends.ts), and earlier turns put back a place the
  thread had left (`EarlierTurns.tsx`, as main has it). `threadPlace` and `sentPictures` failed on them now and then.
- **Killed outright, either app left what watches the desktop's settings running,** Electron's its crash handler too. The Electron app's
  mend, 167219178 with its test's in 7247529ae, can go to main by itself.

**Not explained.** `scrollKeys` failed both its tries in one run, just after the first mend of the thread's end, and in none of the runs before or
since. A hole found in that mend since, at the very top of a thread, may have been why: it never failed where it could be looked at.

## What is left

As of 27 December ([the hand-off](handoff.md) has it beside everything else):

| Before | What | Who |
| --- | --- | --- |
| 1 | The three pull requests, made again from main as it is, and a whole `post-merge` on what they hold. It passed on the port's branch today, at 7cd7458e1 (run 51737292616) | the lead, then the owner |
| 2 | `release/0.13`, which isn't cut; 0.14.0's notes and release | the owner |
| 2 | Whether the Electron app goes on shipping the GLSL grammar, whose project states no licence; the native one leaves it out, so a shader in a C++ string has no colours | the owner |
| 3 | A whole `native.yml`, `native-package`, `native-web` and `native-budget` on the commit to be tagged. All four last passed whole on the branch at a00e092ae, on 27 December (runs 52094354483, 52094359217, 52094361512 and 52094356898), and `native-package` again at 65615618c (52145366214) and `native` at 807f4b45c (52159198204), with the last mends | whoever tags it |
| 3 | The numbers, how long 0.14.x lives, what stops it | the owner |
| 3 | Whether a page of the web beside a conversation goes on reading from this computer and its network unasked, as Electron lets it (tried in Electron 44). It is looser than Chromium's own, which asks first: any site opened there can reach what is served on this computer, as far as each server lets it. Refusing would cost pages of the web that work with something here, a local API or a tool of the person's own, which work in Electron today; asking, a prompt the app doesn't have | the owner |
| 3 | A Mac's real update, and the ten minutes by hand of [What each person gets](#4-what-each-person-gets) and [what only a person can try](../native.md#what-only-a-person-can-try), on the draft | the owner, or a tester |
