# The app's shell, against `apps/desktop/src/main`

Every file of Electron's main process and its connection process, feature by feature: whether the native app has it, what
differs, what tests it, and where it has been seen. Read on 22 December at `796a8f07`; the port is closed from this list, and a
change that closes a line here edits that line.

**How it was made.** By reading both sides, not by running each line. The lines under
[What is left](#what-is-left-by-its-effect) marked ✓ were read a second time, in the code, before they were written there; the
others are one reading, and one of those may turn out to be ported. A line said to be ported was read the same way, so it says
the code is there and is called, not that somebody watched it.

**What "Seen" means.** It is worked out from what tests the line, not from a sighting of each:

- _Linux, in the app_: an end-to-end spec drives the native app through it. A slice of them runs on a Mac and on Windows too
  (native.yml, Shared specs), which a line says where it was read.
- _engine alone_: the web helper's live tests, which ran on the three systems at `12262b737` (one failed on Windows, a test of
  sockets fixed since in `1bdffc0d` and not run there again).
- _its unit tests_: the crates' tests, which ran on the three systems at `12262b737`. A test of one system's part is compiled
  there alone. It says nothing about the feature on a screen.
- _nowhere_: nothing tests it and nobody said they saw it.

On a Mac and on Windows the app itself was only started, given text and quit (`crates/app/tests/launch.rs`, Windows), and
installed, opened, updated and removed (`native-package`, all three). Nobody has used the native app on a Mac or on Windows.

## On unit tests alone, and noticed at once if wrong

