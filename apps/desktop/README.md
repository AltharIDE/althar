# @althar/desktop

Althar's desktop app: Electron, with the runtime in a utility process and the interface in the window. It opens a folder as a project, where you talk to the project's coordinator: it answers questions about the code and turns what you want changed into tasks. Each task shows in the conversation as a card: first its plan (who implements it, who reviews it), which starts on its own after 25 seconds unless you change or hold it, then where it stands. A task's own thread shows what the lead did, folded once each turn is over, with what each step reported: the lead's summary, and the review's findings. You talk to the lead from the composer, interrupt it, change its model, hand the task to another agent, or stop it. You can also plan a task yourself.

It is step 3 of the [MVP plan](../../docs/plans/mvp.md): the coordinator loop.

## Use it

```bash
bun run dev
```

That builds the app and opens it. Agents sign in with their own tools first (`claude auth login`, `codex login`, `opencode auth login`, `copilot login`, and so on); the start screen shows which are ready.

The app shares its profile and worktrees with the command-line client (`apps/cli`), so both see the same projects. One runtime at a time can use a profile, so close one before opening the other.

| Environment | Default |
| --- | --- |
| `ALTHAR_PROFILE` | `~/Library/Application Support/Althar` on macOS |
| `ALTHAR_WORKTREES` | `~/Althar` |
| `ALTHAR_FAKE_AGENTS=1` | Off. Runs the scripted fake agent under Claude Code's and Codex's names, and a fake GitHub at `https://github.test`, keeping tokens in memory rather than the Keychain, for the end-to-end tests. Packaged builds leave it out |
| `ALTHAR_FAKE_REMOTE` | None. With the fakes, the bare repository that pushes to the fake GitHub land in |
| `ALTHAR_FAIL_MIGRATION=1` | Off. Adds a migration that always fails, so the window shows what an update that couldn't move the data looks like. Run the app on a profile once without it first, so there is data to copy. Packaged builds leave it out |
| `ALTHAR_GITHUB_CLIENT_ID`, `ALTHAR_GITHUB_APP`, `ALTHAR_GITLAB_CLIENT_ID`, `ALTHAR_LINEAR_CLIENT_ID`, `ALTHAR_TRELLO_CLIENT_ID` | What the build was given, else none. The public ids of Althar's own apps on those services, for signing in through the browser (GitHub's App's client id and its slug, for its install page; GitLab's application; Linear's OAuth app; Trello's app's OAuth 2.0 client, a public one). Without one, the service offers gh's or glab's sign-in and a pasted token, and Trello a Power-Up key and a token. The build reads them from the environment or `apps/desktop/.env`; the release workflow takes the repository variables of the same names. None is a secret. Set at run time, each wins |
| `ALTHAR_COPILOT_CLIENT_ID` | Optional override for Althar's bundled public OAuth app ID for Copilot, in `packages/runtime/bundledApps.json`. Never the GitHub App's: Copilot takes an OAuth app's token. The build reads an override from the environment or `apps/desktop/.env`; the release workflow takes the repository variable of the same name. A runtime environment value overrides the build. A replacement app must have device flow enabled. No client secret is used, and people using the packaged app configure nothing. Enterprise-host app IDs can be supplied by runtime embedders through `copilotEnterpriseClientIds` |
| `DO_NOT_TRACK=1` | Off. Keeps usage data and crash reports off, whatever their switches in Settings say |
| `ALTHAR_POSTHOG_KEY`, `ALTHAR_POSTHOG_HOST` | None. The PostHog project usage data and crash reports go to, read by `bun run package` and `bun run release` only (also from `apps/desktop/.env`, see `.env.example`); every other build sends nothing. The release workflow takes them from the repository's variables of the same names |
| `ALTHAR_REPORT_URL` | What the build was given, else none. Where Report a problem posts: the reports Worker (`apps/report`), its address alone posting to `/reports`; `https:`, or a local `http:` for `wrangler dev`. Without one, a report is saved in Downloads as a zip and a message opens in the mail app. Set it when building (`ALTHAR_REPORT_URL=… bun run build:package`) to bake it in; the release workflow takes it from the repository's `ALTHAR_REPORT_URL` variable. Set at run time, it wins |
| `ALTHAR_REPORT_EMAIL` | `reports@althar.ai`. Where that message is addressed |
| `ALTHAR_CLOUD_ORIGIN` | `https://althar.ai`. Althar Cloud, where the door before the welcome and Settings › Your account sign this computer in to the person's Althar account, as a local control plane for trying it (`http://127.0.0.1:…`) |
| `ALTHAR_UPDATE_FEED` | None. A packaged app reads updates from GitHub Releases; this points it at a feed on this Mac instead (an `http://127.0.0.1` address), to try an update. Any other address is ignored |