Lines said to be ported that only a unit test proves, or nothing does, and that a person would notice at once if they were
wrong. Two rounds of the worst were taken into the running app on 23 December (`e2e/mustWork.spec.ts`, `update`, `restarts`,
`profileInUse`, and the package's smoke), and one was wrong: a link in a thread, or in a task's Outputs. What is left, for a Mac
or Windows unless said:

- A notification as the system shows it, and Settings › Notifications' state.
- The lights in a Mac's bar.
- Opened at login on a Mac: no window, and the work goes on.
- The island round the notch, and hidden while Althar is in front; the sheet over the taskbar; the mark's colour as the
  taskbar's.
- WSL's lines: a distro found, set up, connected, kept running, and why it failed.
- SSH's: why a connection failed, in words; a workspace's update; a worker's sign-in (any system).
- In a page beside: ⇧⌘C and ⇧⌘D, and the keys while pointing (any system).

## What a computer goes through while Althar is open

Both apps side by side, 24 and 25 December, each brought about for real but where said: on Linux here, and on CI's macOS and Windows by
`thisComputer.spec`, `systemChanges.spec` and `graphicsReset.spec`, which change the computer they run on. What no runner can be put
through is in [the switch](switch.md)'s list for the pre-release's testers.

| What happens | How it was tried | What a person sees |
| --- | --- | --- |
| Three windows: this computer's, one on the same workspace over SSH, one on another | A task started, answered and renamed, the theme and settings changed, one window closed, Althar quit and opened again; nothing typed was compared pixel by pixel | The same in both: what one window does shows in the other on its workspace within half a second, and never in the third; words not sent stay in their window; one window comes back, on its Home, with its tabs. A workspace has one window in each app, never two |
| Windows told the app that it sleeps, and that it woke | `systemChanges.spec`, by the message Windows sends, not a sleep | An agent using the computer is stopped, with why, and the app goes on. Electron's hears it too and lives on; the driver can't see its window after, as Chromium closes its connections |
| A Mac's sleep | Read | Both hear that it is about to sleep, native from the workspace's notifications and Electron from the kernel's, and stop an agent using the computer |
| Sleep and wake | Every process of the app stopped for 100 s with a lead at work, not a computer's own sleep | The same in both: the lead goes on, times catch up, a new message is queued |
| A monitor unplugged with the window on it, plugged in at another scale, all of them gone | Sway's outputs, native alone | The window goes to the screen left and is as sharp at each scale |
| A second screen of a Mac's, at twice the pixels for each point, and unplugged | `systemChanges.spec`, by a virtual display | The same in both: the window is as sharp as the screen it is on, and is back on the first when the other goes, where it opened, as AppKit does. Mended (patch 213): native's came back under the menu bar |
| Windows' scale, from 100 to 125% and back | `systemChanges.spec` | The same in both: drawn at the new scale, as large in it as before, and back as it was |
| The same on X11 | Two outputs of an Xorg server, under openbox | The same in both: unplugged under it, a window is left with an edge on the screen, by the window manager, and stays there when the monitor is back; a smaller screen leaves it its size; one scale for all monitors, which is X11's. Native opens 13 px higher there, first shown with a title bar and then without: left so |
| The graphics device lost | A Vulkan layer that loses it when told, native alone | Mended (patch 189): where only software was left the last frame stayed for good |
| Windows' graphics device removed | `graphicsReset.spec`, by a library before Direct3D's that says so to the app alone, native alone; looked at on the screen itself | A new device is made and the window drawn by it, twice over. `dxcap -forcetdr`, which resets the driver, leaves the whole desktop of a runner undrawn, so neither app could be seen after it |
| Light or dark | The portal's setting; on macOS and Windows the system's own, native alone, by `thisComputer.spec` | The same in both, at once |
| A smaller screen, and the larger one again | `thisComputer.spec`, on macOS and Windows, native alone | The window goes on, drawn and answering |
| Text size and scale | `Xft.dpi` and XSETTINGS on X11 | Mended (patch 190): native kept the size it started with. On Wayland by the screen's scale. By the resource alone, which Electron doesn't hear, native follows too |
| Windows' text size, at 150% | `systemChanges.spec` | The same in both: neither follows it. Althar's own size is in its settings |
| Language, how dates and numbers are written, the week's first day | Read | The same in both: the language and its dates are read once, at the start. Numbers and the first day never come from the system |
| Another time zone | `thisComputer.spec` | Mended: times are said anew within 2 s, where they took minutes. Electron's stay as they were until something else draws them |
| Clock a day ahead, an hour back | libfaketime | The same in both |
| Clock three hours on, and put back | `systemChanges.spec`, macOS and Windows | "3h ago" at once in both on a Mac. On Windows native says it at once, and Electron up to a minute later, as Chromium reads the clock again |
| The disk full | A disk of its own filled: a message sent, Settings opened, a task started, then room again; the task by `thisComputer.spec` too | The same in both: the message goes, Settings says 0.0 GB is left, and a task started with no room says what git couldn't write and keeps its words in the composer. Newer gits don't say that the disk is full, so neither does Althar, in both apps: left |
| The disk nearly full | From 128 to 512 KB left on Linux, and a full one on Windows, where git still finds room | Mended in the runtime, for both apps (store/instance/reserve.ts): what the store has no room for is said at once in a few megabytes kept beside it, or, where those are gone, written once there is room; nothing stays “Thinking”. Tried in the Electron app on Linux at 128, 256 and 512 KB; `thisComputer.spec` fills the disk on Windows too, in both apps |
| The network gone and back | Links and addresses taken away in a network of the app's own | Mended: native was online by a link with no address, as a container's half or a cable to nothing. "Offline" shows within 2 s, Electron's at once |
| The same on a Mac | `systemChanges.spec`, its network services turned off | "Offline" within a second in both, and gone as the network is back. On Windows, where the runner is heard through the only one it has, native alone says it by a stand-in for Windows' list of networks, and neither app says it when another adapter goes |
| A connection gone without a word | The heartbeat's unit tests | Another computer's is found dead by its next ping, as Electron's |
| The proxy set, changed, taken away | `thisComputer.spec`, by a proxy of its own | Pages follow at once in both. The runtime's own calls: mended, as native kept the proxy it started with, so an office's was still asked at home; Electron's go by none. On a Mac and Windows they go by the environment's alone. The app's calls to code hosts follow within 20 s: read |
| A proxy that asks for a password | The same | The same in both: nobody is asked for it, and what goes through it fails. One in the environment's address is used for the app's calls to code hosts: read |
| A keyring locked, on GNOME | Found by the proxy's spec | Mended: the first page asked for its password and waited; Electron's never do |
| The session ended with a task at work | `quit.spec` | Quits at once, unasked, and the work is there at the next start |

## Moving from the Electron app

What a person finds the first time the native app opens where the Electron one was. "Spec" is `e2e/movesFromElectron.spec.ts`,
Electron from source and then the native app on one profile; "package" is `scripts/package/moveOver.ts`, the last Electron
release on the person's own folders, updated into the native package by its own updater (on a Mac put in place by hand).

**Kept, with nothing asked**

- Projects, tasks, conversations, and sign-ins to code hosts: the same store. Spec, with GitHub; package, on the store 0.12.1 made.
- Tabs, unsent drafts, folds, widths, the tour seen. Spec and package.
- Settings, light or dark. Spec and package.
- Text zoom, as it was left. It was lost until 23 December. Spec.
- Secrets sealed with the keychain, DPAPI or the keyring, so workspaces elsewhere and accounts stay signed in.
  `scripts/moves/sealing.ts`, on the three systems; and a paired workspace, by `pairing.spec`: paired in Electron, it opens
  in the native app as the same device, on Linux and Windows with their own keyrings, on CI.
- A task with its pull request, a schedule, a paired phone, a sign-in and a draft, from a folder elsewhere (`ALTHAR_PROFILE`) with a
  space and letters that aren't Latin in its path; and all of it again in an Electron app with the same migrations, with a task made
  in the native one. Spec, and by hand from 0.13.0's own source. Electron writes no draft at such a path in a session whose
  locale isn't UTF-8.
- Dictation's model, which isn't downloaded again. Spec, with a stand-in for the model.

**Noticed**

- The first page opened beside a conversation, or canvas, waits while its engine is fetched, 141 to 436 MB by the system; Electron had one in it.
- Sites open in pages beside ask to be signed in to again: their cookies aren't read.
- A comment on a page waiting in a draft keeps its words and loses its picture.
- Windows open where the system puts them, as Electron's did: neither app keeps where a window stood. On a Mac native centred its
  window 32 px lower than Electron's; now AppKit centres it, 3 px higher.
- Words typed in the last seconds before the Electron app quits can be missing. Electron loses them, whichever app opens next.

**The computer's side of it**, as the app is put in the other's place

| What | On | How it stands | Held by |
| --- | --- | --- | --- |
| A system too old for the native app | a Mac before 13.5, Linux before glibc 2.34 (Ubuntu 20.04, Debian 11, RHEL 8) | The feed says what a version needs, and the last Electron version leaves it alone, saying nothing is newer. Any older one is told only of that version | runsHere.test.ts, nativeRelease.test.ts, releaseFeeds.test.ts; packaging refuses a program that needs a newer glibc |
| No driver to draw with | Linux without Vulkan, where Electron drew by itself | The trial fails, and the Electron app stays. Installed by hand, the system says why in a box of its own, with where the last Electron version is, and Althar quits | trial.test.ts; the trial and the box by hand on Linux; the boxes of a Mac and Windows nowhere |
| Permissions: microphone, notifications, folders | a Mac | Kept by an app that meets the old one's signing requirement, which is asked of the package | `move-over`, in a signed release alone; that nothing is asked again, a person |
| The login item | a Mac, Windows | One, of the app that is there | `scripts/moves/login.ts`; `move-over` (Windows) |
| althar:// links | all | Open the app that is there | `move-over` (Windows); the package's smoke |
| Pins: the Dock, the taskbar | a Mac, Windows | The app stays at its path, under its id, with one entry in the Start menu; the pin itself wasn't looked at | `move-over` (the path, the entry); a person |
| Electron's program files | a Mac, Windows | None left | `move-over` |

**Going back**, tried with the last release, 0.12.1, installed over the native app:

- It opens no window; nor does 0.13.0, for one migration alone (0130, which main hasn't). The native app's runtime moves the store on (from migration 120 to 130 today), and an older release refuses
  a store newer than it knows (`DatabaseSchemaTooNew`), saying only that its runtime keeps stopping. The same happens between two
  Electron releases with a migration between them.
- With the copy Althar keeps from before the move (`backups/althar-0120-….sqlite` in the profile) put in the store's place, it
  opens as it was left, its drafts too, without what was done since. No one is told of this there.
- An Electron app with the same migrations opens on all of it, what was done in the native app too. Spec. So going back works
  whole only to an Electron release that has every migration the native one has, which a native release is refused without
  ([Before the first release](../native.md#before-the-first-release)).

**If the native app doesn't start.** Nothing could bring the Electron one back once it is replaced: on Linux the old
AppImage is gone once the new one has its place (in one step, `updates/appImage.ts`, where electron-updater removed it first), Windows' installer removes the old program files, and Squirrel keeps the old bundle only
until the new one is in its place. So it is tried first, by what the last Electron version updates with
(`apps/desktop/src/main/updates/trial.ts`, trial.test.ts):

- **The native app run with `--althar-trial`** opens a window's surface on this computer's graphics, which nobody sees, starts its
  runtime on an empty folder of its own, waits until that answers a window's connection, and ends (`crates/app/src/trial.rs`). It
  reads nothing of the person's but how git is set up, goes to no network and is no second Althar; the folder goes as it ends. It
  ends with 0 where the window opened and the runtime answered, and with 75 where it was still at either after two minutes, or had no
  folder to try in, which says nothing of whether it can. Anything else, a crash too, means it can't. It doesn't draw a frame, nor
  open the person's own store.
- **An AppImage** is run where it came down. **A Mac's zip** is unpacked beside it and run once its signature meets the running
  app's requirement; Squirrel is asked for it only after. **Windows' installer** unpacks the app beside the old one, once,
  and tries it there before it ends or removes that one (`scripts/package/installer.nsh`), and opens the old one again where it was
  asked to open the new. At a Restart its window is on the screen all through. Althar opened again meanwhile is closed, and the new one
  opened; where the person had only quit, it stays open, and the update goes in the next time they quit (`e2e/switchOnWindows.spec.ts`).
- **Windows' installer puts the new files in one step** (`scripts/package/inPlace.nsh`): unpacked beside the old folder and weighed,
  then the two folders are renamed, and the old one is removed last. Ended before, or on a full disk, it leaves the Althar that was
  there; why is in `%LOCALAPPDATA%\althar-updater\not-installed.log`. Only ended in the milliseconds between the two renames does it
  leave none in its place: the person runs the installer again, which starts by putting the old one back. `bun run cut-short` ends it
  at eighty moments, on a runner.
- **Where it can't open**, the person stays on Electron, which says nothing is newer, and a crash report goes where they share them.
  It is tried again when Althar is next opened, on Windows only with the next version. Too slow to say, it is tried again and
  nothing is reported.
- **The box where no window can be drawn** names the last Electron version and the address it is downloaded from.

From the native app on, an update can't leave a computer with no Althar: a new AppImage takes the old one's place in one step,
brought beside it first where it comes from another disk, and a Mac's two bundles change names at once (`updates/install.rs`).
Tried on Linux with the package itself: its disk full, its folder read-only, the network lost and Althar quit as it came down, and
Althar ended as it was put in place, each opened again after. Windows' installer still removes the old files first.

Native putting Electron back by itself was weighed and left out.

**What the last Electron version must carry**, whichever one that is. All of it is in `apps/desktop` and the release workflow, and
needs nothing of the native app, so it can go to main as one pull request; until it has, `storeKnown.ts` refuses a native release.
It is asked of the last Electron release's own tag and files, so every Electron release from here on carries all of it, one whose
draft is put together by hand too: `althar.yml`, `althar-mac.yml` and `althar-linux.yml` beside the three `latest*.yml`, each a copy
of its own. One published without them leaves its people on Electron, told of nothing newer.

| What | Files | Commits |
| --- | --- | --- |
| Leaves alone what this computer is too old for | `src/main/updates/runsHere.ts`, its line in `updater.ts`; `tests/main/updates/runsHere.test.ts` | 82f504a0f |
| Reads `althar*.yml`, and its release carries it beside `latest*.yml` | `src/main/updates/channel.ts`, its line in `updater.ts`; `scripts/feeds.ts`; in `release.yml`, the draft's step that names both and Node set up for every release; `tests/scripts/releaseFeeds.test.ts`; `README.md`, `docs/decisions/packaging.md` | d05928092 |
| Tells a computer the native app can't open on of the last Electron version's patches | `orPatches` in `src/main/updates/channel.ts`, `left` in `updater.ts`; `tests/scripts/releaseFeeds.test.ts` | 7686de91c |
| Tries a version before it is put in place | `src/main/updates/trial.ts`, `updater.ts`, `left` in `updates.ts`, what `main.ts` gives `updates.start`; `cantOpen` in `src/main/diagnostics/crashReports.ts`; `tests/main/updates/trial.test.ts` | 103f9abd6, 948195f54 |
| Quits as its session ends, though its runtime went first: not needed for the move, a fault of its own | `src/main/quit/quit.ts`; `tests/main/quit/quit.test.ts` | 706afd33a, which applies to main by itself |
| Every migration of the native app's store | `packages/persistence-sqlite/src/migrations`; main has them to 0129, the branch 0130 too | none |

**The move, tried whole**: `ALTHAR_PACKAGED_MOVE=1 bunx playwright test e2e/updatesToNative.spec.ts --trace off` in `apps/desktop`,
with `ALTHAR_E2E_APP=native`, once both apps are packaged (`bun run package` in `apps/desktop`; `bun run package --unsigned` in
`apps/native`) and `apps/desktop` is built again with the tests' hooks (`ALTHAR_TEST_HOOKS=1 bun run build`), as is the native app.
On Linux it runs in a session with a keyring: `dbus-run-session -- sh -c 'printf pw | gnome-keyring-daemon --unlock
--components=secrets && …'`. It makes a profile with a project, a chat, a sign-in whose token the keyring seals, and settings; the packaged Electron app then updates itself from a release served
there, and all of it is looked for in the native one. Then the same with a native app that can't open. On Linux that is one with no
driver for Vulkan; a Mac and Windows take a package built with `ALTHAR_TRIAL_FAILS=1`, its folder named by `ALTHAR_FAILING_PACKAGES`.
A Mac wants both apps signed by one identity (`ALTHAR_MAC_IDENTITY`; one made on the runner will do), and Windows a computer of
nobody's, as its installer has one place for the app. The debs are `move-over`'s, with Electron's packages from here:
`CI=true ALTHAR_ELECTRON_PACKAGES=<apps/desktop/out/dist> bun run move-over` in `apps/native`.

Run whole on Linux on 24 December, both ways and the debs, with 0.13.0 as built from here in the last Electron version's place. Not yet
on a Mac or Windows.

**Left behind, on purpose**: the native app clears nothing of Electron's in its first releases, so that a person can go back. In the
window folder stay what Electron's window kept (`Local Storage`, `Preferences`), Chromium's caches and, for pages beside,
`Partitions`: their cookies, storage and caches. After one short use of 0.12.1, on CI, 7 to 13 MB, most of it compiled code and
graphics caches; how large a person's own grow, `Partitions` above all, wasn't measured. A later step, for the owner to decide:
once nobody goes back, clear the folders the native app doesn't read.

**Not known**: a Mac's own update from Electron. Squirrel takes only an app signed by the same Developer ID, which no check's
package has, so the first signed one has to be tried; and with it whether the Mac asks for the microphone, the screen and
notifications again.

## A first start on Linux

Tried on 24 December in containers of Ubuntu 22.04, Debian 12, RHEL 9 (AlmaLinux), Fedora 43, Arch and openSUSE with no more than
the libraries Althar links: it opens on each with no sound, keyring, portal, desktop fonts or compositor, as root, with no
locale, from a home folder with spaces and accents or a path past 300 letters, beside another person's Althar on the same
computer, and with a new Althar's folder copied to another computer under another name (one with projects and sign-ins wasn't
tried, nor a home on NFS). Where it can't, it says why:

| Missing | What happens |
| --- | --- |
| glibc 2.34, or a library Althar links | The AppImage says which, and where the last Electron version is (`scripts/package/beforeAppImage.ts`); a deb and an rpm aren't installed |
| A graphics driver | A box of zenity's, KDialog's or xmessage's, else a notification, and the terminal: `mesa-vulkan-drivers` (`crates/app/src/unopened.rs`) |
| A display, or one that answers | The terminal; it ends with 1 |
| Room, or leave to write, where it keeps its data | A box that names the folder and which it is (`crates/app/src/unstarted.rs`), where Electron says "code 1" |
| FUSE, for a second person of the same computer | The AppImage's runtime says "Failed to extract AppImage", as Electron's does: it unpacks into one folder in `/tmp`, the first person's |
| Newer software Vulkan than Mesa 24's | OpenGL draws it (vendor patch 185): that Vulkan shows a black window |

`bun run older-linux`, in the package's workflow, opens the AppImage on RHEL 9's and Ubuntu 22.04's, reads what is on the display, and
has Debian 11 refuse it in words.

## What is left, by its effect

What a person loses or meets, first; each line has its row below.

1. ✓ A picture or a file that is a canvas's version, on a workspace elsewhere, can't be read.
2. mp4 with H.264, which the engine lacks.
3. ✓ A site that asks for a name and password (HTTP authentication) shows as one that couldn't load, where Electron shows its
   own refusal.
4. ✓ In a Flatpak: what the Secret portal sealed, and notifications. Neither was tried in one: none is packaged natively yet.

**Left out knowingly**: H.264 needs an engine built with it, which is a licence and a build to decide on. The native app reads
none of the cookies the Electron app kept for pages.

## What protects the person

What an agent's words, a project's files, a page or another program can make Althar do, beside what the Electron app let them.
Read on 24 December, both sides, on our own code; "mended" is what was weaker in the native app, or in neither, and its test. By
reading and by tests on Linux: nothing here was run on a Mac or on Windows.

| What | Electron | Native | Test |
| --- | --- | --- | --- |
| Links opened | web addresses; https alone from a workspace elsewhere | same, and none with a name and password in it. Mended: what a page's process sends out is judged again as it leaves | external.rs |
| `althar://`, a second launch's arguments | a draft to look at, never sent; the first launch's socket the person's alone | same. Mended: the socket of a very long path was in everyone's temporary folder | links.rs, instance.rs |
| Pictures from the network, by a path | none (the window's policy) | none: a window reads `althar-picture:` alone. Mended: an SVG read a file by the path its `<image>` named | svg_renderer.rs (patch 177) |
| A picture that says it is vast | Chromium shows none | mended: it ended the app, in a thread and in its thumbnail | fitted_image.rs, pictures.rs |
| Markdown, and HTML in it | an allow-list; one nested too deep failed in its own place | the same list. Mended: a line of some hundred `- ` or `>` ended the app each time its thread opened. Drawn 64 levels deep now; Windows' main thread has the 8 MB the others have | html_tests.rs, draw.rs |
| Terminal output | never the clipboard | same. A link a program names (OSC 8) opens with ⌘ or Ctrl held, web addresses alone; Electron asked, then opened none. Mended: a wide character in one a cell wide hung the app | emulator.rs |
| A page's process | Chromium's sandbox; none in an AppImage where the system keeps it from one | same: the deb's AppArmor profile, CEF's own starter on Windows, seatbelt on a Mac | live, `…_sandbox_as_packaged` |
| A page's permissions, devices, pop-ups, downloads | none, but writing what is copied; nothing kept here | same. A canvas may reach this computer, as in Electron, never Althar's own ports | live.rs, gate.rs |
| What the helper says to the app | in one process with it | lines read as data: no file read or program run at its word. Mended: a dragged picture must be one the helper wrote | frames.rs |
| Pages' cookies | not encrypted (its fuse was off); the folder the person's alone | not encrypted on a Mac (Chromium's stand-in for the Keychain). Mended: on Linux the folder, and the window's own, could be looked in by other users | instance.rs |
| Sockets and pipes | the runtime's API socket and tokens | same runtime. Its channel is an unnamed socket, on Windows a pipe with one end and no remote; nothing else open crosses to it | launch.rs |
| Secrets in arguments, logs, reports | none; masked | same masks; a crash leaves a marker, no memory | mask.rs |
| Updates | from GitHub over https, SHA-512; never older; a Mac's signature | same. Mended: a Mac's is checked again as it goes in, as Squirrel did; an app that is not the account's own goes in by an administrator's password, asked for at a restart and never at a quit (Squirrel asked as soon as it was down) | updater.rs, install.rs |
| Secrets sealed | Keychain, DPAPI, keyring; refused with none | same | sealing.rs |
| A Mac's entitlements | hardened; the app JIT and microphone | hardened; the app the microphone alone. The web helper loads any library, as CEF is fetched (its SHA-256 pinned) | mac.ts, by reading |
| Windows' installer | the scheme's keys, for the person | same, and a trial before it takes the Electron app away | installer.nsh, by reading |
| What the environment may change in a release | test hooks off | same: they aren't built in | |

**Open, in both apps**: Windows' installer isn't signed yet, so nothing but https and the feed's SHA-512 says an update is ours.
Electron's updater would ask for the publisher once `package.ts` names one; the native one doesn't know how to yet, and must before
the first signed release.

## Counts

| `src/main/` | ported | partly | not ported | not needed |
| --- | --- | --- | --- | --- |
| `boot.ts` | 1 | 0 | 0 | 1 |
| `main.ts` | 25 | 0 | 0 | 3 |
| `windows` | 42 | 0 | 0 | 4 |
| `quit` | 8 | 0 | 0 | 0 |
| `attention` | 18 | 0 | 0 | 0 |
| `edge` | 17 | 0 | 0 | 2 |
| `runtimeProcess` | 19 | 0 | 0 | 0 |
| `ipc` | 2 | 0 | 0 | 3 |
| `workspaces` | 79 | 0 | 0 | 4 |
| `connection` | 8 | 0 | 0 | 0 |
| `browser` | 119 | 0 | 0 | 6 |
| `canvases` | 30 | 0 | 0 | 4 |
| `files` | 8 | 0 | 1 | 1 |
| `computer` | 24 | 0 | 0 | 1 |
| `diagnostics` | 24 | 0 | 0 | 2 |
| `logs` | 1 | 0 | 0 | 0 |
| `places` | 25 | 0 | 0 | 0 |
| `preferences` | 9 | 0 | 0 | 0 |
| `report` | 12 | 0 | 0 | 0 |
| `system` | 15 | 0 | 0 | 2 |
| `updates` | 8 | 0 | 0 | 0 |
| all | 494 | 0 | 1 | 33 |

## boot.ts

### boot.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| V8 compile cache for main | not needed | native binary has no JS; the runtime's cache is still passed (see ALTHAR_COMPILE_CACHE) |  |  |  |
| Language chosen from desktop.json, else the system's, before anything says a word | yes |  | app/src/main.rs:148,1279-1302; shell/src/preferences/language.rs | window_language.rs; e2e language | Linux, in the app |

## main.ts

### main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| App name "Althar", app id/taskbar grouping | yes |  | app/src/main.rs:300; app/src/windows.rs:201 | none | nowhere |
| Menu bar hidden off a Mac, shortcuts kept (win/linux) | yes |  | app/src/menus.rs:131-154 | menu.rs keeps_a_trimmed_menu_off_a_mac_for_its_accelerators | its unit tests: Linux, macOS, Windows |
| Password-store switch for unrecognised desktops (linux) | yes | asks the Secret Service (v11), and KWallet by its own calls where the person types `--password-store=kwallet` | shell/src/system/sealing.rs:254 | none seen here | nowhere |
| Window folder (userData): own profile's `window`, else app data | yes |  | app/src/places.rs:114-117 | places.rs tests | its unit tests: Linux, macOS, Windows |
| Native crashes kept locally, never uploaded, said at the next launch | yes | a marker file, no minidump | shell/src/services.rs:222-223, shell/src/diagnostics/crashes.rs | e2e crashReports (native test) | Linux, in the app |
| One Althar per profile; a second launch hands over its arguments, brings the first forward and ends; other profiles run beside it | yes | where the lock can't be read (or the first doesn't answer in 5 s) native opens anyway | app/src/instance.rs:36,119; app/src/main.rs:137-147,522-530 | instance.rs a_second_launch_hands_its_arguments_to_the_first; e2e profileInUse | Linux, in the app |
| Links heard before the app is ready, held for the first window | yes |  | app/src/main.rs:190,281,476-483; shell/src/links.rs:265 | links.rs tests; e2e links | Linux, in the app |
| main.log and launch marks (process-start, main-entry, runtime-start, runtime-ready, port-handed-over with window id, first-screen-drawn) | yes | as the row under `diagnostics` | shell/diagnostics/launch.rs; shell/services.rs; app/here.rs | launch.rs test; services.rs test; e2e startup | Linux, in the app |
| Privileged schemes registered (picture, file, viewer, canvas, preview) | not needed | no renderer. Pictures go through GPUI's HttpClient, pages through crates/web (not audited) | app/src/pictures.rs:1-40; crates/web |  |  |
| Language change: menu at once, runtime told, windows loaded again where they were | yes |  | app/src/windows.rs:414-429 | e2e language | Linux, in the app |
| Preference change acted on: openAtLogin, keepAwake/battery, showLoad, commandLine, appearance, language, count | yes |  | shell/src/services.rs:608-629; app/src/window_host.rs:633-694 | e2e commandLine, language, appearance, app | Linux, in the app |
| keepWorkingOnClose change tells quitting (quit.keepOn) | not needed | the key is changed only by quitting itself (no renderer use found), and quitting sets keeping_on directly | shell/src/quit/mod.rs:233 keep_on, no caller |  |  |
| Feature flags: off when packaged; ALTHAR_AS_PACKAGED; a change tells runtime accounts, drops relays, tells windows | yes |  | app/src/main.rs:196-201; app/src/window_host.rs:838-870 | e2e featureFlags | Linux, in the app |
| Usage data and crash reports get at most 4 s at quit | yes |  | shell/src/services.rs:49,641-654 | services.rs test; e2e usage, crashReports | Linux, in the app |
| Dictation, computer use, browser, canvases started; computer use stops as the last window closes or on quit | yes | started as the first window opens, not at ready | app/src/windows.rs:268-318,795; app/src/main.rs:1186-1187 | e2e inTray, dictation, computerUse | Linux, in the app |
| Chosen Dock icon shown at start (mac) | yes |  | app/src/main.rs:1139 | dock.rs tests; e2e christmasIcons | its spec has run on Linux alone |
| Updates start after the first screen; each window told of the glance | yes |  | shell/src/services.rs:276-296; app/src/window_host.rs:204-217 | none checked here | nowhere |
| Opened at login: no window, background work starts, links released (mac/win) | yes |  | app/src/main.rs:293,448-453 | login.rs; package smoke, "opened at login…" (Windows) | its unit tests; Windows, packaged, once native-ci runs it |
| First window waits for preferences, the desktop's scheme (1500 ms at most on a first launch) and the window's dress (1500 ms) (linux) | yes |  | app/src/main.rs:327-336; app/src/chrome.rs:34,61 | portal.rs a_portal_is_heard_within_the_wait… (asked for by hand, on a bus of its own) | Linux, on a session bus |
| Report a problem wired with ALTHAR_REPORT_URL / ALTHAR_REPORT_EMAIL | yes |  | shell/src/services.rs:182-189,306-338 | e2e report | Linux, in the app |
| Dock click with no window open opens one (mac) | yes |  | app/src/main.rs:288; app/src/windows.rs:144 | e2e quit "reopens when activation arrives while the last window is…" | its spec has run on Linux alone |
| window-all-closed: background work starts, computer use stops, lastClosed | yes |  | app/src/windows.rs:795-808 | e2e quit, inTray | Linux, in the app |
| before-quit: sessions stopped, 20 s grace then kill, dictation and computer use stopped, remote connections closed, page cookies cleared (4 s at most), exit | yes | pages::quit's own 4 s limit was not checked | app/src/main.rs:1177-1217; shell/src/runtime/host.rs:31,696-726 | app/tests/launch.rs starts_its_runtime…quits_clean; e2e quit, restarts | Linux, in the app |
| Quit with no runtime running quits at once | yes |  | shell/src/quit/mod.rs:270-275 | quit tests; e2e mustWork "quits at once with no runtime running" | Linux, macOS and Windows, in the app |
| ALTHAR_QUIET (no Dock, no focus, clear windows, no notifications) | yes |  |  | none | compiled for a Mac; CI's Macs run in the foreground |
| ALTHAR_NO_RUNTIME (failure screen for specs) | yes | said at once, not after the wait; the runtime is started and never connected to |  | e2e window | Linux, in the app |
| ALTHAR_FAKE_SPEECH / FAKE_MICROPHONE / FAKE_POSTHOG | yes |  | shell/src/dictation; shell/src/diagnostics/posthog.rs | e2e dictation, usage | Linux, in the app |
| ALTHAR_NATIVE_KEYRING | not needed | undoes Playwright's mock keychain |  |  |  |

## windows

### windows/windows.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Opens 1280×840 centred, never under 880×600; ALTHAR's icon at 128 px on Linux | yes | On Wayland too, for a desktop that takes one (xdg-toplevel-icon) | shell/src/windows/mod.rs:20-24; app/src/windows.rs:151-205; main.rs:1306 | main.rs gives_the_window_manager_althars_icon…; e2e mustWork "opens 1280 by 840…" | Linux, in the app |
| Sandbox, contextIsolation, preload args, session partitions, mine() checks | not needed | no renderer |  |  |  |
| Paper in the scheme's shade as it resizes and before the first frame | not needed | first frame is complete. The system's backing while resizing wasn't seen | GPUI draws it whole |  |  |
| Dress decided once for the run, sent again as the desktop changes | yes |  | app/src/chrome.rs:60-68; app/src/main.rs:733-756 | chrome.rs tests; e2e window | Linux, in the app |
| System accent followed | yes |  | shell/src/windows/accent.rs; app/src/main.rs:742 | accent.rs, window_accent.rs; e2e mustWork "takes the desktop’s accent…" | Linux, in the app; elsewhere its unit tests |
| Pictures and files served to the window, resized copies | yes | pictures only read; files not audited | app/src/pictures.rs; crates/web viewer | e2e shownPictures, sentPictures, files | Linux, in the app |
| HEIC decoded to JPEG for the viewer | yes | as the row under `files` | none found |  |  |
| A workspace's window takes the asking window's place, the other parked; back; apart 28 px down-right; latest pick wins; already shown → brought forward | yes | one OS window with a Frame of views | app/src/windows.rs:499-690; shell/src/windows/places.rs | places.rs, 15 tests; e2e homesManage, workspaces | Linux, in the app |
| On a project, or New project with a picked folder, once loaded | yes |  | app/src/windows.rs:702-747 | new_project_wsl_folder.rs | its unit tests: Linux, macOS, Windows |
| Maximized/full-screen told to the page; a Mac's bar keeps no room for the lights in full screen | yes |  | window/src/views/chrome.rs:21-60 | e2e window, fullScreen | Linux, in the app |
| Own buttons: close, minimize, maximize/restore (win/linux) | yes |  | window/src/views/chrome.rs:62-100 | e2e window | Linux, in the app |
| Closing the shown window closes every one parked behind it | yes |  | app/src/windows.rs:753-784 | places.rs says_the_windows_parked… | its unit tests: Linux, macOS, Windows |
| Pages hide as the window closes or reloads | yes |  | app/src/pages.rs:530; windows.rs:802 | e2e browser | Linux, in the app |
| Usage hears a window shown or in front | yes |  | app/src/windows.rs:228,434 | e2e usage | Linux, in the app |
| Links open in the browser: https, or http on this computer | yes | one with credentials is refused | app/src/windows.rs:296-304; app/src/window_host.rs:613-622; shell/src/windows/external.rs:73 | external.rs tests; e2e mustWork "a link in the conversation…" | Linux, macOS and Windows, in the app |
| A thread's link opens any http page in the browser | yes | one to this computer opens beside its conversation instead, as Electron's does (window/src/features/browser/host.rs) | app/src/pages.rs:915-924 → window_host.rs:613 | external.rs tests (the reader, not the press); e2e mustWork "a link in the conversation…", pageLink | Linux, macOS and Windows, in the app |
| A link in a workspace's window opens only what the web reaches | yes | stricter: also refuses `localhost.` | app/src/elsewhere_host.rs:82-87; window/src/views/mod.rs:254 | external.rs a_link_from_a_workspace_elsewhere…; e2e workspaces | Linux, in the app |
| A worker's preview opened from a link | yes | not audited in depth | app/src/elsewhere_host.rs:231; app/src/previews.rs | none checked | nowhere |
| Terminal paste key (Ctrl+V win, Ctrl+Shift+V linux) (win/linux) | yes | native also takes Shift+Insert | kit-chrome/src/terminal_view.rs:197-237; terminal/src/pane.rs:353 | terminal_view.rs, terminal/tests/window.rs; e2e mustWork "pastes into a terminal…" | Linux, in the app |
| Bring forward: this computer's or any; opened where none; restored from minimized; app activated | yes | Linux: GPUI's app activate is a no-op, the window's own is used (_NET_ACTIVE_WINDOW, xdg-activation). On Wayland the compositor may only mark it as wanting attention when there was no recent press | app/src/windows.rs:546-599 | e2e profileInUse, links, inTray | Linux, in the app; by a click's token on Wayland by hand, a second launch under sway and GNOME's mutter |
| openThread, with `asked` for a prompt shown in place; openDraft; showWorkspaces | yes |  | app/src/main.rs:894,1045,1082; app/src/windows.rs:271-281 | tabs_link_drafts.rs; e2e links, app, computerUse | Linux, in the app |

### windows/externalLink.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| outsideAddress / threadLinkAddress | yes | credentials refused | shell/src/windows/external.rs:73-81 | external.rs; e2e mustWork "a link in the conversation…" | Linux, macOS and Windows, in the app |

### windows/bringForward.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Focus order, available windows, forward, edge open then settle | yes | shell/src/windows/forward.rs is used only by its own tests: dead code | logic in app/src/windows.rs:100-111,467-475 | forward.rs, 3 tests; e2e quit "reopens when activation arrives…" | Linux, in the app |

### windows/appLinks.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| althar://new parsed: project, text, too long, a command, hidden characters | yes |  | shell/src/links.rs:158-206 | links.rs; e2e links | Linux, in the app |
| Held until a window; other links and a bare second launch bring it forward | yes |  | shell/src/links.rs:265-314; app/src/main.rs:1030-1074 | links.rs; e2e profileInUse "a second launch on the same profile brings the first forward…" | Linux, in the app |
| Packaged Windows app claims the scheme as it starts (win) | yes | said unverified on Windows | shell/src/links.rs:326-362; app/src/main.rs:603-630 | the_scheme_is_said_by_the_packaged_app_on_windows… | its unit tests: Linux, macOS, Windows |
| Scheme in Info.plist, the Linux packages and the installer (mac/linux/win) | yes | no native Flatpak desktop file | apps/native/scripts/package/mac.ts:65; smoke.ts:126,138 | package smoke | its unit tests: Linux, macOS, Windows |

### windows/windowOptions.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Mac inset title bar, lights at 16,14 (mac) | yes |  | app/src/chrome.rs:36,143-158 | e2e fullScreen | its spec has run on Linux alone |
| Frameless off a Mac; a frame only where the X11 window manager can't move it (win/linux) | yes | also asks _MOTIF_WM_HINTS with no compositor; its own resize edges, 5 px and 16 px corners | app/src/chrome.rs:143-194 | chrome.rs tests; e2e window | Linux, in the app |
| Trimmed menu's shortcuts: Computers Ctrl+Shift+H, Quit, edit, zoom, F11, reload/devtools in dev (win/linux) | yes | Reload and DevTools do nothing (no page) | shell/src/windows/menu.rs:259-309; app/src/menus.rs:144-187 | menu.rs; e2e language, inTray | Linux, in the app |
| Text zoom | yes | half a level a press, as Electron's, each workspace's kept for the next launch; Electron's read once, from its Preferences | app/src/zoom.rs | zoom.rs; e2e mustWork "zooms its text by the keys…", by the X keyboard | Linux, in the app |

### windows/windowPlaces.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Which windows share a place | yes |  | shell/src/windows/places.rs | places.rs | its unit tests: Linux, macOS, Windows |
| takePlace: bounds, maximize and full screen handed over | not needed | one OS window shows another view |  |  |  |

### windows/menu.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Mac menu: About, Check for Updates… (packaged), Services, Hide, Quit; Computers, Close; Help › Report a Problem… (mac) | yes | Substitutions act on Althar's fields through AppKit's checker, not in a page; Speech reads what is selected or the field in use, never the whole window's words, as Chromium read the page's. Force Reload, in a build from source, has no page | shell/src/windows/menu.rs:150-227; app/src/menus.rs | menu.rs edits_as_a_macs_apps_do…; kit/editing.rs; shell/words.rs; e2e macMenus, macEdit (mac) | compiled for a Mac; runs there in native-ci |

### windows/appearance.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Light, dark or system, all windows at once | yes |  | app/src/window_host.rs:84-113,633-694 | e2e appearance | Linux, in the app |
| nativeTheme.themeSource also turns the system's own parts and web pages (mac for system parts; all for pages) | yes | over DevTools for pages; NSApplication's appearance on a Mac | none (gpui App::set_window_appearance exists, app.rs:2086, never called from crates) | live:the_person_s_bar… | engine alone on Linux: not run on macOS or Windows since |
| Linux: the desktop's scheme followed while "system" (linux) | yes | "no preference" is light; Electron left it to Chromium's guess | app/src/main.rs:1121-1136; app/src/edge.rs:153 | scheme.rs; e2e mustWork "goes light and dark with the desktop…" | Linux, in the app |

### windows/colorScheme.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Portal read and followed (linux) | yes |  | shell/src/windows/portal.rs | portal.rs; e2e mustWork "goes light and dark with the desktop…" | Linux, in the app |
| Last scheme kept in window-scheme.json and opened on (linux) | yes | no first-word wait, see main.ts | shell/src/windows/scheme.rs:123-143; app/src/main.rs:331-336,1126 | keeps_the_scheme_in_the_profile…; e2e mustWork "goes light and dark with the desktop…" | Linux, in the app |
| Windows taskbar theme read (win) | yes |  | shell/src/windows/portal.rs taskbar_light | portal.rs (the reading) | nowhere |

### windows/desktopChrome.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Reads of each desktop: portal, gsettings, files, GNOME version, xprop; 2 s probes; only gdbus/xprop/gsettings run (linux) | yes | one `gdbus monitor` per setting (3), where Electron shares one | shell/src/windows/chrome.rs | chrome.rs, about 35 tests | its unit tests: Linux, macOS, Windows |
| window-chrome.json cache for the same desktop, opened on next time (linux) | yes |  | shell/src/windows/chrome.rs take_cache, FileCache | takes_last_times_findings…, opens_on_what_it_opened_on_last_time… | its unit tests: Linux, macOS, Windows |
| gdbus monitors stopped on exit (linux) | yes | ended as Althar quits; a process killed leaves them, until they next write | none called | none | nowhere |

### windows/desktop.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Family, session, window manager; decision (mac/frame/drawn/bare), look, tone, layout, every parser | yes |  | shell/src/windows/desktop.rs | desktop.rs, about 45 tests; e2e window (KDE) | Linux, in the app |
| Double-click on the bar maximizes, as the desktop has it | yes |  | app/src/chrome.rs:81; kit-chrome/src/window_drag.rs | desktop.rs; e2e mustWork "a double-click on the bar…", by the X pointer | Linux, in the app |
| CHROME_ARG passing and its checks | not needed | preload plumbing |  |  |  |

## quit

### quit/quit.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Asks with counts while work runs, quits at once when idle, 4 s wait then asks without counts | yes |  | shell/src/quit/mod.rs:259-303 | quit tests; e2e quit, terminal | Linux, in the app |
| A second Quit is the yes; the window closing is a Cancel; a window is brought back with no tray | yes |  | shell/src/quit/mod.rs:239-346 | the_window_that_asks_closing…; e2e quit, inTray | Linux, in the app |
| Keep working in the background offered with a tray or island; closes windows, remembered; Quit forgets it | yes | the tray answer may be stale (edge row) | shell/src/quit/mod.rs:276-338 | asks_without_counts…; e2e quit | Linux, in the app |
| The waiting update's version said | yes |  | app/src/quitting.rs:76 | quitting.rs test | its unit tests: Linux, macOS, Windows |
| Last window closed off a Mac: tray, stay or quit; said once in the tray, a click opens (win/linux) | yes |  | shell/src/quit/mod.rs:349-381 | says_once_for_the_profile…; e2e inTray | Linux, in the app |
| (native only) Dock quit, logout, shutdown wait for the answer | yes | more than Electron | app/src/main.rs:537; gpui patch 59; app/src/signals.rs | app/tests/launch.rs waits_for_the_person_as_the_system_asks… | the app itself, asked by the system: macOS (the quit event of the Dock and a logout), Windows (the session’s end), on CI |
| ALTHAR_QUIT_WITHOUT_ASKING / QUIT_UNANSWERED | yes |  | shell/src/quit/mod.rs:166-175 | e2e quit | Linux, in the app |

### quit/quitWork.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Counts checked as whole numbers; idle; lastClosedDoes | yes |  | shell/src/quit/mod.rs:43-115 | reads_the_runtime_s_count…, closing_the_last_window… | its unit tests: Linux, macOS, Windows |

## attention

### attention/attention.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Notification of a nudge kept on, unless a window on that workspace is in front | yes |  | shell/src/attention/mod.rs:310-349; app/src/heard.rs:62 | attention tests tells_nothing_on_the_workspace_whose_window_is_in_front…; e2e app | Linux, in the app |
| A workspace's title starts with its name as the person keeps it | yes |  | shell/src/attention/mod.rs:318-327; app/src/main.rs:159-165 | names_the_workspace…; e2e workspaceWork | Linux, in the app |
| Body said in the app's language by the sentence named, else as written | yes |  | shell/src/attention/nudge.rs:82 | nudge.rs test | its unit tests: Linux, macOS, Windows |
| Click opens the thread in its workspace's window; a workspace's only where a window is on it | yes |  | app/src/main.rs:1082-1102 | e2e app, workspaceWork | Linux, in the app |
| Notifications actually shown by the system | yes | waits for a native Flatpak: that its sandbox reaches the Notification portal, which says nothing of one closed. A Mac shows none from a build with no bundle | shell/src/attention/{bus,banners,toasts}.rs | portal.rs shows_through_the_portal…; toasts/banners tests | Linux, on a session bus whose portal is a test |
| Dock/launcher count: this computer's plus every workspace's, redrawn on switch change and when a workspace goes (mac) | yes |  | linux: attention/bus.rs launcher_count; mac: app/src/main.rs:1106-1111, app/src/dock.rs:101 | attention tests, the badge among them; e2e app | Linux, in the app; a Mac's badge nowhere |
| Waiting count to the edge's mark | yes |  | app/src/main.rs:1112 | none | nowhere |
| Work running holds updates back and keeps the computer awake; the runtime going clears both | yes |  | shell/src/attention/mod.rs:206-210,249; services.rs:155,428 | attention tests; e2e app | Linux, in the app |
| Workspace attention heard / gone | yes |  | app/src/elsewhere.rs:109-122 | e2e workspaceWork | Linux, in the app |
| Settings: notification state, test notification (replaces the last), system settings opened, state then forgotten (mac/win (state); all (test)) | yes |  | shell/src/attention/mod.rs:299-412; app/src/window_host.rs:802-818 | says_what_became_of_each_notification…; e2e mustWork "Settings sends a test notification…" (Mac and Windows: Linux has no such row) | the test, caught before the system: macOS and Windows, in the app; the rest its unit tests |
| Refused hold said in Settings and logged | yes |  | shell/src/attention/mod.rs:163-173; app/src/window_host.rs:798 | where_the_system_won_t_hold… | its unit tests: Linux, macOS, Windows |
| Power source followed: on-battery/on-ac events, plus each minute on Linux (mac/win (linux too where UPower says it)) | yes |  | shell/src/attention/mod.rs:280-291 | awake.rs holds_on_battery_only…; power.rs windows_says_the_power_source… (Windows) | compiled for a Mac and Windows; runs there in native-ci |

### attention/awake.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Held only while work runs, wanted, and on AC or allowed on battery; gives up after a refusal until wanted anew; tells once | yes |  | shell/src/attention/awake.rs:98-143 | awake.rs, 6 tests; e2e app | Linux, in the app |
| App-suspension blocker outside Flatpak | yes | mac caffeinate -i -w; win SetThreadExecutionState (never says it was refused, as Electron); linux GNOME SessionManager, then PowerManagement, then the portal | shell/src/attention/mod.rs:496-558; bus.rs BusPower | none (system) | nowhere |

### attention/inhibit.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Flatpak: Inhibit portal, flag 4, own connection, refusal at once or later, Close on release (linux Flatpak) | yes |  | shell/src/attention/bus.rs (portal, wait, release) | bus.rs finds_the_portal_s_request… | its unit tests: Linux, macOS, Windows |

### attention/notify.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| A switch for each kind, unknown as a call; silent/system/named sound; count switch | yes |  | shell/src/attention/notify.rs:12-44 | notify.rs tests; e2e app; e2e mustWork "a notification sounds as Settings has it" | Linux, in the app |
| Allowed/refused/unknown per platform; settings URLs | yes |  | notify.rs:77-137 | hears_whether_the_system_shows_them… | its unit tests: Linux, macOS, Windows |
| One notification per thread, 20 at most | yes |  | notify.rs:140-196 | keeps_one_notification_per_thread… | its unit tests: Linux, macOS, Windows |

## edge

### edge/edge.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Choice kept as `edge`, island by default; an unknown value is the default | yes |  | shell/src/edge/mod.rs:29-45 | keeps_where_the_person_chose… | its unit tests: Linux, macOS, Windows |
| Notch found through osascript, 5 s limit (mac) | yes |  | shell/src/edge/mod.rs find_notch, notch_in | the_notch_is_… (3 tests) | its unit tests: Linux, macOS, Windows |
| Tray asked of the session bus (watcher, then host; 2 s) (linux) | yes |  | shell/src/edge/mod.rs find_tray | the_tray_… (6 tests) | its unit tests: Linux, macOS, Windows |
| Sheet's place; pointer on the island; mark picture; tray menu | yes |  | shell/src/edge/mod.rs sheet_bounds, pointer_on, mark_file, tray_items | the_sheet_…, the_mark_…, the_tray_has_a_menu… | its unit tests: Linux, macOS, Windows |

### edge/edgeWindows.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Island 600×640 centred on the notch, no focus, no shadow, over the menu bar, every Space and full screen, click-through but on what it draws (80 ms) (mac) | yes | made again where Electron moves its own, as GPUI can't move a window; nobody has seen it on a real notch | app/src/island.rs:192-366; gpui patch 21 | shell edge the_island_goes_on_whichever_screen…, displays.rs a_macs_main_display… (mac) | compiled for a Mac; runs there in native-ci |
| Notch looked for again 400 ms after a display is added, removed or changed; island moved or redrawn for a new size (mac) | yes |  |  | shell edge the_island_goes_on_whichever_screen… | compiled for a Mac; runs there in native-ci |
| Island hides while an Althar window is in front, comes back at rest; focus settles 120 ms (mac) | yes |  | app/src/island.rs:316-366; shell edge Front | althar_is_in_front_once…, the_island_hides… | its unit tests: Linux, macOS, Windows |
| Mark in the menu bar/tray: tooltip, dot while something waits, click toggles the sheet, menu off a Mac | yes |  | app/src/tray.rs; app/src/edge.rs:326-340 | tray.rs test; e2e inTray (a stand-in tray) | Linux, in the app |
| Mac's mark leaves the menu bar while Althar is in front, after the 120 ms settle (mac) | yes |  | app/src/edge.rs:201,214; app/src/windows.rs:467-484 | none | compiled for a Mac; runs there in native-ci |
| Mark's colour follows the taskbar (Windows, SystemUsesLightTheme) as it changes (win) | yes |  | app/src/edge.rs:302-314 | none | nowhere |
| Mark's colour follows the desktop's scheme (linux) | yes |  | app/src/edge.rs:153-163,290 | scheme.rs has_a_light_mark… | its unit tests: Linux, macOS, Windows |
| Tray asked afresh each time (Settings, Quit, last window closed); the mark is put there even with no tray, so it shows once a panel comes (linux) | yes | followed on the session bus instead | app/src/edge.rs:164-179,207-223 | edge/mod.rs, on a real bus (asked for by hand); e2e inTray (a stand-in) | Linux, in the app, with a stand-in tray |
| Sheet 360 wide, fitted to its content, gone on blur (mac, win) | yes | over a taskbar at the foot it keeps its foot as it grows, by SetWindowPos, as GPUI's resize keeps its top | app/src/edge.rs:351-445,485 | edge the_sheet_stands_over_a_taskbar_at_the_foot… | compiled for Windows; nowhere seen |
| Sheet made ready on hover and kept 3 min hidden | not needed | Electron's page process start-up cost; native draws in its first frame |  |  |  |
| Sheet's paper light/dark | yes |  | app/src/edge.rs:534 | none | nowhere |
| Edge opens a thread or Althar and puts the sheet away | yes |  | app/src/edge.rs:449-467 | forward.rs test (its module isn't wired); e2e inTray (from the menu) | Linux, in the app |
| Settings: place chosen, kept first, then applied; notch and tray said | yes | tray stale, as above | app/src/window_host.rs:708-733 | none | nowhere |
| `headless`: no tray under ozone headless (linux) | not needed | a GTK abort in Chromium |  |  |  |
| ALTHAR_FAKE_TRAY | yes |  | app/src/edge.rs:113; app/src/tray.rs:99 | e2e inTray | Linux, in the app |

## runtimeProcess

### runtimeProcess/online.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Online said at start and on change, every 2 s (win (missing); mac (approximate)) | yes | a Mac's is read from the interfaces, not reachability | shell/src/runtime_process/online.rs; services.rs:380-392 | online.rs; e2e connection | Linux, in the app; Windows’ read nowhere |

### runtimeProcess/restarts.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| 3 restarts a minute, then give up; stays on quit or a stopped store; retry starts | yes |  | shell/src/runtime/restarts.rs | restarts.rs, 3 tests; shell/tests/host.rs; e2e restarts, runtimeStops | Linux, in the app |

### runtimeProcess/runtimeAttention.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| WatchAttention over an internal connection for each launch, unknown events passed over, failure logged | yes |  | shell/src/runtime_process/attention.rs; services.rs:513 | e2e app | Linux, in the app |

### runtimeProcess/runtimeProcess.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Runtime started with main's environment (ALTHAR_PROFILE, WORKTREES, CHOSEN_WORKTREES, APP_VERSION, LOCALE_IN_USE, LOGS, COMPILE_CACHE, LAG_LOG, DEVELOPMENT, ACCOUNTS, NODE) | yes | also takes the person's NODE_* off its own Node and gives them back to what it starts, sets the proxy, system CAs and malloc tunables | shell/src/runtime/launch.rs:152-262 | gives_the_runtime_what_electrons_main_gives_it… | its unit tests: Linux, macOS, Windows |
| Neither process hides itself from the person's other programs | yes | a known choice, as Electron's: a hidden app is refused by the desktop's portal, which reads who asks from `/proc`, so no file picker opened. What is lost: where Linux's `kernel.yama.ptrace_scope` is 0, another program of the same user can attach to Althar and read its memory, its keys among it (Fedora ships 0, Ubuntu 1). The app leaves no core dump. The runtime was never hidden: starting Node undoes it | shell/src/runtime/launch.rs, `leaves_no_core` | e2e realDesktop | Linux, in the app |
| Output kept in runtime.log | yes | passing it on to the terminal in development wasn't checked | shell/src/runtime/host.rs:617-625 | shell/tests/host.rs | its unit tests: Linux, macOS, Windows |
| Startup stage shown in the window | yes | the stage goes to stderr, not main.log | app/src/here.rs:118-123 | e2e startup | Linux, in the app |
| Crash: restarted, each window reconnects | yes | screens stay as they were, no reload | app/src/here.rs:92-112; shell/src/runtime/host.rs:539-593 | shell/tests/host.rs; e2e restarts | Linux, in the app |
| Keeps stopping: crash report, an error box, then Althar quits | yes | a drawn dialog on Linux; the window behind it says the same | shell/src/services.rs:435-442; app/src/here.rs:106; window/src/views/window.rs:1607 | e2e runtimeStops | Linux, in the app |
| Runtime can't be started at all (no Node or bundle) | yes |  | app/src/main.rs:222-228 | seen by hand on Linux, with no Node on the PATH | Linux, in the app |
| Store failure or a profile in use shown in every window, Try again, reason logged | yes |  | app/src/here.rs:125-147,279-292; services.rs:480-503 | store_failure.rs; e2e profileInUse, update | Linux, in the app |
| Show the copy in the file manager (win, linux) | yes |  | app/src/here.rs:295-389 | e2e update (a hook catches the path) | Linux, in the app; the file managers nowhere |
| Asks answered, or as nothing once the runtime goes: facts, names, work, own servers/skills, folder grants | yes |  | shell/src/runtime_process/asks.rs; runtime/host.rs:501-516 | asks.rs; host.rs answers_as_gone… | its unit tests: Linux, macOS, Windows |
| settledAmong asked | yes |  | shell control message exists (runtime/host.rs test); never posted from app/ or services.rs | none | nowhere |
| Ports the runtime listens on, for canvases | yes |  | app/src/control.rs:77; app/src/pages.rs | control.rs | its unit tests: Linux, macOS, Windows |
| Usage events checked by time; crashes reported | yes |  | shell/src/services.rs:468-479 | e2e usage, crashReports | Linux, in the app |
| Meter, command line, first screen, accounts, language told to a runtime that starts later | yes |  | shell/src/runtime/host.rs:188-204,334 | tells_each_launch_the_last_of_how_things_stand… | its unit tests: Linux, macOS, Windows |
| Window's port, 15 s before "didn't start" | yes |  | app/src/here.rs:39,154-210 | none by name | nowhere |

### runtimeProcess/storeFailure.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Message checked; the copy shown from ~ (win) | yes |  | shell/src/runtime_process/store_failure.rs; app/src/here.rs:65 | store_failure.rs; e2e update "an update that can’t move the data…" | Linux, in the app |

### runtimeProcess ("show the backup")

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Copy from before an update shown in the file manager (win, linux) | yes |  | app/here.rs:365 | e2e update (a hook catches the path) | Linux, in the app; the file managers nowhere |

## ipc

### ipc/ipc.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Channels, checks, ports | not needed | no renderer: the Host trait and direct calls |  |  |  |
| answerLocal: a window on another workspace gets none of this computer's files or credentials | yes | those calls take the trait's defaults (nothing), with no words said | app/src/elsewhere_host.rs | e2e workspaces | Linux, in the app |

### ipc/policy.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| A session partition for each workspace | not needed | each workspace's saved state is apart (app/src/windows.rs:328) |  |  |  |
| A workspace's window may only write the clipboard and use the microphone | not needed | no web permissions in a native window |  |  |  |
| remoteExternalUrl | yes |  | shell/src/windows/external.rs:86 | external.rs | its unit tests: Linux, macOS, Windows |

## workspaces

### workspaces/attention.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| each workspace with a connected window is heard (WatchAttention): notifications and waiting count here; stops with its last window or a drop, heard again on the next connect | yes | goes over the window's own connection, not a second one; keyed by saved id, not workspace id | CE/attention.rs:116, wired app/src/elsewhere.rs:180-205,344 | CLI elsewhere_attention (3); workspaceWork.spec "notification says whose it is" | Linux, in the app |

### workspaces/attention.ts/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| failure to hear a workspace is written to main.log | yes |  | app/src/elsewhere.rs (`Told::failed`) | none | nowhere |

### workspaces/controller.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check of a host kept 5 min, one use, for the window that made it; a new check, cancel or close drops it | yes |  | CE/controller.rs:572,37 | CLI elsewhere_controller "binds_one_use_confirmation…"; workspaces.spec | Linux, in the app |
| at most 8 checks/pairings at once | yes |  | CE/controller.rs:41,510 | none seen that asserts 8 | nowhere |
| host of another major API version refused, saying which side to update | yes |  | CE/controller.rs:595 | CLI "refuses_incompatible_hosts…" | its unit tests: Linux, macOS, Windows |
| connect (save + open in the window's place), save only, open (project / New project / apart), page-changed guard | yes |  | CE/controller.rs:639,676,689; app/src/windows.rs:604 | CLI elsewhere_controller; workspaces.spec | Linux, in the app |
| rename, told at once to every window on it | yes |  | CE/controller.rs:743 | CLI; WN workspaces_manage; workspaces.spec | Linux, in the app |
| change how SSH reaches a workspace, only where the host has the same workspace; refused for paired/WSL | yes |  | CE/controller.rs:758 | CLI "changes_a_connection_only…"; WN workspaces_manage | its unit tests: Linux, macOS, Windows |
| forget, and Undo for 30 s back at its place | yes |  | CE/controller.rs:781,805,39 | CLI "puts_a_forgotten_workspace_back…"; pairing.spec | Linux, in the app |
| connection taken only as the expected workspace/role/device (socket; paired_device only over SSH as the owner's device) | yes |  | CE/controller.rs:866 | CLI "pins_workspace_and_socket_authority…", "takes_the_persons_device_over_ssh…" | its unit tests: Linux, macOS, Windows |
| overview: best connection per workspace, projects, last opened, pushed to all windows (coalesced 16 ms) | yes | coalesced by a pending flag and a window refresh, not a 16 ms timer | CE/controller.rs:416; app/src/main.rs (overview_changes loop) | CLI "ranks_how_a_workspace_stands…"; workspaces.spec | Linux, in the app |
| usage events home_pairing, home_ssh_check, home_wsl_check, home_connection | yes |  | CE/controller.rs:121 raises them; no app wiring | none by name; e2e usage | nowhere |

### workspaces/credentials.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| device key per pairing code, sealed, made before the exchange, reused on retry/restart; expired ones pruned unless saved; max 64 | yes |  | SW/credentials.rs:388; threaded in app/src/keys.rs:133 | SH workspaces_credentials; pairing.spec | Linux, in the app |
| key forgotten with its workspace, exact sealed record restored on Undo, never over a newer one | yes |  | SW/credentials.rs:441,455; CE/connections.rs:204,237 | SH workspaces_credentials; CLI "forgets_a_paired_workspaces_key…"; pairing.spec | Linux, in the app |
| owner key per workspace (owners.json), device kept once taken | yes |  | SW/credentials.rs:478,512,534 | SH workspaces_credentials (3 owner tests) | its unit tests: Linux, macOS, Windows |
| files refused if linked, others' or open; 256 KiB cap; atomic 0600 writes with fsync; same file format (all (modes unix)) | yes |  | SW/credentials.rs:154,214 | SH workspaces_credentials | its unit tests: Linux, macOS, Windows |
| "busy" refusal past 16 queued key/store changes | not needed | native serialises on one thread |  |  |  |

### workspaces/editors.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| VS Code, Cursor, Windsurf, Zed over SSH; VS Code family in WSL; none over HTTPS; folder then file:line links; hex authority with a port; place re-checked (ssh all, wsl win) | yes |  | SW/editors.rs:57-210; app/src/editors_elsewhere.rs:45,58 | SH workspaces_editors (6); WN code_open_in; workspaces.spec (Cursor link) | Linux, in the app |

### workspaces/editors.ts/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| editors found on this computer by main itself (editorsHere) | yes | only those that open a folder over SSH are looked for, as no other is offered | app/src/editors_elsewhere.rs:26 | editors.rs finds_the_editors_here… | its unit tests: Linux, macOS, Windows |

### workspaces/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| actions on a workspace forgotten while its window is still open (editors, update, this computer's servers/skills, pictures) | yes | the window's own state is asked where the saved list has it no more | app/src/elsewhere.rs (`saved_of`) | none | nowhere |
| pairing code read: origin, workspace id, expiry, relayed; expired refused | yes |  | app/src/elsewhere.rs:479 | WN workspaces_connect; CO https_workspace; pairing.spec | Linux, in the app |
| device is listed on the workspace under this computer's host name (120 max), at pairing and owner claim (win affected) | yes | on Windows, COMPUTERNAME | app/src/elsewhere.rs:65 | none | nowhere |
| connect a window: device key for HTTPS; owner key over SSH else socket; "could not start" where the key can't open | yes | one connection per workspace, shared by its windows, not one per window | CE/connections.rs:263,332 | CLI elsewhere_connections (13); workspaces.spec, pairing.spec | Linux, in the app |
| drop says disconnected and why, screens stay; Reconnect only on the person’s press, and a refused one says why over the whole window | yes | window isn't reloaded | CE/connections.rs:480,165 | CLI; workspaces.spec, pairing.spec | Linux, in the app |
| relay names said by the workspace are kept, validated, for next time | yes |  | CE/connections.rs:441; CE/controller.rs:407; CE/store.rs:457 | CLI "keeps_the_relay_names…", elsewhere_store | its unit tests: Linux, macOS, Windows |
| security-key page for a permission answer and key enrolment on a paired workspace; one at a time; given up when the connection goes | yes |  | CE/approvals.rs:39,47,58; CT/https.rs:212,240,274 | CLI "answers_a_paired_workspaces_permission…" (a page that doesn't open too); CO https_workspace (2) | its unit tests: Linux, macOS, Windows |
| permission handlers of a remote window's session, sender/main-frame IPC checks, partitions, 24-process cap, preload ports | not needed | no web page or IPC in the native window; own store per workspace via app/src/windows.rs:329 |  |  |  |
| WSL look cached 5 s, afresh on Look again (win) | yes | its 20 s are two commands of 10 s each | app/src/setups.rs (`wsl`) | SH workspaces_wsl_parts (the look, not the 5 s) | its unit tests: Linux, macOS, Windows |
| set-up refused inside Flatpak, and a distro refused off Windows (linux flatpak / mac,linux) | yes |  | app/src/elsewhere.rs:494,507 | WN workspaces_connect (words) | its unit tests: Linux, macOS, Windows |
| newest host release: kept 10 min, fresh on ask, failure not kept and logged | yes |  | app/src/workspace_updates.rs:83 | WN workspaces_updating; SH workspaces_release | its unit tests: Linux, macOS, Windows |
| update refused with "only over SSH or WSL" for a paired workspace | yes |  | SW/update.rs (`through`) | SH workspaces_update "a_paired_workspace_isnt_updated_from_its_window" | its unit tests: Linux |
| a distro is kept running once a window connects to its workspace (win) | yes |  |  | wsl_live.rs, workspaces_wsl_parts.rs (the keeper, not when it is asked for) | nowhere |
| at start, a distro already running with a saved workspace in it is kept running (win) | yes |  |  | the keeper as above | nowhere |
| forgetting the last workspace in a distro lets its keeper go (win) | yes |  |  | the keeper as above | nowhere |
| quitting stops every keeper (win) | yes |  | app/src/elsewhere.rs (`close`) | the keeper as above | nowhere |
| WSL folder picked or dropped is held by id, opened on New project in its distro only (win) | yes |  | app/src/window_host.rs:145-163; CE/controller.rs:659,717; SW/wsl/paths.rs:76 | CLI "opens_a_distros_workspace…"; WN new_project_wsl_folder; SH wsl_parts | its unit tests: Linux, macOS, Windows |
| this computer's MCP servers offered on a workspace's window by name and variables; asked in a system dialog, Cancel default | yes | dialog can attach to the window in front, not necessarily the asking one | app/src/tools_here.rs:47,54,90 | CLI elsewhere_servers; WN settings_from_this_computer; workspaceTools.spec | Linux, in the app |
| this computer's GitHub skills offered, shape checked, bad shape logged | yes |  | app/src/tools_here.rs:143 | CLI; WN settings_from_this_computer | its unit tests: Linux, macOS, Windows |
| orderly quit: connections, keys, glances, setup, workers, updates stopped (12 s limit) | yes | no 12 s wait, needed only for child processes | app/src/elsewhere.rs:360; app/src/workers.rs:232; app/src/main.rs:1177 | none | nowhere |
| dev-only ALTHAR_HOST_RELEASE_KEY, ALTHAR_HOST_RELEASE_MANIFEST, ALTHAR_SSH_TOOLS | yes | gated by test-hooks or debug build instead of app.isPackaged | app/src/workers.rs:41,57; app/src/elsewhere.rs:378 | workspaceSetup.spec | Linux, in the app |

### workspaces/glances.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| projects a window reports, validated (200 max, https remotes, inks, counts), live while connected, else names and inks | yes |  | CE/glances.rs:151,222+; app/src/main.rs:963 | CLI elsewhere_glances; WN workspaces_manage; workspaces.spec | Linux, in the app |
| home-glances.json: 60 per workspace, 1 MiB, pruned, unreadable ignored | yes | written as it changes, on a thread of its own, not 1 s after | CE/glances.rs:261,329 | CLI elsewhere_glances | its unit tests: Linux, macOS, Windows |

### workspaces/main.ts/process.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| dialed through the relay only while Accounts is on; Accounts off re-dials those without it | yes |  | CE/dialing.rs:15,30; app/src/window_host.rs:861 | CLI (3 relay tests) | its unit tests: Linux, macOS, Windows |

### workspaces/owner.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| claim-owner over SSH after a set-up or update; 3 min; other workspace or refusal only logged (all (flatpak affected)) | yes | logged at warn | SW/owner.rs:93; app/src/setups.rs:41 | SH workspaces_owner (3), workspaces_setup, workspaces_update | its unit tests: Linux, macOS, Windows |

### workspaces/pictures.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| a workspace's pictures by digest over its connection, kept in home-pictures apart from this computer's | yes | same picture asked twice at once is fetched twice; no retry on a fresh connection after a drop | app/src/pictures.rs:97,135,169 | app/src/pictures.rs unit; workspaceWork.spec | Linux, in the app |
| a thread's file (PDF, video, workbook, picture) read in pieces from the workspace for the viewer | yes | whole file read before it shows, not on demand; no second try after a drop | window/src/shared/files/viewing.rs:145 | WN files_viewer; viewer.spec (this computer only) | Linux, in the app |
| a canvas version's picture or file read from the workspace (ReadCanvasPiece / ReadPicture) | yes | from a workspace elsewhere, read in pieces as a thread's file is (`Source::Canvas`); this computer's from its own store. | window/src/shared/files/viewing.rs, features/canvases/view.rs | workspaceWork.spec.ts (a picture, and a PDF in its page; its workspace shares this computer's store) |  |

### workspaces/process.ts, connection/connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| a process per connection, its messages, 45 s deadline and forced kill, log silencing, locale env | not needed | connections run in-process on threads (SW/transports.rs:142) |  |  |  |

### workspaces/process.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check of a host given up as the window cancels ends its ssh | yes |  | SW/transports.rs:173 | transports.rs unit "a_check_given_up_ends_its_ssh" | its unit tests: Linux, macOS, Windows |

### workspaces/release.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| manifest signature under the pinned key, arch, dates, sizes, https, product | yes | dates strictly RFC 3339 | SW/release.rs:204 | SH workspaces_release | its unit tests: Linux, macOS, Windows |
| newest host release that serves this API; NeedsNewerApp / NoRelease; newest whatever API for updates | yes | user-agent Althar/&lt;version>; goes through the system proxy; 20 s per request also for set-ups | SW/release.rs:429,440 | SH workspaces_release | its unit tests: Linux, macOS, Windows |
| worker's own release and base, falling back to the host's | yes |  | SW/release.rs:450,297 | SH workspaces_release | its unit tests: Linux, macOS, Windows |
| whether a release can add a worker, and why not; newest host version | yes |  | SW/release.rs:539,632 | SH workspaces_release; computers.spec | Linux, in the app |

### workspaces/servers.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| adds servers in turn, 30 s to open, 200 s each, errors in the workspace's words, pressed again gives up quietly | yes | uses the window's connection, so the 30 s never applies | CE/servers.rs:288,327; app/src/tools_here.rs:134 | CLI elsewhere_servers; workspaceTools.spec | Linux, in the app |

### workspaces/setup.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| set-up over SSH: probe, release, install there, follow status every 1.5 s, identity, claim, done | yes |  | SW/setup/drive.rs:678 | SH workspaces_setup (21); WN workspaces_setup; workspaceSetup.spec | Linux, in the app |
| first host key: fingerprint shown, Trust writes known_hosts, failure said | yes |  | SW/setup/ssh.rs:234; SW/setup/mod.rs:248 | SH; workspaceSetup.spec | Linux, in the app |
| root login: only the key that logged in is given to a new user althar | yes |  | SW/setup/ssh.rs:287,324; steps.rs:181 | SH (4 tests) | its unit tests: Linux, macOS, Windows |
| send from here by sftp where the server can't download; digest and size checked; private scratch removed | yes | 300 s silent limit on the download | SW/setup/drive.rs:405,469; system.rs:153 | SH; workspaceSetup.spec (offer) | Linux, in the app |
| a transfer already going is followed; 5 reconnects at 2 s x n; interrupted resumed once | yes |  | SW/setup/drive.rs:524,565,155,582 | SH | its unit tests: Linux, macOS, Windows |
| Stop, Resume, Send from here, Turn on systemd, Dismiss; final codes give no Try again | yes |  | SW/setup/mod.rs:248; steps.rs:216-237 | SH; WN workspaces_setup; workspaceSetup.spec | Linux, in the app |
| kept in home-setup.json, opens stopped after a quit, reads old homeId | yes |  | SW/setup/kept.rs:38,56 | SH; workspaceSetup.spec | Linux, in the app |
| programs run: own group/tree stopped at deadline or cancel, 1 MiB stdout, 64 KiB stderr, hidden on Windows | yes |  | SW/run.rs:137,257,272 | run.rs units | its unit tests: Linux, macOS, Windows |

### workspaces/store.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| homes.json v1/v2, WSL apart, 50/384 KiB caps, unsafe file or folder refused and never overwritten, dedupe, atomic | yes | read and written on the window's thread | CE/store.rs:267-498 | CLI elsewhere_store (8) | its unit tests: Linux, macOS, Windows |
| names, SSH targets, distros, pairing origins validated | yes |  | CE/store.rs:50-136 | CLI elsewhere_store | its unit tests: Linux, macOS, Windows |

### workspaces/update.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check what an update changes (release-info vs newest manifest): none / api / data | yes |  | SW/update.rs:234,438 | SH workspaces_update; WN workspaces_updating | its unit tests: Linux, macOS, Windows |
| update: one per workspace, confirm a data move, 16 min, 0.1.0 download tried 3 times, claim after, trouble in words, full text logged | yes | logged at warn | SW/update.rs:134,173,464-532; app/src/workspace_updates.rs:39 | SH workspaces_update (10); WN workspaces_updating | its unit tests: Linux, macOS, Windows |
| the update runs the very ssh the connection runs, wsl.exe by full path (flatpak, win) | yes |  | app/src/setups.rs:32; app/src/workspace_updates.rs:67 | none | nowhere |

### workspaces/workerMain.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| add/check/reach/sign in only from this computer's or an SSH workspace's window | yes |  | app/src/workers.rs:263; app/src/elsewhere_host.rs:233 | none in app; WN computers_* use fakes | nowhere |
| release able to add a worker: kept 10 min, afresh on ask, failure not kept | yes |  | app/src/workers.rs:114,328 | WN computers_worker_release, settings_add_worker; computers.spec | Linux, in the app |
| Flatpak refused; workspace addresses filtered (16, 270 chars); https sign-in page opened here | yes |  | app/src/workers.rs:347,252,215 | none | nowhere |
| limits on what a window sends: pasted code 4,096, refusal words 2,000, worker/agent id shapes, WorkerGrant schema | not needed | the caller is the app's own code, no untrusted page; arguments are quoted | app/src/workers.rs:362-404 |  |  |

### workspaces/workerSetup.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| add a worker: probe, linger, root user, release by base, key, enrol, start, check | yes |  | SW/workers/add.rs:287,558,869 | SH workspaces_worker_setup (14); WN settings_add_worker; workerLab.spec does not use the driver | Linux, in the app |
| download overrun or refusal turns into sending from here; time by size at 128 KiB/s | yes |  | SW/workers/add.rs:640-800; lines.rs:17 | SH | its unit tests: Linux, macOS, Windows |
| trust, stop, again (fresh release look), dismiss, unsigned, check again, allow sandbox, reach again | yes | a known_hosts write error is dropped at app/src/workers.rs:366 (Electron rejects the call) | SW/workers/add.rs:343 | SH; WN settings_add_worker | its unit tests: Linux, macOS, Windows |
| asks of an added worker: agents, sandbox as soon as seen, reach (off/elsewhere/unknown) | yes |  | SW/workers/checks.rs:64,74,146 | SH; WN computers_workers | its unit tests: Linux, macOS, Windows |
| agent sign-in: browser/device, paste, cancel with 2 s grace, terminal line, one at a time | yes |  | SW/workers/sign_in.rs:68,169,243 | SH; WN computers_worker_sign_in | its unit tests: Linux, macOS, Windows |
| main.log with no code, grant or key in it | yes | no stack on an unexpected error | SW/workers/lines.rs; app/src/workers.rs:83 | SH (5 log tests) | its unit tests: Linux, macOS, Windows |

### workspaces/workerSnapshot.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| copy a task's files from its worker to a chosen folder, shown in the file manager; workspace's own copy offered; one at a time; failure said; released in 3 s | yes | picker has no title or message; Electron's question title is folded into its message; closing the task's screen should call it off too (Electron: only the window) | app/src/worker_copy.rs:131; window/src/features/task/screen.rs:2333; SW/worker_snapshot.rs:167 | worker_snapshot.rs units (unix); no e2e | Linux, in the app |

### workspaces/workerWorkspace.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| a worker's run previewed in its own window over the workspace's connection | yes | over the window's connection, not one of its own | app/src/previews.rs:85; app/src/tunnels.rs:70 | tunnels.rs units; web/tests/worker_loopback.rs | its unit tests: Linux, macOS, Windows |

### workspaces/wsl/distros.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| distros from the registry, tools' left out, default first, which run (win) | yes |  | SW/wsl/distros.rs:100,151 | SH workspaces_wsl_parts; wsl_live | its unit tests: Linux, macOS, Windows |

### workspaces/wsl/keeper.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| one hidden wsl.exe keeper per distro, restarted if its distro stopped (win) | yes |  | SW/wsl/keeper.rs | wsl_live.rs, workspaces_wsl_parts.rs | a real distro on Windows |

### workspaces/wsl/paths.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| \\wsl.localhost and \\wsl$ paths read as distro and path; shown from ~ (win) | yes |  | SW/wsl/paths.rs:18,76 | SH wsl_parts | its unit tests: Linux, macOS, Windows |

### workspaces/wsl/wslSetup.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| distro prepared as root, systemd turned on in wsl.conf on ask, archive copied through /mnt, WSL's troubles by code (win) | yes |  | SW/wsl/wsl_setup.rs:49-150; SW/setup/wsl.rs:96,181 | SH workspaces_wsl_setup (9), wsl_live | its unit tests: Linux, macOS, Windows |

## connection

### connection/bridge.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| over SSH signs in as owner, else falls back to the account's socket | yes |  | CT/ssh.rs:400,471 | ssh_bridge.rs (a stand-in for ssh) | its unit tests: Linux, macOS |
| why WSL failed: distro gone, WSL not installed, won't start, silent, naming the distro (win) | yes |  | CT/wsl.rs:211; SW/transports.rs:202 | ssh_bridge.rs, transports.rs | its unit tests: Linux, macOS, Windows |
| ssh used in a Flatpak is the way out to the device's own (linux flatpak) | yes | no native Flatpak is packaged yet | CT/ssh.rs:305; SW/transports.rs:58-68 | none | nowhere |
| ssh.exe / wsl.exe run with no console window (windowsHide) (win) | yes |  | CT/ssh.rs:336 | none | nowhere |
| paired HTTPS/WSS: pinned key, own address 4 s then relay names on 443 | yes |  | CT/https.rs:152-205 | CO https_workspace; pairing.spec | Linux, in the app |

### connection/bridge.ts, connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| why SSH failed to connect or check: host key refused, key refused, OpenSSH missing, each with what to do | yes |  | CT/ssh.rs:336 (stderr null); SW/transports.rs:202 | ssh_bridge.rs, transports.rs | its unit tests: Linux, macOS, Windows (the checks) |

### connection/connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check: `status --json` must say state ready, 16 KiB at most, 30 s over SSH, 60 s in WSL | yes | the last line printed is read, so a greeting before it does no harm | SW/transports.rs:40,164,173 | transports.rs; e2e workspaces | Linux, in the app |
| pairing: exchange signed, then one connection to prove it | yes | I didn't read the end of https::pair | SW/transports.rs:224; CT/https.rs:388 | CO https_workspace; pairing.spec | Linux, in the app |

## browser

### browser/addresses.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| only http/https at top; about/data/blob also in frames; file, scheme or address refusal | yes |  | web/src/addresses.rs:78 | rules:loads_web_pages…, refuses_files…, lets_a_frame…; e2e browser, leadDrivesPage | Linux, in the app |
| typed address: scheme kept, http for local hosts, https elsewhere, words with spaces refused | yes |  | web/src/addresses.rs:159 | rules:reads_a_typed_address…; e2e browser | Linux, in the app |
| sign-in pages of Claude, GitHub, GitLab, Linear recognised by host + path | yes | same table | web/src/addresses.rs:262 | rules:finds_claudes_githubs…; e2e browser, leadDrivesPage | Linux, in the app |
| shown address in the bar (no https://, no lone /) | yes |  | web/src/addresses.rs:273 | rules:shows_an_address…; pane.rs unit; e2e browser | Linux, in the app |
| outsideOf: only web addresses go to the person's browser | yes | wired check is refusal_of / an http(s) prefix rather than outside_of | web/src/addresses.rs:97 (pure fn only in tests); the wired equivalents are web/src/beside/bar.rs and web-view/src/lib.rs:482 | rules:is_any_web_pages_address…, is_never_a_file… | its unit tests: Linux, macOS, Windows |

### browser/guards.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| navigation verdict, sign-in in a frame left alone | yes |  | web/src/guards.rs:19, wired web-helper/src/schemes.rs:402 | rules; live:a_page_beside_the_conversation_goes_only_where_the_guards_let_it; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| pop-up: web page in same view, sign-in outside, else refused | yes |  | web/src/guards.rs:34, wired web-helper/src/cef_page.rs:482 | rules:opens_a_pop_ups…; same live test; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| one permission only: sanitized clipboard write | yes | by CEF default, not by this fn; every prompt that reaches the handler is denied | web/src/guards.rs:71 (used only by tests); actual refusal cef_page.rs:614,641 | rules:gets_writing…; live:what_a_page_copies_is_on_the_system_s_clipboard… | engine alone: Linux, macOS, Windows |
| line says what a refused permission was | yes | the requesting frame's host; a document asks for notifications and MIDI once, as Chromium has it, where Electron said each time | web/src/guards.rs; cef_page.rs PagePermissions | rules:says_what_a_refused_request…; live guards test (notifications, location, MIDI, clipboard); e2e browser (camera). The screen: none | Linux, in the app; engine alone on Linux: not run on macOS or Windows since |
| download offered to browser only when from a web address | yes |  | web/src/guards.rs:100, wired cef_page.rs:590 | rules:keeps_no_download…; live guards test | engine alone: Linux, macOS, Windows |
| blocked file: link read from console, said under the bar | yes | any frame's message counts (Electron: top frame only) | web/src/guards.rs:109, wired beside.rs:1095 | rules:hears_a_file_link…; live:the_person_s_bar_moves…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |

### browser/cookies.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| four keep choices and the moments each clears at | yes |  | web/src/cookies.rs:58 | rules:until_* (4 tests) | its unit tests: Linux, macOS, Windows |
| a session per task/project, `task-&lt;hex>` / `project-&lt;hex>` folders | yes | folder is &lt;profile>/web/cache/&lt;name>, not Electron's Partitions: cookies kept by the Electron app are not carried over | web/src/cookies.rs:122,131; beside.rs:914; web-helper/src/pages.rs:268 | rules:keeps_each_tasks…; live:an_owner_s_page_keeps_its_cookies… | engine alone: Linux, macOS, Windows |

### browser/devices.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| five viewports, their sizes, 16px well, scaled down never up | yes |  | web/src/devices.rs:40,77,100; web-view/src/pane.rs:171 | pane.rs units; e2e browser | Linux, in the app |
| mobile user agent (Pixel 8 / Pixel Tablet, Android 14) | yes |  | web/src/devices.rs:124, wired beside.rs:589 | live:the_runtime_s_page_calls…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| desktop agent without Electron/Althar names | yes | applied only once a viewport was emulated; before that CEF's own default agent is sent | web/src/devices.rs:135, beside.rs:533 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |

### browser/picked.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| picked element read as untrusted; crop margin 12, tallest 640 | yes |  | web/src/picked.rs:113,148 | live:a_page_is_pointed_at…; drive:the_driver_is_read_whole… | engine alone: Linux, macOS, Windows |

### browser/elementWords.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| "On `x` (…), w × h" and "Selector:" lines | yes |  | web/src/element_words.rs:36 | web/tests/element_words.rs | its unit tests: Linux, macOS, Windows |

### browser/driving.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| shapes of the in-page driver | yes | same overlay.js is run | web/src/driving.rs | drive:the_driver_reads… | its unit tests: Linux, macOS, Windows |

### browser/page.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| window's PageState, line kinds, move words | yes | `run` is kept window-side (app/src/page_runs.rs) | web/src/beside/standing.rs, bar.rs | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| runKnownOf: untrusted run facts over IPC | not needed | no IPC between window and pages |  |  |  |

### browser/bridge.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| every field of an agent call checked, with limits (selector 4000, address 8192, words 500, key 64, values 100, script/text 20000, wait 1–60 s) | yes |  | web/src/bridge.rs:291,495 | bridge:* (13) | its unit tests: Linux, macOS, Windows |
| runtime cancels a call: not begun → not done; under way → stops at next step; no reply sent | yes | a cancelled `evaluate` still runs to its end, as in Electron | app/src/pages.rs:297-323; driven.rs:302; acting.rs:283,765 | acting.rs:a_call_the_runtime_gave_up_on_presses_nothing | its unit tests: Linux, macOS, Windows |
| duplicate request id ignored while one is under way | yes |  | app/src/pages.rs hear | none | nowhere |
| only the runtime's own process is heard | not needed | control channel is private to the runtime | app/src/control.rs:60-77 |  |  |

### browser/drive.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| pace: settle 150, load 15000, fade 2500, poll 150, script 30000; 1500 elements; 16000px; answer 20000 | yes |  | web/src/drive/mod.rs:36-51 | drive:* | its unit tests: Linux, macOS, Windows |
| key names, chords, ControlOrMeta, US punctuation, Mac editing commands (all (Mac branch)) | yes |  | web/src/drive/keys.rs:173,245 | drive:keys_* (6) | its unit tests: Linux, macOS, Windows |
| person's input told from the lead's by count | yes |  | web/src/drive/mod.rs:65; acting.rs:279 | drive:the_persons_input_* ; acting.rs units; e2e leadDrivesPage | Linux, in the app |
| log: 500 kept, 400 chars, 100 a read, mark, "older dropped" | yes |  | web/src/drive/logs.rs:72,119,213 | drive:the_log_* (5) | its unit tests: Linux, macOS, Windows |
| reading driver answers as untrusted | yes |  | web/src/drive/read.rs | drive:the_driver_* | its unit tests: Linux, macOS, Windows |
| all agent wording (refusals, sign-ins, dialogs, state, snapshot, acted) | yes | constants QUITTING and NOT_READY exist but nothing uses them | web/src/drive/words.rs | drive:says_* etc. | its unit tests: Linux, macOS, Windows |

### browser/pages.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| page opens beside a conversation, in its owner's profile, sandboxed, with no bridge | yes | CEF helper process; CEF is downloaded once a project is open and the window has rested a minute (never on battery or a metered connection), or at the first need, which says how far it is (app/src/engine_ahead.rs) | web/src/beside/bar.rs; app/src/pages.rs:731 | live:an_owner_s_page…, a_page_runs_in_chromiums_sandbox*; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| redirect or in-page link refused where the page was, and said | yes |  | web-helper/src/schemes.rs:373 | live guards test; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| sign-in goes to the person's browser at what was asked for: on a REDIRECT, the address the navigation set out for | yes |  | schemes.rs:405; web-view/src/lib.rs:482 | live:a_page_beside… | engine alone on Linux: not run on macOS or Windows since |
| same, when nothing shows the page (out of sight, other conversation) | yes |  | beside.rs:1047 (line only) | live:the_person_s_bar… | engine alone on Linux: not run on macOS or Windows since |
| single-page app routing itself to a sign-in (did-navigate-in-page): goes back, previous address opens outside | yes |  |  | none: no page of a sign-in to try it on | nowhere |
| address, back and forward in the bar follow in-page (pushState/hash) navigations | yes |  | web-helper/src/cef_page.rs:409 | live:a_page_beside… | engine alone on Linux: not run on macOS or Windows since |
| failed load said with its host; aborted loads ignored | yes | Chrome's own error page is emptied, and its name isn't the page's; nothing loads it again by itself (`disable-auto-reload`) | cef_page.rs:430; beside.rs:978 | live:the_person_s_bar…, a_page_that_does_not_answer…, clearing_a_page_forgets… (a 401's own answer) | engine alone: Linux |
| "The page stopped" when its renderer dies, with Reload | yes |  | beside.rs:1060 handles it; nothing sends it | live:the_person_s_bar… | engine alone on Linux: not run on macOS or Windows since |
| (native only) the whole helper dies | yes |  | beside.rs state, person_move | live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| download refused, named, "Download in your browser" | yes |  | cef_page.rs on_before_download | live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| HID, serial, USB, Bluetooth choosers answered with none | yes | the engine offers none | none needed | live guards test (HID, serial, USB; Bluetooth isn't there on Linux) | engine alone on Linux: not run on macOS or Windows since |
| page asking to stay (beforeunload) as the PERSON leaves: page's to stop | yes |  | cef_page.rs on_before_unload_dialog; beside.rs works | live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| same as an AGENT leaves: left, and the agent told | yes |  | cef_page.rs:554; beside.rs:972; driven.rs:332 | e2e leadDrivesPage | Linux, in the app |
| alert/confirm/prompt answered by the person | yes | drawn in the page; a prompt has a field, which Electron, with no `prompt()`, never had | web-view/src/lib.rs; beside.rs watch | live:a_dialog_holds_the_page…, a_dialog_open_already…; e2e pagePrompt, leadDrivesPage (agent's answer). | Linux, in the app; engine alone: Linux, macOS, Windows |
| back, forward, reload, stop from the bar; clears failed/gone line | yes | also clears `preview` | beside.rs:748 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| keys in the page: ⌘/Ctrl+R, F5, ⌘[ ], Alt+arrows, ⌘L | yes |  | web-view/src/pane.rs:107,588 | pane.rs unit; e2e browser | Linux, in the app |
| ⇧⌘C (comment) and ⇧⌘D (dictate) from inside the page | yes | left to the window's own shortcuts | web-view/src/lib.rs:882 | pane.rs unit | its unit tests: Linux, macOS, Windows |
| pointing keys: Escape, arrows, Enter | yes |  | pane.rs:107; web/src/commenting.rs:122 | pane.rs unit | its unit tests: Linux, macOS, Windows |
| point at an element: crop, position, viewport, address; touch off meanwhile | yes |  | web/src/commenting.rs; beside.rs emulate | live:a_page_is_pointed_at… (a press made as they ask to point too); e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| still picture of the page behind the comment box / window menus (still, cover) | not needed | page is painted in the window, so menus and boxes draw over it |  |  |  |
| comments' pins drawn on their page, again after each load; which are gone | yes | redrawn on load only; same as Electron's dom-ready | commenting.rs:160; pane.rs:413 | live:a_page_is_pointed_at…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| comment reopened on its element, going back to its page first | yes |  | commenting.rs:139; pane.rs:387 | live:a_page_is_pointed_at… | engine alone: Linux, macOS, Windows |
| viewport chosen by the person; reload when phone↔computer | yes |  | beside.rs:512,780 | live:the_person_s_bar…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| hidden page laid out at its viewport's own full size (1280×800 for fit), scale 1 | yes |  | beside.rs unseen | live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| at most 3 hidden pages awake; oldest sleep, not while a call is under way | yes |  | beside.rs:165,483 | live:pages_not_on_show_past_the_few…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| sleeping page wakes with its address, title, VIEWPORT and LOG MARK | yes |  | beside.rs wake; driven.rs laid_out | live:pages_not_on_show_past… | engine alone on Linux: not run on macOS or Windows since |
| refs from before a sleep refused as stale | yes |  | driven.rs Desk::sleeps | live:pages_not_on_show_past… | engine alone on Linux: not run on macOS or Windows since |
| page's own address / download opened in the browser | yes |  | beside.rs:800; pane.rs:634 | live:the_person_s_bar…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| line dismissed; cleared by a new page | yes |  | beside.rs:794,951 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| close: cookies go where kept "until the page closes" | yes | folder removed 2 s later unless reopened | beside.rs:818 | live:a_page_s_cookies_go_as_it_closes… | engine alone: Linux, macOS, Windows |
| clear one owner's cookies and storage, then reload | yes | storage goes by the sites its pages showed (althar-sites.json) | beside.rs clear, forgets | live:clearing_a_page_clears…, clearing_a_page_forgets… (HTTP sign-ins) | engine alone on Linux: not run on macOS or Windows since |
| Settings › Browser: clear every page's cookies (clearAll) | yes |  | window/src/host.rs:371 default `None` | live:clearing_a_page… | engine alone on Linux: not run on macOS or Windows since |
| quit: clears where kept until quit | yes |  | beside.rs:234; app/src/main.rs:1198 | live:a_page_s_cookies_go… | engine alone: Linux, macOS, Windows |
| start: clears what a quit cut short left | yes |  | beside.rs:218 | none | nowhere |
| task settled: page closes and data goes | yes |  | beside.rs:382; app/src/pages.rs:292 | live:the_runtime_s_page_calls… | engine alone on Linux: not run on macOS or Windows since |
| settled page's tab goes from the window (onClosed → forget) | yes |  | app/src/pages.rs attach | e2e pageSettled | Linux, in the app |
| window closed: its pages hidden, shown again in the next | yes |  | app/src/pages.rs:454-480,530 | e2e browser (windowAgain) | Linux, in the app |
| states of open pages for a window opened later | yes | window reads the keeper directly | app/src/pages.rs:417 | e2e browser | Linux, in the app |
| preview progress: files counted, told every 10 | yes |  | beside.rs:1037; pane.rs:254 | pane.rs unit; live:a_page_reaches_a_run… | engine alone: Linux, macOS, Windows |
| failed script or stylesheet of a worker run said | yes |  | beside.rs:1030 | live:a_page_reaches_a_run… | engine alone: Linux, macOS, Windows |
| file inputs show the system picker (Chromium's own in Electron) | yes | its kinds (`accept`) come first and every file after, by Althar's words and list of types (web/src/accepts.rs) | web/src/web.rs chooses, gives_folder; web-view/src/lib.rs kinds_of; GPUI patch 99 | accepts.rs units; live:a_file_input_pressed… The picker itself: none | engine alone on Linux: not run on macOS or Windows since; the picker nowhere |
| page_state | yes | but see asleep row | driven.rs:528 | live:the_runtime_s_page_calls… | engine alone: Linux, macOS, Windows |
| page_open: guards, waits for load, offered to the window, words | yes |  | driven.rs opening | live:an_agent_drives…; e2e leadDrivesPage. The second wait and a sign-in that wakes: none | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_move, with no earlier/later page said | yes |  | driven.rs:389 | live:an_agent_drives…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_viewport | yes |  | driven.rs:417 | live:the_runtime_s_page_calls…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_snapshot, scope, limit, stale refs, still loading | yes |  | acting.rs:385; driven.rs:290 | acting.rs unit; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_screenshot at 1×: a Retina/HiDPI picture scaled down (all with scale > 1) | yes |  | acting.rs shooting | live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| whole-page screenshot; falls back to what shows, and says so, when drawn scaled or it fails | yes |  | acting.rs shooting | live:a_page_is_left_pictured_and_logged… (taken whole; the fallback: none) | engine alone on Linux: not run on macOS or Windows since |
| element screenshot; outlines removed first | yes | clip can reach beyond the viewport; same crop rule | acting.rs:414,434 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| click, double, right, middle; disabled / out of view / covered said | yes |  | acting.rs:491 | acting.rs units; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| hover | yes |  | acting.rs:533 | e2e leadDrivesPage | Linux, in the app |
| type: replace, clear, submit, ignored typing set, mask noted | yes |  | acting.rs:556 | live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| press key or chord | yes |  | acting.rs:641 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| scroll | yes |  | acting.rs:659 | none | nowhere |
| select options | yes |  | acting.rs:687 | none | nowhere |
| wait: takes the time asked for, however slow each look; "The page closed while waiting" | yes |  | acting.rs waiting; agent.rs until | live:an_agent_drives…; acting.rs unit | engine alone on Linux: not run on macOS or Windows since |
| evaluate: expression or statements, own world, 30 s | yes |  | acting.rs:784; agent.rs:157 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| dialog: action hears it, others held, answered in words | yes | answered through the helper, not CDP | driven.rs:442; acting.rs:261 | acting.rs unit; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| dialog the PERSON answers: page's focus emulation and touch put back | yes |  | beside.rs relax | none | nowhere |
| logs: console with where it came from, " (app.js:12)" | yes |  | beside.rs source_words | beside.rs says_the_line_of_the_file…; live:a_page_is_left_pictured_and_logged… | engine alone on Linux: not run on macOS or Windows since |
| logs: failed requests "GET url failed: …" / "answered 404 …" | yes | main-frame failures are "url: words" without the method | schemes.rs:258,315; beside.rs:1022 | live:a_page_reaches_a_run… (partly) | engine alone: Linux, macOS, Windows |
| "Meanwhile:" trouble counts only real failed requests | yes |  | beside.rs open_from | none | nowhere |
| calls on one page one at a time; queued ones dropped after the person used it | yes |  | driven.rs:299 | acting.rs units (yield); queue: none | its unit tests: Linux, macOS, Windows |
| stops while the person points | yes |  | driven.rs:282; acting.rs:287 | none | nowhere |
| "The lead is at work" line, 2.5 s fade, gone at once when the person acts | yes |  | beside.rs:633-654 | live:the_person_s_bar…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| no window open → said | yes | counts this computer's window only, not windows on other workspaces | driven.rs:626; app/src/pages.rs:424,530 | drive words only | its unit tests: Linux, macOS, Windows |
| Althar quitting → said | yes |  | driven.rs driven; app/src/main.rs quit | none | nowhere |

### browser/ipc.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| sender and argument checks, pins max 100 | not needed | no renderer or IPC |  |  |  |

### browser/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| runtime-ready: pages of tasks settled while Althar wasn't running are cleared | yes |  |  | none | nowhere |
| page call before pages are ready answered in words | yes |  | app/src/pages.rs hear | none | nowhere |
| screenshot request answered with picture or reason | yes |  | app/src/pages.rs:330 | e2e screenshots | Linux, in the app |
| settled message closes pages | yes |  | app/src/pages.rs:292 | live | engine alone: Linux, macOS, Windows |
| drivePage / takeScreenshot / listenAs test hooks | yes |  | app/src/pages.rs:360-373; page_hooks.rs | used by e2e | Linux, in the app |

### browser/screenshots.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| page drawn offscreen at the viewport, fonts and two frames waited for, 1×, title | yes |  | web/src/shots.rs:115 | live:a_screenshot_is_taken_offscreen…; e2e screenshots | Linux, in the app; engine alone: Linux, macOS, Windows |
| whole page to 16000px; element by selector with its three errors; fit | yes |  | shots.rs:191-240 | same live test; shots.rs units | engine alone: Linux, macOS, Windows |
| 30 s limit, in words | yes |  | shots.rs take | none | nowhere |
| page never followed off http(s); said | yes |  | schemes.rs; shots.rs take | live:a_shot_s_page_never_goes…; e2e screenshots. One that leaves as it settles: none | Linux, in the app; engine alone: Linux, macOS, Windows |
| canvas_look never reaches Althar's ports | yes | WebSockets by a SOCKS gate | web/src/gate.rs:50; schemes.rs:236 | gate.rs units; e2e screenshots | Linux, in the app |

### browser/screenshotWindow.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| nothing kept, no permission, no download, no window | yes | in-memory context per shot | web-helper/src/pages.rs:268; cef_page.rs:494 | live shot tests | engine alone: Linux, macOS, Windows |
| sound muted while drawing | yes | asked again as it loads: Chromium forgets it where it is muted before | shots.rs take; web-helper/src/cef_page.rs | live:a_page_muted_is_not_heard (skipped with no PulseAudio) | engine alone: Linux |

### browser/workerTunnels.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| one tunnel a run, per owner, closed with the last page | yes |  | web/src/tunnels/mod.rs:104,146 | tunnels units | its unit tests: Linux, macOS, Windows |
| secret goes only with the tunnel's own page or where Althar sent it (30 s) | yes |  | tunnels/mod.rs carries; schemes.rs on_before_browse; cef_page.rs `moved` | tunnels unit; live:a_page_reaches_a_run… | engine alone on Linux: not run on macOS or Windows since |
| every tunnel closed at quit | not needed | sockets go with the process | none explicit |  |  |

### browser/workerPreviewLoopback.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| loopback origin with secret, host, origin and path checks | yes | WebSocket known by an extra HttpOnly cookie | tunnels/loopback.rs:634 | loop:requires_the_secret… | its unit tests: Linux, macOS, Windows |
| 2 sockets, 3 s idle, 16 connections, 60 s to answer, 5 s head, 30 s body | yes |  | loopback.rs:30-40 | loop:passes_a_burst…, says_the_app_didnt_answer… | its unit tests: Linux, macOS, Windows |
| redirects and cookies kept on this origin; leaving said | yes |  | loopback.rs:172,191,208 | loop:requires_the_secret…, says_where_the_app_sent_it… | its unit tests: Linux, macOS, Windows |
| bodyless read retried once | yes |  | loopback.rs:713 | loop:tries_a_read_once_more…, tries_again_a_module… | its unit tests: Linux, macOS, Windows |
| WebSocket joined | yes |  | loopback.rs:906 | loop:joins_a_websocket…; live | engine alone: Linux, macOS, Windows |
| reason page in words, in light or dark | yes | dark depends on the colour scheme row below | loopback.rs:233 | loop:says_why… | its unit tests: Linux, macOS, Windows |
| older workspace: page read whole | yes | this computer's workspace is always the app's own release, which has the sockets | loopback.rs:731; app/src/tunnels.rs:137 | loop:reads_a_page_whole… | its unit tests: Linux, macOS, Windows |

### browser/workerPreviewTransport.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| sockets over the workspace connection, 32 KB pieces | yes |  | app/src/tunnels.rs:25,112-271 | app/src/tunnels.rs units (unix only) | its unit tests: Linux, macOS, Windows |

### browser/workerPreview.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| run's window for a workspace elsewhere: 1080×740, max 4, brought forward, confined to its run, nothing kept | yes | with no engine for the computer its window says so, which nobody has seen | app/src/previews.rs:85; web-helper/src/pages.rs:214 | live:a_preview_reaches_its_own_run…; e2e none | engine alone: Linux, macOS, Windows |
| closes with its workspace's window | yes |  | app/src/previews.rs:142; windows.rs:779 | none | nowhere |
| spared from language reload | not needed | no renderer reload |  |  |  |

## canvases

### canvases/views.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| page canvas beside a conversation, per-project profile, own origin | yes |  | web/src/canvases/shown.rs:66; app/src/pages.rs:926 | live:a_canvas_version_is_drawn…; e2e canvases | Linux, in the app; engine alone: Linux, macOS, Windows |
| only versions a window shows or is downloading are served, in their own project | yes |  | shown.rs:102,135 | shown.rs a_version_is_served_while_a_page_shows_it… | its unit tests: Linux, macOS, Windows |
| never reaches Althar's listeners, however named, sockets too | yes |  | web/src/gate.rs:157; schemes.rs:236 | gate.rs, live:no_socket_of_a_canvas…; e2e screenshots | Linux, in the app; engine alone: Linux, macOS, Windows |
| reaches the web as the project's network does (system proxy, PAC) | yes | PAC scripts run on Linux through pac.rs, elsewhere by the system | gate.rs:157; app/src/pages.rs:117-131 | gate.rs, pac.rs, net_tls.rs what_goes_through_comes_back_whole…; live:a_proxy_script…; e2e canvasProxy (linux, native only) | Linux, in the app; engine alone: Linux, macOS, Windows |
| permissions refused, downloads refused | yes | also lets canvases reach the local network when Chromium asks | cef_page.rs:581,641 | none | nowhere |
| link off its version: web link to the browser, else nowhere; frames of the web allowed | yes |  | rules.rs:94; schemes.rs:418 | canv:goes_on_within…; live:a_frame_of_a_canvas…; e2e canvases | Linux, in the app; engine alone: Linux, macOS, Windows |
| pop-ups to the browser | yes |  | cef_page.rs:493; web-view/src/lib.rs:482 | none | nowhere |
| light or dark as Althar's own setting (nativeTheme) for canvases, tokens.css and pages beside | yes |  |  | live:the_person_s_bar… (a page beside, the same way) | engine alone on Linux: not run on macOS or Windows since |
| "shown" (version seen) only for a load that didn't fail (no ≥400) | yes |  | web-view/src/canvas.rs:93 | shown.rs a_page_is_seen_once_a_load…; live:a_canvas_whose_load_failed_isnt_seen… | engine alone: Linux |
| picture kept 1.8 s after drawing, 640 wide, JPEG 80, once a version | yes | taken from the drawn frame; not skipped if the window covers it (nothing covers it) | app/src/stills.rs:16-60 | stills.rs unit; e2e boards | Linux, in the app |
| picture not kept if the page loaded again or shows another version | yes |  | stills.rs:60 | none | nowhere |
| ground of boards started each load, laid out as it was; locale; news heard | yes |  | web/src/canvases/ground.rs:184,346 | live:a_canvas_of_boards_is_laid_out…; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| view, page, board, zoom, tool changed from the window (`change`) | not needed | nothing calls it in either app: controls are on the ground | ground.rs:404 |  |  |
| pins on parts, found again, outline cleared | yes |  | ground.rs:423,451,486; app/src/pages.rs:1280-1318 | live:a_canvas_of_boards…; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| part pointed at: crop + place | yes |  | ground.rs:265 | ground.rs a_crop_is_taken_smaller…; live; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| keyboard back to the window for the comment | yes | comment box takes focus itself | window/src/features/canvases/view.rs:368 | e2e boards | Linux, in the app |
| boards' chip (title, Comment, close) | yes | set when the view is made | ground.rs:437; app/src/pages.rs:937 | e2e boards | Linux, in the app |
| page canvas's chip drawn inside the page (chip.ts) | not needed | window draws its own chip over the page | window/src/features/canvases/view.rs (CanvasPanelChip) |  |  |
| reload in the artifact's room | yes |  | web-view/src/canvas.rs:138; app/src/pages.rs:1276 | none directly | nowhere |
| still, cover | not needed | drawn in the window |  |  |  |
| middle button pans boards from anywhere | yes | distance by place in the page, not on the screen | web/src/canvases/pan.rs:62; web-view/src/lib.rs:584 | canv:is_kept_from_its_pages…; e2e boards | Linux, in the app |
| deleted canvas's storage goes | yes |  | shown.rs:159; app/src/pages.rs:1030 | live:a_canvas_version_is_drawn… (forget) | engine alone: Linux, macOS, Windows |

### canvases/serve.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| files by manifest digest, headers, ground page, print page, tokens, 404/405 | yes | always asked as GET | web/src/canvases/serve.rs:76 | canv:are_served…, serve_althar_s_print_document… | its unit tests: Linux, macOS, Windows |

### canvases/tokens.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| tokens.css, light with dark by scheme | yes | effect depends on the colour scheme row | web/src/canvases/tokens.rs:9; app/src/pages.rs:74 | canv:are_the_kit_s_light_set… | its unit tests: Linux, macOS, Windows |

### canvases/boards.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| boards read from canvas.json; ground asks and answers checked | yes | ground_change_of, ground_pins_of and ground_part_of are used by tests only (no IPC) | web/src/canvases/boards.rs:234-452 | canv:loads_althar_s_own_empty_page…, takes_from_the_window… | its unit tests: Linux, macOS, Windows |

### canvases/ipc.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| sender/argument checks, SVG ≤ 4 MB | not needed | no IPC; the native app draws the mermaid SVG itself |  |  |  |

### canvases/download.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| source, SVG, PNG, PDF, files, each kind's own; words for each refusal | yes |  | web/src/canvases/drawn.rs:110; app/src/pages.rs:1050 | live:a_canvas_and_a_board_of_it_download…; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| save dialog in Downloads, with the kind's file filter | yes | the extension is added where the person leaves it out | app/src/pages.rs:1146 | pages.rs a_download_saved_under_a_name…; e2e boards, boardDownload (dialog answered by a hook) | Linux, in the app |
| folder dialog opens at Downloads, can create folders | yes |  | app/src/window_host.rs:260 | e2e boards (hook) | Linux, in the app (the dialog answered by a hook) |
| staged write, failed one replaces nothing; folder removed on failure | yes |  | drawn.rs:357,374 | live download test (success) | engine alone: Linux, macOS, Windows |
| page 1440 wide, 20000 tall; SVG at 2× clear background, ≤25 MP; 30 s | yes |  | download.rs; drawn.rs:501-590 | live; cdl | engine alone: Linux, macOS, Windows |
| one board PNG/JPG at 1–3×, PDF, own SVG, @2x names | yes |  | drawn.rs:206; download.rs:105; app/src/pages.rs:1118 | cdl:*; live; e2e boardDownload | Linux, in the app; engine alone: Linux, macOS, Windows |
| its button told how it went | yes |  | ground.rs:493 | e2e boardDownload | Linux, in the app |

### canvases/downloadFiles.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| safe names, device names, reserved folders, distinct board names, print document | yes |  | web/src/canvases/download_files.rs:40-200 | cdl:makes_labels_safe…, reserves_a_new_folder…, plans_a_png…, puts_each_board… | its unit tests: Linux, macOS, Windows |

## files

### files/heic.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| HEIC/HEIF photo made a JPEG with /usr/bin/sips, 20 s, 64 MB (mac) | yes |  |  | places/heic.rs, a real photo on a Mac among them; e2e mustWork "an iPhone’s photo opens as a picture…" (a Mac) | its unit tests on Linux, with a stand-in for sips; a Mac’s once native-ci runs it |
| elsewhere a photo opens in its own app (win/linux) | yes |  | window/src/shared/files/shown.rs:67; own_app.rs | files_viewer.rs | its unit tests: Linux, macOS, Windows |

### files/serveFile.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| thread file shown from its workspace, read in 2 MB pieces | yes | A picture is held whole, up to 64 MB; anything else is read as the page reads it | window/shared/files/viewing.rs; web/viewer.rs; web-helper/schemes.rs | ut:viewer.rs; web-helper/live.rs; viewer.spec | Linux, in the app |
| ranges, 206/416, nosniff, no-store, strict policy | yes | served from the local copy | web/src/viewer.rs:119,135 | viewer.rs units | its unit tests: Linux, macOS, Windows |
| file changed as read, gone, too large, away: said | yes | too large: 64 MB for pictures natively read (Electron has no such cap) | viewing.rs:131,175,209 | e2e viewer (broken file) | Linux, in the app |
| .mov served as video/mp4 so Chromium plays it | yes | Its H.264 still doesn't play: below | web/viewer.rs | ut:viewer.rs | its unit tests: Linux, macOS, Windows |
| mp4/H.264, AAC m4a play | no | CEF's standard build has no H.264, HEVC or AAC (web/src/lib.rs:43, docs/research/native-gates.md:142) |  | live and e2e viewer play wav only |  |
| file before a change, sent file by name, canvas version's entry | yes |  | viewing.rs:249; app/src/pages.rs:1000 | files_viewer.rs; e2e viewer | Linux, in the app |

### files/viewerCode.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| viewer's bundle served by name, no way out of its folder | yes |  | web/src/viewer.rs:193 | viewer.rs:serves_the_viewer…; live:a_file_is_shown_in_the_viewer… | engine alone: Linux, macOS, Windows |

### files/fileAddress.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| althar-file / althar-viewer addresses | not needed | addresses are built and tested but the native viewer reads by FileAsked / path; `as=jpeg` is therefore never honoured | window/src/shared/files/address.rs:65,80 |  |  |

## computer

### computer/ipc.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Althar's own window reads the sessions, allows/declines, pauses/resumes/stops | yes |  | shell/computer/sessions.rs:452 (set app/computer.rs:197) | wt:computer_card; ut:sessions.rs; computerUse.spec | Linux, in the app |
| Only this computer's main frame may control it; task id shape checked | not needed | IPC sender check; same process |  |  |  |
| Runtime calls: invalid one refused, duplicate id ignored, cancel, turn-ended, reply unless called off | yes |  | shell/computer/channel.rs:54,77,111; app/computer.rs:232 | ut:sessions.rs, calls.rs; computerUse.spec | Linux, in the app |

### computer/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Available: mac/win always; Linux with DISPLAY or WAYLAND_DISPLAY; ALTHAR_TEST_COMPUTER=1 stand-in | yes |  | app/computer.rs:58,110 | computerUse.spec | Linux, in the app |
| canAsk: not quitting and a window on this computer's workspace is open | yes |  | app/computer.rs:101,173 | e2e computerUse | Linux, in the app |
| Whole display shared on Linux only with one display (linux) | yes |  | app/computer.rs:105 | ut:the_display_stays_shut_where_it_cant_be_shared | its unit tests: Linux, macOS, Windows |
| mac Screen Recording / Accessibility grants read, named when missing (mac) | yes |  | shell/computer/away.rs:137; sessions.rs:239 | ut:the_systems_grants_it_lacks_are_said_rather_than_asking_the_person | its unit tests: Linux, macOS, Windows |
| Protected windows = Althar's visible, unminimized windows | yes | Wayland never says a window is minimized | app/computer.rs:149-156 | ut:display.rs | nowhere |
| An ask opens its thread in Althar's window | yes |  | app/computer.rs:209; app/windows.rs:271 | computerUse.spec | Linux, in the app |
| Runtime gone → all stop; task settled → its session stops | yes |  | app/here.rs:101; app/computer.rs:245 | e2e mustWork "a runtime that goes leaves nothing using the computer" | Linux, macOS and Windows, in the app |
| Screen locked → all stop | yes | Polled each second while a session exists, not an event; Linux reads logind LockedHint | shell/computer/away.rs; sessions.rs:738 | ut:away.rs | its unit tests: Linux, macOS, Windows |
| Another user's session takes the screen → stop (mac (native: all)) | yes | Also on Linux and Windows (Electron: mac only); polled | shell/computer/away.rs | ut:away.rs | its unit tests: Linux, macOS, Windows |
| Computer sleeps → stop | yes | Windows registration comes with GPUI's own on_system_wake (vendor/gpui/src/app.rs:1258) | app/computer.rs:221 | none | nowhere |
| Display added/removed/metrics changed → stop (linux X11) | yes |  | app/computer.rs:225 | screens.rs a_monitor_that_comes_is_counted_and_told_of (asked for by hand, on Xvfb) | Linux, on an X server |
| Cmd/Ctrl+Shift+Esc from anywhere stops all | yes | On Wayland, where Electron has none (it asked a stand-in portal for nothing), the desktop's GlobalShortcuts portal is asked once an agent first uses the computer, as the desktop may ask the person; without that portal there is none, said in main.log | app/hotkey.rs; shell/computer/stop_key.rs | ut:hotkey.rs; ut:stop_key.rs (on a bus of its own) | its unit tests: Linux, macOS, Windows; the portal's by hand, in the app under sway with a stand-in portal |
| Last window closed / quitting → stop, saying why | yes |  | app/windows.rs:795; app/main.rs:1187 | e2e inTray "Closing the last window into the tray stops computer use…" | Linux, in the app |

### computer/display.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Keys/typing to the display held while Althar is in front, but system chords; points on Althar or the menu bar refused; needs a screenshot first; scaling; drag box | yes | Extra: refuses where the window thread doesn't answer in 2 s | shell/computer/display.rs:77 | ut:display.rs (4) | its unit tests: Linux, macOS, Windows |

### computer/sessions.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Limits: ask 150 s, idle 5 min, 12 sessions, one call a task | yes | Expiry checked each second | shell/computer/sessions.rs:25-27,705 | ut:sessions.rs | its unit tests: Linux, macOS, Windows |
| One yes a turn; ids kept across requests; summary JSON | yes |  | shell/computer/sessions.rs:349,327,869 | ut:sessions.rs; computerUse.spec | Linux, in the app |
| App named by id/name/bundle id/path; near names on failure (5, 2 edits) | yes |  | shell/computer/sessions.rs:370,406 | ut:sessions.rs; computerUse.spec | Linux, in the app |
| App held by one task; display input holds all; foreground arbitration | yes |  | shell/computer/sessions.rs:432-449,1094-1125 | ut:an_app_is_one_tasks_until_its_turn_ends, input_to_the_whole_display_takes_every_app | its unit tests: Linux, macOS, Windows |
| Take over / resume / stop / cancel; refused while a driver is still closing | yes |  | shell/computer/sessions.rs:617-701 | ut:sessions.rs; wt:computer_card | its unit tests: Linux, macOS, Windows |
| Observe and evidence, preview picture, "Opening…" taken back | yes |  | shell/computer/sessions.rs:1041,503 | ut:sessions.rs; computerUse.spec | Linux, in the app |

### computer/worker.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Driver process per session, 20 s a call, desktop env allow-list, its output drained, restarted after exit | yes | Node process rather than utilityProcess; also passes SYSTEMDRIVE, USERNAME, COMSPEC; a start failure is said | shell/computer/worker.rs:21-269 | ut:worker.rs (unix) | its unit tests: Linux, macOS, Windows |

### computer/testNative.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Tests' stand-in desktop | yes |  | shell/computer/fake.rs | computerUse.spec | Linux, in the app |

## diagnostics

### diagnostics/crashReports.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| $exception only: masked, 20 crashes + 10 handled, once each, fatal/error, field allow-list, twice retried, stops with the switch | yes |  | shell/diagnostics/crash_reports.rs:60-645,711 | ut:crash_reports.rs; crashReports.spec; crashes.spec | Linux, in the app |
| Error's causes (up to 5) and frames sent | yes | A panic has no causes. A development build's frames are by file and line; a packaged one's by how far into the program each is (`althar-native+0x…`), as it carries no symbols; `scripts/package/symbols.ts` names them from those packaging keeps beside the build | shell/diagnostics/crash_reports.rs:241; crashes.rs | ut:crashes.rs, crash_reports.rs sends_a_packaged_panic_s_stack…; crashReports.spec | Linux, in the app; a packaged one's its unit test |
| Process gone badly (crashed, oom, abnormal-exit, launch-failed, integrity-failure) reported | yes | By how each process of the app's exited: the runtime, speech, computer use and the pages' helper. No `oom` or `integrity-failure`, which only Chromium tells apart | shell/diagnostics/processes.rs | ut:processes.rs, crash_reports.rs | its unit tests: Linux |
| "Runtime keeps stopping" report | yes |  | shell/services.rs:440 | ut:services.rs (log line) | its unit tests: Linux, macOS, Windows |
| Native crash said once next launch; remembered in desktop.json even with the switch off; at most 200 | yes | Accepted: a marker, not a minidump. Electron's minidump never left the computer and only its being there was said, so the person and the report have the same. Of the app's own process; its helpers' crashes are said at once (processes.rs). An abort on Windows, which no program can hear of itself, leaves none. Electron's old dumps still read | shell/diagnostics/crash_reports.rs:825; crashes.rs | ut:crash_reports.rs, crashes.rs; crashReports.spec | Linux, in the app |

### diagnostics/crashes.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Hides project/repository names, asked of the runtime (2 s), learned names kept | yes |  | shell/services.rs:250-261; crash_reports.rs:458 | report/store.rs; e2e crashReports (runtime up) | Linux, in the app, with the runtime up |
| The window's own uncaught errors/rejections reported | yes | A panic of the window's, process "main". It ends the press, the task or the frame it was in and Althar goes on (GPUI patch 167); a window that can't be drawn opens again where it was, and says so where it can't be then either. A report that couldn't go is said by the next launch | shell/diagnostics/crashes.rs; app/windows.rs `panicked` | ut:gpui panics.rs, crashes.rs keeps_a_panic…; broken.spec | Linux, in the app |
| Waits for prefs+install; release key; DO_NOT_TRACK; ALTHAR_FAKE_POSTHOG | yes |  | shell/diagnostics/posthog.rs:41; preferences/mod.rs:488 | crashReports.spec | Linux, in the app |

### diagnostics/lag.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Every 5 s logs main thread lateness over 100 ms (max/p99/mean) | yes | Sampled every 50 ms by timer, not a histogram | shell/diagnostics/lag.rs; app/main.rs:1332 | ut:lag.rs | its unit tests: Linux, macOS, Windows |

### diagnostics/lag.ts, logs.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Window's slow frames and presses in main.log ("Long frame in the window", "Slow press…", "More…") | yes | Accepted: the engine says how long each took (GPUI patches 89, 103), a press by its event and the role of what it was on. A frame doesn't say what held it: Electron named the script, and there are none | app/slow_frames.rs; window/shared/window/frames.rs | ut:app/slow_frames.rs; wt:window_frames; GPUI's own | Linux, in the app |

### diagnostics/launch.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| "Startup" stages with elapsed, duration, window id | yes | `port-handed-over` and `port-received` are one moment here, said as the second; no `first-projects` or `first-route`, as a window reads its place as it draws | shell/diagnostics/launch.rs; services.rs; app/here.rs; app/windows.rs | ut:launch.rs; startup.spec | Linux, in the app |
| First screen releases background work and tells the runtime; also at login or with no window | yes |  | app/main.rs:448; app/windows.rs:367,797 | ut:launch.rs; startup.spec | Linux, in the app |
| Keeps V8 compiled code 5 s after first screen | not needed | No JS in the app; the runtime still gets compile_cache (app/places.rs:125) | none for the app |  |  |
| Login item from a packaged app only; opened at login → no window (mac, win) | yes | Differences under loginItem.ts | shell/preferences/login.rs:33; app/main.rs:293 | ut:login.rs | its unit tests: Linux, macOS, Windows |

### diagnostics/logs.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| main.log: logfmt, 1 MB, 4 kept, a week, lines cut at 4,000 | yes |  | shell/diagnostics/logs.rs | ut:logs.rs; report.spec | Linux, in the app |
| "Althar started" with version, os, release, arch, packaged, pid (win) | yes | `native=true` for electron’s version | shell/diagnostics/logs.rs:410 | services.rs | its unit tests: Linux, macOS, Windows |
| Uncaught errors in main.log with stack | yes | In a packaged build, which is stripped, the stack is each place in the program by its offset | shell/diagnostics/crashes.rs | ut:crashes.rs, services.rs | its unit tests: Linux, macOS, Windows |
| "A process of Althar's stopped" (type, name, reason, code) | yes | The pages' helper stands for Electron's page, GPU and network processes | shell/diagnostics/processes.rs | ut:processes.rs | its unit tests: Linux |
| "Althar quitting" as quitting begins | yes |  |  | none | nowhere |
| runtime.log: stamped, stderr tagged, 2 MB, 4 kept | yes | In development all of it goes to stderr, as the app's stdout is its test driver's | shell/runtime/log.rs, on diagnostics/logs.rs | ut:log.rs; report.spec, startup.spec | Linux, in the app |

### diagnostics/usage.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| app_opened (launch, install), update_installed; needs prefs, DO_NOT_TRACK | yes |  | shell/diagnostics/usage.rs:341 | ut:usage.rs; usage.spec | Linux, in the app |
| app_window_opened once a day, as a window shows or comes forward | yes |  | shell/diagnostics/usage.rs:405; app/windows.rs:228,434 | usage.spec | Linux, in the app |
| Welcome's steps, tries and completion, once each, this computer's window only | yes |  | app/window_host.rs:378 | ut:usage.rs; usage.spec | Linux, in the app |

### diagnostics/usageData.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Event/property allow-list; "other" for unknown agents; switch re-asked per attempt; kept install id | yes |  | shell/diagnostics/usage.rs:88,249,288 | ut:usage.rs, posthog.rs; usage.spec | Linux, in the app |

### diagnostics/usageData.ts (WorkspaceUsageEvent)

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| home_pairing, home_ssh_check, home_wsl_check, home_connection sent | yes |  | client/elsewhere/controller.rs:121,138,567,629,912,955 | none by name; e2e usage | nowhere |

### diagnostics (net.fetch)

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| PostHog/reports/updates go through the system's proxy (mac, win, linux KDE/PAC) | yes | Of several proxies said the first that answers is taken, and one that didn't is tried last for five minutes, as Chromium had it. One that asks is signed in to as the system's account (Negotiate; NTLM on Windows). A Linux desktop's script is run by the engine, so by none until it is downloaded | shell/net.rs; shell/net_sign_in; shell/system/proxies | ut:net.rs, net_sign_in, proxies | its unit tests: Linux, macOS, Windows |

## logs

### logs/mask.ts (used here)

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Secrets, emails, home paths, names, user, device hidden | yes |  | shell/diagnostics/mask.rs | ut:mask.rs (4); report.spec | Linux, in the app |

## places

### places/windowFolder.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Window folder: &lt;ALTHAR_PROFILE>/window, else appData/@althar/desktop | yes |  | app/places.rs:100-116 | ut:app/places.rs | its unit tests: Linux, macOS, Windows |
| Where compiled code is kept, none if appData can't be named | yes | For the runtime only | app/places.rs:125 | ut:app/places.rs | its unit tests: Linux, macOS, Windows |

### places/attachments.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| File/folder measured (50 MB, 2,000 files) and granted; too_large, too_many_files, unreadable | yes |  | shell/places/attachments.rs:32; app/window_host.rs:548 | ut:attachments.rs; wt:composer_adding; files.spec | Linux, in the app |
| Files copied in the file manager and pasted (linux) | yes | by the kit’s own patch of GPUI, from another session | kit-composer/src/composer/added.rs | files.spec (puts paths on the clipboard itself, so doesn't catch it) | not looked at here |
| A pasted picture file comes with its bytes, to go as an image (linux) | yes | Read by its path, as a dropped one is | app/window_host.rs | wt:composer_adding, items_images; e2e mustWork "a picture’s file copied…", "a screenshot pasted…" | Linux, in the app |

### places/savePicture.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Original saved: safe name, extension by bytes, starts in Downloads, written aside then renamed | yes |  | app/save_picture.rs | ut:save_picture.rs; savePicture.spec | Linux, in the app |
| A picture the window holds itself (`data:`: latest frame of computer use) saved | yes |  | app/save_picture.rs | ut:save_picture.rs | its unit tests: Linux, macOS, Windows |
| Works in a window on another workspace | yes |  | app/elsewhere_host.rs | none | nowhere |

### places/storage.ts, places.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Profile, logs, task folders shown by path; one opened in the file manager, or why not | yes |  | app/window_host.rs; shell/system/open.rs | ut:open.rs; about.spec (draws About) | Linux, in the app |

### places/taskFolders.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Pick checked: gone, link, unwritable, profile, toolchains, repository, holds files; Althar subfolder and mark | yes | Windows "unwritable" goes by the read-only attribute | shell/places/task_folders.rs:161-249 | ut:task_folders.rs; wt:settings_task_folders; taskFolderPlace.spec | Linux, in the app |
| Chosen folder missing/unwritable → default meanwhile; free space; earlier places and counts (5); crumbs | yes | Disk total not carried (unused by the renderer) | shell/places/task_folders.rs:254-345,401 | ut:task_folders.rs; wt:settings_task_folders | its unit tests: Linux, macOS, Windows |

### places/places.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| ALTHAR_WORKTREES > chosen > default; Flatpak beside the profile, no other offered | yes |  | app/places.rs:78-98; app/main.rs:342 | ut:app/places.rs, task_folders.rs | its unit tests: Linux, macOS, Windows |
| Changes in order, kept, runtime told, logged | yes |  | shell/places/task_folders.rs:490; app/task_folders.rs:65 | ut:task_folders.rs; taskFolderPlace.spec | Linux, in the app |
| Picker opens at the current place's parent, with title and message | yes | GPUI patch 87. The title shows on Linux and Windows, the message on a Mac, as Electron's | app/task_folders.rs | none | nowhere |
| Shows the folder, failing where it is gone | yes |  | app/task_folders.rs:117 | none | nowhere |

### places/locations.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Profile: ALTHAR_PROFILE, Application Support, XDG_DATA_HOME; Charrette's where only it is there | yes |  | app/places.rs:53 | ut:app/places.rs | its unit tests: Linux, macOS, Windows |

### places/pictures.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Store pictures by digest; 1120 px copies kept beside; only the four kinds; 404 otherwise | yes | HTTP headers dropped (not needed); JPEG quality 88, not 85 | shell/places/pictures.rs:135-213; app/pictures.rs:88 | ut:pictures.rs, app/pictures.rs; evidencePictures, shownPictures, sentPictures specs | Linux, in the app |
| A remote workspace's picture fetched, its digest checked, kept once in a store of its own | yes |  | app/pictures.rs:116,135,169 | ut:app/pictures.rs | its unit tests: Linux, macOS, Windows |

### places/pictureAddress.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| althar-picture://shot/&lt;digest>[?w=1120] only | yes |  | shell/places/pictures.rs:135 | ut:pictures.rs | its unit tests: Linux, macOS, Windows |

### places/folders.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Pick a project's or account's folder, granted | yes |  | app/window_host.rs | wt:accounts_sign_in, start_first_project | its unit tests: Linux, macOS, Windows |
| Several folders; where a new repository goes; clone place and another | yes |  | app/window_host.rs | wt:new_project; newProject, newRepository, cloneInto specs | Linux, in the app |
| WSL folder known by its grant (win) | yes |  | app/window_host.rs | wt:new_project_wsl_folder | its unit tests: Linux, macOS, Windows |
| Dropped folder granted, only a folder | yes |  | app/window_host.rs:466 | wt:start_first_project | its unit tests: Linux, macOS, Windows |
| Repositories found, by stable id, granted only if still the one | yes |  | shell/places/repositories.rs:175,257; app/window_host.rs:577 | ut:repositories.rs; firstRun, newProject specs | Linux, in the app |
| mac Files & Folders settings opened (mac) | yes |  | app/window_host.rs:456 | none | nowhere |

## preferences

### preferences/loginItem.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Offered on mac and Windows; `--hidden` on Windows; mac's own word (mac, win) | yes | mac needs SMAppService (macOS 13+), an error below that. On Windows it is the very switch Electron's Althar turns on | shell/preferences/login.rs | ut:login.rs; scripts/moves/login.ts, against the shipped Electron on Windows | the system's own word: macOS, Windows, on CI |

### preferences/crashConsent.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Pauses as the switch is pressed; only the latest write resumes; DO_NOT_TRACK 1/true/yes | yes |  | shell/preferences/consent.rs | ut:consent.rs (6); crashReports.spec, usage.spec | Linux, in the app |

### preferences/appPreferences.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| 24 keys, starts and checks; folder keys only by their own control | yes |  | shell/preferences/mod.rs:126-240 | ut:preferences/mod.rs | its unit tests: Linux, macOS, Windows |

### preferences/heldPreferences.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Change kept then acted on (login item, awake, badge, load, command line, appearance, language) | yes | keepWorkingOnClose is read where used | app/window_host.rs:633; shell/services.rs:608 | wt:settings_preferences; language.spec | Linux, in the app |

### preferences/heldPreferences.ts, claimOnce.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| "Workspaces are experimental" said once a profile | yes |  | shell/preferences/mod.rs:457; app/main.rs:818 | ut:claim.rs | its unit tests: Linux, macOS, Windows |

### preferences/featureFlags.ts, heldFeatureFlags.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Off in a package; changed only from source; kept; runtime told; relays off | yes | an unpackaged release build has them off, unless it has the tests' hooks: from source is a debug build | shell/preferences/flags.rs; app/window_host.rs:848; app/main.rs:198 | ut:flags.rs; featureFlags.spec | Linux, in the app |

### preferences/language.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Setting else system's; ALTHAR_LOCALE, ALTHAR_OFFER_PSEUDO in test builds | yes | Linux reads LANGUAGE/LC_ALL/LC_MESSAGES/LANG | shell/preferences/language.rs; app/main.rs:1279 | ut:language.rs; wt:window_language; language.spec | Linux, in the app |
| New language: menu, runtime, windows made again; previews and shots spared | yes |  | app/windows.rs:414 | language.spec | Linux, in the app |

### preferences/preferences.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| desktop.json written whole, a key at a time; damaged file turns usage, crash reports and command line off | yes |  | shell/preferences/file.rs:235; mod.rs:320 | ut:file.rs, mod.rs; e2e mustWork "opens on a damaged file of preferences…" | Linux, macOS and Windows, in the app |

## report

### report/reports.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Opens from Help and from what went wrong, one a window; closed with its window | yes |  | shell/report/mod.rs:220; app/window_host.rs:872 | wt:around; ut:report/mod.rs; report.spec | Linux, in the app |
| Screenshot of the asking window before the dialog (linux (window choice: all)) | yes | the window in front, else the first, rather than the one that asked; after 300 ms | app/window_host.rs:873-879; app/picture.rs | report.spec (its picture on X11, with no compositor) | Linux, in the app, on X11; not on Wayland |
| PNG over 3.5 MB goes as JPEG (Worker takes 4 MB); preview at 720 px | yes | its preview is as large as what goes | app/window_host.rs:346 | window_host.rs | its unit tests on Linux alone since |
| 96 KB of main, runtime, agents logs; runtime facts within 8 s; install id | yes |  | shell/report/mod.rs:159 | ut:report/mod.rs; report.spec | Linux, in the app |
| System named as people do ("macOS 26.5", "Windows 10.0.…") (mac, win) | yes |  | shell/services.rs:171 | none | nowhere |
| Checks text, 20,000 chars, email; email kept in reportEmail; problem_reported counted | yes |  | shell/report/bundle.rs:84; mod.rs:281; services.rs:332 | ut:bundle.rs, mod.rs; report.spec | Linux, in the app |

### report/bundle.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Worker's JSON v1, 40 last errors of 500 chars, masked, readable text | yes | app.electron is "native" (the saved text reads "Electron native") | shell/report/bundle.rs | ut:bundle.rs; report.spec | Linux, in the app |

### report/facts.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Runtime facts checked; ten agents, those here first | yes |  | shell/report/facts.rs:113,148 | ut:facts.rs | its unit tests: Linux, macOS, Windows |

### report/mainFacts.ts, facts.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Without the runtime: migrations, names to hide and agents' versions read by main (SQLite read-only, CLI versions, adapters) | yes | read by the Node Althar ships: the store by a script of the app's, the agents by the desktop's own code, built beside the runtime |  | report/store.rs, report/mod.rs | its unit tests: Linux, macOS, Windows |

### report/deliver.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Posts the form in 30 s; 429 and refusals worded; https or local only; /reports added; ALTHAR_REPORT_URL/EMAIL | yes | Proxy as noted | shell/report/deliver.rs:28,59,89; services.rs:182 | ut:deliver.rs, report/mod.rs; report.spec | Linux, in the app |
| No Worker: zip in Downloads, shown, mail opened | yes |  | shell/report/deliver.rs:128-240; mod.rs:310 | ut:deliver.rs, mod.rs | its unit tests: Linux, macOS, Windows |

### report/zip.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Small deflated zip | yes |  | shell/report/zip.rs | ut:zip.rs | its unit tests: Linux, macOS, Windows |

## system

### system/sounds.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| mac's alert sounds listed, one played (mac) | yes |  | shell/system/sounds.rs:12,38 | ut:sounds.rs | its unit tests: Linux, macOS, Windows |
| "default" plays the system's beep (win) | yes |  | shell/system/sounds.rs:56 | none | compiled for a Mac and Windows; runs there in native-ci |

### system/clipboard.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| A token alone: 20-400 chars, 7 prefixes, one word | yes |  | shell/system/clipboard.rs:19; app/window_host.rs:624 | ut:clipboard.rs; wt:connections_walk | its unit tests: Linux, macOS, Windows |

### system/sealing.ts, keyring.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Secrets sealed as Electron's safeStorage; no plain-text fallback; keyring named when missing (mac, win, linux) | yes | A failed open also marks `keyring: true`, with the portal's words (Electron off the portal: error + unreadable only). What the Electron app sealed opens here, and the other way round | shell/system/sealing.rs, oscrypt.rs; services.rs:367 | ut:sealing.rs, oscrypt.rs; shell/tests/workspaces_credentials.rs; scripts/moves/sealing.ts against the shipped Electron | both apps sealing for each other: Linux, macOS and Windows, on CI |

### system/keyring.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Flatpak: seals with the Secret portal's per-app key (v12), session keyring as fallback (linux Flatpak) | yes | waits for a native Flatpak: that a real portal's key opens what Electron's Flatpak sealed. The key and the seal's layout are held to Chromium's source by fixed vectors | shell/system/sealing.rs:171 | oscrypt.rs makes_a_flatpaks_key…; sealing.rs a_flatpak_seals…; secret_portal.rs (2, on a bus of their own) | Linux, on a session bus whose portal is a test |
| Chooses gnome-libsecret on unrecognised desktops, KDE, Flatpak; honours --password-store (linux) | not needed | Chromium switches; native asks the Secret Service, and KWallet where the person says so | shell/system/sealing.rs:254 |  |  |
| Remote connection keys sealed the same way, own words | yes |  | shell/system/sealing.rs:100 | ut:sealing.rs; shell/tests/workspaces_credentials.rs | its unit tests: Linux, macOS, Windows |

### system/sessionBus.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Own D-Bus connection that holds the computer awake (linux) | yes | zbus instead of hand-written wire format | shell/attention/bus.rs:318-560 | ut:bus.rs | its unit tests: Linux, macOS, Windows |

### system/dictation.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Microphone state and asking (mac once; Windows' privacy; Linux granted) | yes |  | shell/dictation/microphone/desktop.rs; pulse.rs; mod.rs:106 | ut:dictation/mod.rs; wt:settings_dictation; dictation.spec | Linux, in the app |
| Speech process: started on need, idle 10 min, died mid-download said, busy on remove, 5 s exit wait | yes | A download that can't start clears `downloading` | shell/dictation/speech.rs | ut:speech.rs; dictation, looseDictation, realDictation specs | Linux, in the app |
| Download, cancel, remove, prepare, transcribe; every window hears | yes |  | shell/dictation/mod.rs:166-215 | ut:mod.rs, speech.rs; wt:dictation_live, dictation_voice; dictation.spec | Linux, in the app |
| System's microphone and sound settings (mac, win) | yes |  | shell/dictation/mod.rs:25,210 | ut:each_system_opens_its_own_settings_and_linux_none | its unit tests: Linux, macOS, Windows |
| Web permissions: audio and clipboard write only | not needed | The window is no web page (web content's own is crates/web) |  |  |  |
| Stopped as Althar quits | yes |  | app/dictation.rs:41; app/main.rs:1186 | none | nowhere |

### system/appIcons.ts, appIcon.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| 12 icons; Christmas's until 15 Jan 2027; Cobalt otherwise; kept in desktop.json (mac) | yes |  | shell/system/icons.rs | ut:icons.rs; christmasIcons.spec (mac) | its spec has run on Linux alone |

### system/system.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Icon on the Dock at start and as chosen; Cobalt the moment a season ends (mac) | yes |  | app/main.rs:1139; app/dock.rs:77; app/window_host.rs:755 | dock.rs a_seasons_icon_gives_way…, appkit_reads_every_icon (mac); christmasIcons.spec (mac) | compiled for a Mac; runs there in native-ci |
| An editor's own icon, by id, in Settings › Editor (mac (where bundles exist)) | yes |  | window/features/settings/sections_view.rs:292 (`picture: None`) | editor_icons.rs an_editor_is_found_in_either_folder…, finder_draws_its_own_icon… (mac) | compiled for a Mac; runs there in native-ci |

### Chromium's own: spelling

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| The red line under a wrong word, in the composer and every field without `spellCheck={false}`, from when it is first focused; no menu, as Electron has none. A path, a link and code are words too, as in Electron | yes | On Linux with the Hunspell dictionaries installed, in the system's languages; without one for any of them there is no line, where Electron downloaded its own. Nothing is downloaded and nothing shipped | shell/spelling; app/spelling.rs; kit/spelling.rs; patches 176, 180 | ut:spelling/mod.rs, hunspell.rs; kit spelling.rs a_field_is_checked_once_it_is_focused; gpui's a_spelling_marks_wave_is_where_chromium_puts_it | Linux, in the app, with an English dictionary; the line beside Chromium's; the Mac's and Windows' checkers type-checked for them, nowhere run |

## updates

### updates/updates.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| None/checking/downloading/ready/failed; window told only of ready; restart only with no work, 1 s settle; failure said | yes |  | shell/updates/mod.rs:28-270 | ut:updates/mod.rs (5) | its unit tests: Linux, macOS, Windows |

### updates/updater.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| First check 10 s after the first screen, then every 4 h; ALTHAR_UPDATE_FEED local only | yes | updater-start/updater-done not logged | shell/updates/mod.rs:275; feed.rs:117 | ut:feed.rs, updater.rs | its unit tests: Linux, macOS, Windows |
| mac: signed as the running app, put in place; installs on quit or restart (mac) | yes | Own codesign/ditto rather than Squirrel; refuses under AppTranslocation or an unwritable folder; swapped at quit | shell/updates/install.rs:202,239,263 | ut:install.rs | its unit tests: Linux, macOS, Windows |
| Windows: NSIS run silently at quit, reopened after a restart (win) | yes | Checks SHA-512 only; once builds carry a publisherName (unsigned now) Electron would check it, native doesn't | shell/updates/install.rs:119,138 | ut:install.rs | its unit tests: Linux, macOS, Windows |
| Linux: AppImage only (APPIMAGE); deb/rpm none (linux) | yes |  | shell/updates/install.rs:28,336 | ut:install.rs, updater.rs | its unit tests: Linux, macOS, Windows |
| Downloads by difference (blockmaps, electron-updater's own) | yes | each part is one request, not several in one; anything that doesn't fit brings the whole down. A release has to carry Windows' and the Mac's .blockmap | shell/updates/updater.rs:180 | updates_difference.rs (6); difference.rs (3); package smoke | Linux, against a server of the test's own |
| Check for Updates… in the mac menu and About; dialog says what it found; Restart/Later (mac mostly) | yes |  | app/updating.rs:29,46; shell/updates/mod.rs:400 | updates/mod.rs, windows/menu.rs; its window as e2e runtimeStops opens one | its unit tests: Linux, macOS, Windows |
| Every window told as it changes; quit question names a ready update | yes |  | app/window_host.rs:204; shell/services.rs:276 | none (update.spec is about the store's move, not the updater) | nowhere |