The app keeps its logs in the system's place for them, `~/Library/Logs/Althar` on a Mac, and a `logs` folder in the window's own data folder on Windows and Linux (`@althar/desktop` in the system's app data), or in the profile's `logs` folder when `ALTHAR_PROFILE` is given: `main.log`, `runtime.log` and `agents.log`, each turned over at a megabyte or two and kept about a week. Help → Report a problem (on a Mac, where the menu has a bar), the link at the foot of the quick settings, About Althar in Settings, and Report this on a stuck step or on the page an update that couldn't move the data shows open the report dialog.

## Work on it

From `apps/desktop`:

| Command | What it does |
| --- | --- |
| `bun run build` | Builds the main process, the runtime, the preload and the window into `dist/` |
| `bun run build:package` | The same, without the end-to-end tests' hooks, as a packaged app will be built |
| `bun run package` | Builds that and packages it in `out/dist`: on macOS, `mac-arm64/Althar.app` for Apple silicon (`--arch=x64` for Intel's, in `mac/`, or `--arch=arm64,x64` for both), signed and notarized where credentials are given, with a dmg and zip each and one `latest-mac.yml`; on Linux, an AppImage, `.deb`, `.rpm` and `latest-linux.yml`; on Windows, `Althar-<version>-x64-setup.exe` and `latest.yml`. About 850 MB unpacked, most of it Claude Code's and Codex's own binaries, which the agent adapters bring |
| `bun run release` | Packages, signs and notarizes a release, both Mac builds, and checks it, as CI does on a version tag. Releases are published from CI only. See below |
| `bun run start` | Opens what was last built |
| `bun run check` | Format, type-aware lint and type checks |
| `bun run test` | The window's view models and views against a fake client, and its client against the real runtime |
| `bun run test:coverage` | The same, with the coverage gate: 90% of lines and branches |
| `bun run test:e2e` | Builds the app and drives it with Playwright, with the fake agent: a project, a task, a thread, a call answered, and the runtime crashing and coming back; with the fake GitHub, connecting it and a task ending in a draft pull request; an update whose migration fails, and reporting it; and the logs on disk and a report sent to a stand-in for the Worker. Arguments go to Playwright: `bun run test:e2e e2e/home.spec.ts` runs one file |
| `bun run verify` | Check and coverage |
| `bun run verify:all` | Check, coverage and the end-to-end tests, as CI runs them |

On a Mac, the end-to-end tests run quietly, so you can keep working while they run: the app never takes focus and has no Dock icon, its window and the island are see-through, and no notifications reach the system. At most three runs go at once on the computer, and one per worktree (`ALTHAR_E2E_SLOTS` changes how many); a waiting run says which ones it waits for. To watch the app as the tests drive it, run them in the foreground:

```bash
ALTHAR_E2E_FOREGROUND=1 bun run test:e2e
```

On Linux, the end-to-end tests never open anything on your desktop: each run gets a display of its own that no one sees (`scripts/display.ts`). Where Xvfb is installed (Fedora `xorg-x11-server-Xvfb`, Debian and Ubuntu `xvfb`, Arch `xorg-server-xvfb`), the run starts it on a free display number, with a cookie only the run has, as `xvfb-run` does, and stops it when it ends. Where it isn't, or won't start, the app runs on Chromium's headless platform (`--ozone-platform=headless`, on a 1280 × 1024 screen), which needs nothing installed, still draws the window for screenshots, and puts no icon in a tray. Either way the run is off your session bus too, on a bare one of its own where `dbus-run-session` is installed, so no tray icon or notification reaches your desktop. CI's workflows, which run the tests under `xvfb-run` themselves, keep that display with `ALTHAR_E2E_DISPLAY=inherit`. `ALTHAR_E2E_DISPLAY` chooses: `xvfb` or `headless` for one of them, or `inherit` to run on the display and bus the shell has, to watch a run on your own desktop:

```bash
ALTHAR_E2E_DISPLAY=inherit bun run test:e2e e2e/home.spec.ts
```

### Feature flags

Work already on main that isn't released yet sits behind a feature flag, off until it ships (`src/main/preferences/featureFlags.ts`). In a build from source, ⌘⌥⇧F (Ctrl+Alt+Shift+F off a Mac) opens the Feature flags menu, where each flag is a switch, kept in the profile's `desktop.json` across restarts and acted on at once. A packaged app has every flag off, reads none and has no menu. One flag for now:

- **Accounts**: the person's Althar account, in Althar Cloud: the door before the welcome, Settings › Your account, and reaching this computer from anywhere through Althar's relay. Off, the runtime makes no call to Althar Cloud and never links to the relay; a sign-in kept from before stays, and is picked up when it's on again. An end-to-end spec turns it on with `withFeatures` (`e2e/support.ts`).

### On Linux

`bun run package` makes an AppImage, a deb and an rpm of the app (Linux
only). Off a Mac the window is frameless and draws its own chrome: the tabs'
strip is the title bar, with the window's own buttons, and the screens with
no tabs carry them too. A trimmed menu is kept for its accelerators (text
zoom, full screen, quit; reload and devtools while developing), and its bar
is hidden on every window, as Electron would otherwise draw it above the
app's own chrome. Sign-ins are sealed in the desktop's keyring;
where Electron wouldn't find one, the app asks for libsecret, which
gnome-keyring, KeePassXC and KWallet all serve — see
[ADR-028](../../docs/decisions/packaging.md#off-a-mac-windows-and-the-keyring).

The packaged app is checked on a real desktop, not under CI's Xvfb:
`scripts/x11-smoke.sh` needs `xdotool`, `xprop` and `wmctrl` on a running X11
session, `scripts/flatpak-smoke.sh` checks the Flatpak's own environment, and
[DEVELOPMENT.md](../../DEVELOPMENT.md#reviewing-on-linux) lists the legs
(X11, Wayland, packages, Flatpak, keyring).

The AppImage is the Linux package that can update itself. The `.deb` and
`.rpm` still need later install, menu-entry, icon and keyring checks on real
Debian- and RPM-based desktops; see the Linux review table in
`DEVELOPMENT.md`.

### On Windows

`bun run package` on Windows makes an NSIS installer for x64,
`out/dist/Althar-<version>-x64-setup.exe`, with `latest.yml` for its updates.
It installs in one click for the person alone, in
`%LOCALAPPDATA%\Programs\althar`, with no administrator's prompt, a Start
menu entry and an uninstaller (Settings → Apps). The window has the same
chrome as on Linux. `scripts/windows-smoke.sh` installs it silently, checks
what it put where and that the Node, Codex, Claude Code and speech engine in
it run, opens Althar until its runtime starts, and uninstalls it; CI's
`windows-installer` workflow runs it on a pull request that changes
packaging, and uploads the installer as `desktop-windows-installer`.

**The installer is unsigned for now**, so Windows' SmartScreen stops it the
first time: "Windows protected your PC". Choose **More info**, then **Run
anyway**. Where the browser holds the download back too, keep it (Edge: …
→ Keep, then Keep anyway). Signing has its slot: `WINDOWS_SIGNING` in
`scripts/package.ts`, and the skipped Sign step in `release.yml`.

### Computer use

A task can ask to use native apps on the computer running this desktop app.
It asks once a turn, in the task's conversation, saying why. **Allow for
this turn** lets it use any app or window, type and click in the
foreground, and see the primary display, until the turn ends; a later
request in the same turn finds what opened since without asking again.
An app one task uses stays with it until its turn ends, so two tasks never
drive the same app. Input to the whole display can reach any app, so it
waits while another task holds one, and once sent, it keeps every app for
that task until its turn ends. The task can show the window it observed,
and keep screenshots in its conversation and step evidence.

Use **Take over** to pause computer input and **Resume** to return it to
the task. **Stop** ends that turn's computer session. The desktop shortcut
is Command-Shift-Escape on a Mac and Ctrl-Shift-Escape elsewhere, where
the desktop lets the app register it. Seeing the display can expose other
open apps to the task's model.
On Linux, seeing the primary display requires a single connected display;
apps and windows work across connected displays.

Use a signed-in graphical session. On macOS the system may require
Accessibility and Screen Recording access. On Linux, accessibility and
capture depend on the desktop session and, on Wayland, the compositor.
Native input and capture are supplied by the bundled Cua Driver SDK.

The normal desktop end-to-end spec uses a stand-in driver. To exercise
native input on a test desktop with the required OS permissions, run the
same spec with `ALTHAR_TEST_NATIVE_COMPUTER=portable`. It launches two
fixture apps, exports a note from one, opens it in the other, and checks
the saved file and the screenshot through Althar. Set
`ALTHAR_E2E_FOREGROUND=1` on macOS as well. GitHub Actions runs the native
spec on a dedicated X11 display and a Windows runner.

### The Flatpak

**The Flatpak is experimental**: a task running under GNOME and KDE is still
being measured. `scripts/flatpak.sh` builds the Flatpak from what `bun run package` staged
and installs it for the user; `scripts/flatpak-smoke.sh` runs the checks that
are its own environment's (git inside, the device outside, the window's entry
and its permissions). The permission to talk to `org.freedesktop.Flatpak` is
broad: it lets the app run commands on the device, which is how the app
reaches the person's tools. The other permissions cover network, display,
GPU and the keyring. What the Flatpak reaches and what it does not is in
[ADR-027](../../docs/decisions/packaging.md#the-flatpak). In short:

- The person's own OpenCode and Codex, and editors, are found and run on the
  device through `flatpak-spawn`, with the environment an agent should have
  and no ssh agent or signed-in tool in it. Claude Code's sessions use the
  bundled adapter, and its usual account keeps one persistent home under the
  profile, so a host `claude`'s status and sign-in inspect what its sessions
  use. Everything is gated on `FLATPAK_ID`; dev, macOS, AppImage, deb and rpm
  are unchanged.
- Codex's own sandbox cannot run inside the Flatpak (no user namespaces); its
  adapter drives the person's own Codex on the device instead
  (`flatpak/codex-host.sh`). Without one installed there, a session says so.
- Project folders reach the app through the document portal, and a path is
  translated only at the device boundary (`/run/flatpak/doc/<id>` ↔
  `/run/user/<uid>/doc/<id>`).
- The Flatpak keeps its own profile (`~/.var/app/dev.althar.app/data/althar`)
  with worktrees beside it, separate from the CLI's.
- Keep awake holds the session through the desktop's Inhibit portal, which
  needs no permission; Electron's own blocker can't reach the desktop from
  the sandbox. To check it, run a task with the setting on: KDE's power menu
  names Althar and "Work is running", GNOME's `gnome-session-inhibit --list`
  does, and `systemd-inhibit --list` shows the hold where the desktop passes
  it on to logind (gnome-session's "user session inhibited").

### The packaged app

The app is packaged for macOS on Apple silicon and on Intel, x86_64 Linux and x64 Windows (unsigned for now). Releases are made and published by CI alone, from a version tag on main ([ADR-024](../../docs/decisions/packaging.md#releases)).

- **Signing.** `bun run package` signs every executable in the app on its own, deepest first, with the hardened runtime and a secure timestamp, each with only the entitlements it needs (`scripts/entitlements.ts`, ADR-033). It signs with `ALTHAR_MAC_IDENTITY` where that names a certificate; else with the Developer ID in `CSC_LINK` and `CSC_KEY_PASSWORD` (the certificate and its key as a base64 `.p12`), where they're set; else with Althar's Developer ID where a keychain has it. CI puts the release environment's certificate in a keychain of the job's own and points electron-builder at it (`CSC_KEYCHAIN`). Without any, or with `ALTHAR_MAC_IDENTITY=-`, the app is signed ad hoc, still hardened, and opens only on the Mac that built it. In CI that fails instead. On a Mac, the first time codesign uses the key, macOS asks for the login password: choose Always Allow, or signing waits for an answer.
- **Notarizing.** With Apple's credentials in the environment, the signed app is sent to Apple's notary service and stapled before the dmg and the zip are made of it, then the dmg is too. Every submission's log is kept in `out/notary/`; a rejected one names each file it found wrong. The credentials are an App Store Connect API key (`APPLE_API_KEY`, the path to its `.p8`, with `APPLE_API_KEY_ID` and `APPLE_API_ISSUER`), or a profile notarytool keeps in the keychain (`APPLE_KEYCHAIN_PROFILE`). Without them nothing is notarized, macOS refuses the app on any other Mac, and in CI the run fails.
- **Updates.** The macOS app, the Windows app and the Linux AppImage check the latest published release ten seconds after they start and every four hours. On macOS, Check for Updates… in the app menu checks on demand. A newer version downloads in the background and is offered in the window's bar and Settings. The `.deb` and `.rpm` are updated by their package managers.
- **Intel Macs.** Each Mac build holds only its own processor's Electron, Node and speech engine, and packaging fails where any program in it is for the other one (every Mach-O file is read with `lipo`). node-pty carries every platform's prebuild, so staging keeps only the build's own; as the Mac app is packaged only on a release, `tests/scripts/package.test.ts` also reads the programs inside the shipped packages on every change. Apple silicon builds Intel's too. To check it with no Intel Mac at hand, `node scripts/macSmoke.ts --arch=x64` runs its programs, opens a terminal's shell and opens it under Rosetta until its first screen finds the agents, and leaves a picture of that screen in `out/smoke`; the release run does this for both builds. One `latest-mac.yml` lists both, and the updater takes its own Mac's zip from it by name ([ADR-075](../../docs/decisions/packaging.md#two-mac-builds-not-one-universal-app)).
- **Trying an update.** Package one version and keep its app; package a newer one, serve its zip and `latest-mac.yml`, as `althar-mac.yml` (`node scripts/feeds.ts` names a release's so), from a folder (`python3 -m http.server 8765 --bind 127.0.0.1`), and open the older app with `ALTHAR_UPDATE_FEED=http://127.0.0.1:8765/`. Both must be signed by the same Developer ID.
- **Node.** The packaged app ships Node for the agent adapters, at Electron's Node version, in `Contents/Resources/node/bin/node` (ADR-033), and `resources\node\bin\node.exe` on Windows. `bun run package` fetches it from nodejs.org once, into `node_modules/.cache/althar-node`, and checks it against the digests in `scripts/node.ts`; raise those with Electron, and for Node's security releases. Electron's `runAsNode` fuse is off, with `NODE_OPTIONS` and the inspector's flags, so nothing can run Althar's binary as Node: `ELECTRON_RUN_AS_NODE=1` starts the app instead. In dev the adapters run on Electron's binary as Node.

#### Cutting a release

[`release.yml`](../../.github/workflows/release.yml) runs on a tag `v<version>` pushed on a commit on main, or, for a patch, on its version's release branch (`release/0.10` for 0.10.1; [Release branches](../../DEVELOPMENT.md#release-branches)). It checks the tag against `package.json`'s version, waits (up to two hours) for `post-merge` to pass on the commit if it is still running, waits for a reviewer to approve the `release` environment, builds macOS, Linux and Windows packages in platform jobs, and leaves one draft GitHub Release with each platform's files. It never runs on a pull request, and it is the only workflow that publishes a desktop release; `post-merge.yml` checks Linux and Windows packages after merge, and `windows-installer.yml` the Windows installer on a pull request that changes packaging, but neither publishes them.

1. On main, or for a patch on its release branch: raise `version` in `apps/desktop/package.json`, and write a few plain lines for testers in `apps/desktop/release-notes/<version>.md`, under the headings New, Improved and Fixed (leave out one with nothing in it), as [release-notes/README.md](release-notes/README.md) says. No commit dump.
2. Tag that commit and push the tag: `git tag v0.1.1 && git push origin v0.1.1`.
3. In Actions, open the release run and approve it (Review deployments). Notarizing takes from a few minutes to an hour.
4. In Releases, open the draft, download its dmgs, and try each on its Mac (the run has opened both already, Intel's under Rosetta): it should open with only the usual "downloaded from the internet" question. Try its Windows installer on a Windows machine: SmartScreen warns while it is unsigned (More info → Run anyway).
5. Publish the draft. Then the updater and the site's Download see it. A patch to an older line, once a newer one is out, is drafted as not the latest: publish it with "Set as the latest release" unticked, so they stay on the newest line.
6. For a new minor or major, publishing cuts its release branch at the tag (`cascade`): check that it's there, as its patches come from it ([Release branches](../../DEVELOPMENT.md#release-branches)).

From the version `apps/native/release.json` names on, the same workflow releases the native app in this one's place ([How the release is turned on](../../docs/plans/native.md#how-the-release-is-turned-on)); it names none yet.

Run by hand (Actions → release → Run workflow, on main, or on the release branch for a patch), it makes the same draft without a tag; publishing it makes the tag. Run again, a release's run brings its draft up to date, and never touches a published release. Where notarizing fails, the run's `notary-logs` artifact names each file Apple found wrong.

#### The release environment (once)

In the repository's Settings → Environments, make an environment named `release`:

- **Required reviewers:** the people who may let a release use the certificate (Balazs, Taari). Turn on "Prevent self-review" if a second person should always approve.
- **Deployment branches and tags:** Selected branches and tags; add a tag rule `v*`, and add the branch `main` (and `release/*`, for patches) only if releases may also be run by hand. Nothing else can reach the secrets.
- **Secrets,** in the environment, not the repository. Keep each file and password in Bitwarden too, and delete the copies on the Mac once they are set.

| Secret | What it is | How to make it |
| --- | --- | --- |
| `CSC_LINK` | The Developer ID Application certificate and its private key, as a base64 `.p12` | In Keychain Access, login keychain, My Certificates: select "Developer ID Application: …" with its key, File → Export Items…, save as `cert.p12` with a password. Then `base64 -i cert.p12 \| pbcopy`, and paste |
| `CSC_KEY_PASSWORD` | The `.p12`'s password | The one chosen as it was exported |
| `APPLE_API_KEY` | An App Store Connect API key: the `.p8` file's contents | App Store Connect → Users and Access → Integrations → App Store Connect API → Team Keys: generate a key with Developer access, and download its `.p8` (it downloads once). `pbcopy < AuthKey_<id>.p8`, and paste |
| `APPLE_API_KEY_ID` | That key's ID | Beside the key in Team Keys |
| `APPLE_API_ISSUER` | The team's issuer ID | Above the keys in Team Keys |
| `ALTHAR_POSTHOG_KEY`, `ALTHAR_POSTHOG_HOST` | Usage data's and crash reports' PostHog project: its project key (public, `phc_…`) and `https://us.i.posthog.com` | PostHog → Project settings → Project API key. A release made without them stops before it packages |
| `ALTHAR_REPORT_URL` | Where Report a problem posts: the reports Worker's address (`apps/report`) | The Worker's URL once it is deployed. A release made without it stops before it packages |

Also turn on **release immutability** (Settings → General → Releases): once a release is published, its files and tag can't be changed. A run brings only a draft up to date, but it can't stop someone publishing the draft while that run is uploading to it; with immutability on, such an upload fails rather than replacing files people already download.

With `gh`, each is one command, for example `base64 -i cert.p12 | gh secret set CSC_LINK --env release --repo AltharIDE/althar`, or `gh secret set APPLE_API_KEY --env release --repo AltharIDE/althar < AuthKey_<id>.p8`.

#### The Homebrew tap

`brew install --cask altharide/tap/althar` installs Althar on Macs with macOS 13 or later, each its own processor's build, from the public repository `AltharIDE/homebrew-tap`. The cask's source of truth is [`packaging/homebrew/althar.rb`](../../packaging/homebrew/althar.rb); the tap holds a copy of it with one release's version and the sha256 of each of its dmgs, arm64 and x64, filled in (`packaging/homebrew/fill.sh`). The cask has `auto_updates true`, since Althar updates itself, and its `zap` lists the folders the app writes to (the profile in `Application Support/Althar`, the window's in `Application Support/@althar`, caches, logs, preferences), never the task worktrees in `~/Althar`.

[`homebrew-tap.yml`](../../.github/workflows/homebrew-tap.yml) keeps the tap current. Once (the Homebrew tap is a person's to set up, not CI's):

1. Create the public repository `AltharIDE/homebrew-tap` (empty is fine: the first run makes `Casks/althar.rb` on `main`).
2. Create a fine-grained personal access token whose resource owner is `AltharIDE`, with access to that one repository and the permission Contents: read and write, and nothing else.
3. Add it as the secret `HOMEBREW_TAP_TOKEN` in the `release` environment (`gh secret set HOMEBREW_TAP_TOKEN --env release --repo AltharIDE/althar`), beside the others above. Fine-grained tokens expire: note the date, and replace the secret before it.

When a release is published (not when it is drafted), the workflow waits for the `release` environment's reviewer, downloads that release's `Althar-<version>-arm64.dmg` and `Althar-<version>-x64.dmg`, takes each one's sha256 (it must agree with GitHub's own digest of the file), fills the cask in and pushes `Casks/althar.rb` to the tap. It skips prereleases and any release that isn't the latest, and its job is skipped altogether for a release whose tag doesn't start with `v`, such as the host's (`host-v0.2.1`). Run again for the same version it changes nothing. It creates and publishes no release.

A release event runs the workflow as it is on the release's tag, so a release made before the workflow existed, or a missed one, is done by hand: Actions → homebrew-tap → Run workflow, on `main`, with the tag (`gh workflow run homebrew-tap.yml --ref main -f tag=v0.5.0`). The `release` environment's deployment rules must allow `main` for that, as for a release run by hand.

On a pull request that changes `packaging/homebrew/`, `cask.yml` runs `brew style` on macOS. Before changing the cask, also audit it with a published release filled in (Homebrew audits casks only from a tap, so make a local one):

    brew tap-new --no-git local/althar && mkdir -p "$(brew --repository local/althar)/Casks"
    packaging/homebrew/fill.sh <version> <the arm64 dmg's sha256> <the x64 dmg's sha256> > "$(brew --repository local/althar)/Casks/althar.rb"
    brew trust local/althar
    brew style --cask local/althar/althar && brew audit --cask --strict --online local/althar/althar
    brew untap local/althar

Getting into the official homebrew-cask list comes later, once the repository is notable enough.

#### Trying a release on a Mac

Releases are published from CI only. To try one before tagging it, with the certificate in the login keychain and Apple's credentials in the environment:

```bash
APPLE_API_KEY=~/keys/AuthKey_ABC123.p8 APPLE_API_KEY_ID=ABC123 APPLE_API_ISSUER=<issuer id> bun run release
```

It makes and checks the release in `out/dist`, as CI does; open its dmg to try it. `APPLE_KEYCHAIN_PROFILE=<profile>` does instead of the key, for a profile stored once with `xcrun notarytool store-credentials`. If GitHub Actions is down on a release day, the same files can go to a draft by hand: `gh release create v<version> --draft --title "Althar <version>" --notes-file release-notes/<version>.md` with the dmg, the zip, their blockmaps, `latest-mac.yml` and a copy of it named `althar-mac.yml`, which every app from 0.13 on reads.

To run the end-to-end test against a real agent, signed in on this machine (it uses a little of its usage):

```bash
ALTHAR_REAL_AGENT=claude-code bunx playwright test e2e/real.spec.ts
```

See [ARCHITECTURE.md](ARCHITECTURE.md) for how it is put together.
