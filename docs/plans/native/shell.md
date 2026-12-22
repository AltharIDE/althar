# The app's shell, against `apps/desktop/src/main`

Every file of Electron's main process and its connection process, feature by feature: whether the native app has it, what
differs, what tests it, and where it has been seen. Read on 22 December at `796a8f07`; the port is closed from this list, and a
change that closes a line here edits that line.

**How it was made.** By reading both sides, not by running each line. The lines under
[What is left](#what-is-left-by-its-effect) marked ✓ were read a second time, in the code, before they were written there; the
others are one reading, and one of those may turn out to be ported. A line said to be ported was read the same way, so it says
the code is there and is called, not that somebody watched it.

**What "Seen" means.** It is worked out from what tests the line, not from a sighting of each:

- _Linux, in the app_: an end-to-end spec drives the native app through it. The specs run on Linux only; no spec has run on a
  Mac or on Windows.
- _engine alone_: the web helper's live tests, which ran on the three systems at `12262b737` (one failed on Windows, a test of
  sockets fixed since in `1bdffc0d` and not run there again).
- _its unit tests_: the crates' tests, which ran on the three systems at `12262b737`. A test of one system's part is compiled
  there alone. It says nothing about the feature on a screen.
- _nowhere_: nothing tests it and nobody said they saw it.

On a Mac and on Windows the app itself was only started, given text and quit (`crates/app/tests/launch.rs`, Windows), and
installed, opened, updated and removed (`native-package`, all three). Nobody has used the native app on a Mac or on Windows.

## What is left, by its effect

What a person loses or meets, first; each line has its row below.

1. ✓ A link in a thread to a page over plain http, or with a letter outside ASCII in it, opens nothing and says nothing.
2. ✓ A page whose renderer dies says nothing: no "The page stopped", no Reload. With the whole helper gone, the pane is empty.
3. ✓ A runtime that keeps stopping leaves the window with words and no button, and Althar open; Electron quits.
4. A report made with no runtime sends project and repository names unmasked, as Althar has nobody to ask them of.
5. ✓ A connection over SSH that fails always says the host didn't answer, whatever the reason; one to a distro in WSL has
   none of its four reasons. On Windows each opens a console window.
6. ✓ A distro in WSL is kept running only while it is set up: not on connecting, not at the start, and not let go of at quit.
7. ✓ Settings › Browser's button to clear every page's cookies does nothing.
8. ✓ Althar's own light or dark isn't given to pages, canvases, or the system's own dialogs and menus.
9. ✓ A picture or a file that is a canvas's version, on a workspace elsewhere, can't be read.
10. ✓ A Mac's badge counts this computer's work alone, and doesn't change with its switch.
11. ✓ On Windows the computer is always online, so work never waits out a lost connection.
12. On Linux the tray is looked for once: a panel that comes later gets no mark, and one that goes can leave Althar out of reach.
13. A page that leaves by script to a sign-in, the bar's address after `pushState`, and a sign-in reached by a redirect.
14. A person leaving a page with unsaved work isn't asked.
15. The store's copy, shown in the file manager: nothing on Windows, only its folder on Linux.
16. ✓ Pages of tasks settled while Althar wasn't running keep their cookies.
17. Files copied in the file manager and pasted, on Linux; a photo in HEIC on a Mac; mp4 with H.264, which the engine lacks.
18. ✓ Usage says nothing of pairing, checking or connecting to a workspace.
19. The window's slow frames, the processes that stopped and half the startup marks aren't in `main.log`.
20. ✓ A report's picture over 3.5 MB may be refused, as it isn't made a JPEG.

**Left out knowingly**: H.264 needs an engine built with it, which is a licence and a build to decide on. The native app reads
none of the cookies the Electron app kept for pages.

## Counts

| `src/main/` | ported | partly | not ported | not needed |
| --- | --- | --- | --- | --- |
| `boot.ts` | 1 | 0 | 0 | 1 |
| `main.ts` | 19 | 4 | 2 | 3 |
| `windows` | 33 | 7 | 2 | 4 |
| `quit` | 8 | 0 | 0 | 0 |
| `attention` | 15 | 3 | 0 | 0 |
| `edge` | 11 | 5 | 1 | 2 |
| `runtimeProcess` | 12 | 6 | 1 | 0 |
| `ipc` | 2 | 0 | 0 | 3 |
| `workspaces` | 62 | 11 | 6 | 4 |
| `connection` | 2 | 3 | 3 | 0 |
| `browser` | 82 | 29 | 8 | 6 |
| `canvases` | 21 | 8 | 1 | 4 |
| `files` | 5 | 1 | 3 | 1 |
| `computer` | 21 | 3 | 0 | 1 |
| `diagnostics` | 11 | 8 | 5 | 2 |
| `logs` | 1 | 0 | 0 | 0 |
| `places` | 15 | 8 | 2 | 0 |
| `preferences` | 7 | 2 | 0 | 0 |
| `report` | 7 | 3 | 2 | 0 |
| `system` | 10 | 3 | 2 | 2 |
| `updates` | 6 | 2 | 0 | 0 |
| all | 351 | 106 | 38 | 33 |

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
| Password-store switch for unrecognised desktops (linux) | yes | always asks the Secret Service (v11). `--password-store` typed by the person is not read | shell/src/system/sealing.rs:254 | none seen here | nowhere |
| Window folder (userData): own profile's `window`, else app data | yes |  | app/src/places.rs:114-117 | places.rs tests | its unit tests: Linux, macOS, Windows |
| Native crashes kept locally, never uploaded, said at the next launch | yes | a marker file, no minidump | shell/src/services.rs:222-223, shell/src/diagnostics/crashes.rs | e2e crashReports (native test) | Linux, in the app |
| One Althar per profile; a second launch hands over its arguments, brings the first forward and ends; other profiles run beside it | yes | where the lock can't be read (or the first doesn't answer in 5 s) native opens anyway | app/src/instance.rs:36,119; app/src/main.rs:137-147,522-530 | instance.rs a_second_launch_hands_its_arguments_to_the_first; e2e profileInUse | Linux, in the app |
| Links heard before the app is ready, held for the first window | yes |  | app/src/main.rs:190,281,476-483; shell/src/links.rs:265 | links.rs tests; e2e links | Linux, in the app |
| main.log and launch marks (process-start, main-entry, runtime-start, runtime-ready, port-handed-over with window id, first-screen-drawn) | partly | `runtime-start` and `port-handed-over` are never marked. The renderer's own stage marks were not checked | shell/src/services.rs:220,467,561; shell/src/diagnostics/launch.rs | launch.rs test; services.rs test; e2e startup | Linux, in the app |
| Privileged schemes registered (picture, file, viewer, canvas, preview) | not needed | no renderer. Pictures go through GPUI's HttpClient, pages through crates/web (not audited) | app/src/pictures.rs:1-40; crates/web |  |  |
| Language change: menu at once, runtime told, windows loaded again where they were | yes |  | app/src/windows.rs:414-429 | e2e language | Linux, in the app |
| Preference change acted on: openAtLogin, keepAwake/battery, showLoad, commandLine, appearance, language, count | partly | on a Mac the Dock badge isn't redrawn when its switch changes (see the setBadgeCount row) | shell/src/services.rs:608-629; app/src/window_host.rs:633-694 | e2e commandLine, language, appearance, app | Linux, in the app |
| keepWorkingOnClose change tells quitting (quit.keepOn) | not needed | the key is changed only by quitting itself (no renderer use found), and quitting sets keeping_on directly | shell/src/quit/mod.rs:233 keep_on, no caller |  |  |
| Feature flags: off when packaged; ALTHAR_AS_PACKAGED; a change tells runtime accounts, drops relays, tells windows | partly | runtime and relays are told. No explicit refresh of the other open windows after a flag changes | app/src/main.rs:196-201; app/src/window_host.rs:838-870 | e2e featureFlags | Linux, in the app |
| Usage data and crash reports get at most 4 s at quit | yes |  | shell/src/services.rs:49,641-654 | services.rs test; e2e usage, crashReports | Linux, in the app |
| Dictation, computer use, browser, canvases started; computer use stops as the last window closes or on quit | yes | started as the first window opens, not at ready | app/src/windows.rs:268-318,795; app/src/main.rs:1186-1187 | e2e inTray, dictation, computerUse | Linux, in the app |
| Chosen Dock icon shown at start (mac) | yes |  | app/src/main.rs:1139 | dock.rs tests; e2e christmasIcons | its spec has run on Linux alone |
| Updates start after the first screen; each window told of the glance | yes |  | shell/src/services.rs:276-296; app/src/window_host.rs:204-217 | none checked here | nowhere |
| Opened at login: no window, background work starts, links released (mac/win) | yes |  | app/src/main.rs:293,448-453 | login.rs | its unit tests: Linux, macOS, Windows |
| First window waits for preferences, the desktop's scheme (1500 ms at most on a first launch) and the window's dress (1500 ms) (linux) | partly | (1) FIRST_SCHEME_WAIT is unused: with no kept scheme on Linux the window opens at once in GPUI's appearance, so it may open light and then go dark. (2) dress waits 250 ms, not 1500 (FIRST_CHROME_WAIT unused); xprop's 4.5 s cap is kept | app/src/main.rs:327-336; app/src/chrome.rs:34,61 | chrome.rs first-window tests; e2e appearance, window | Linux, in the app |
| Report a problem wired with ALTHAR_REPORT_URL / ALTHAR_REPORT_EMAIL | yes |  | shell/src/services.rs:182-189,306-338 | e2e report | Linux, in the app |
| Dock click with no window open opens one (mac) | yes |  | app/src/main.rs:288; app/src/windows.rs:144 | e2e quit "reopens when activation arrives while the last window is…" | its spec has run on Linux alone |
| window-all-closed: background work starts, computer use stops, lastClosed | yes |  | app/src/windows.rs:795-808 | e2e quit, inTray | Linux, in the app |
| before-quit: sessions stopped, 20 s grace then kill, dictation and computer use stopped, remote connections closed, page cookies cleared (4 s at most), exit | yes | pages::quit's own 4 s limit was not checked | app/src/main.rs:1177-1217; shell/src/runtime/host.rs:31,696-726 | app/tests/launch.rs starts_its_runtime…quits_clean; e2e quit, restarts | Linux, in the app |
| Quit with no runtime running quits at once | yes |  | shell/src/quit/mod.rs:270-275 | quit tests | its unit tests: Linux, macOS, Windows |
| ALTHAR_QUIET (no Dock, no focus, clear windows, no notifications) | no | test hook only: windows show and take focus under e2e |  | none |  |
| ALTHAR_NO_RUNTIME (failure screen for specs) | no | test hook only. window.spec.ts reaches the failure screen for the maximize test some other way on native: not checked |  | none |  |
| ALTHAR_FAKE_SPEECH / FAKE_MICROPHONE / FAKE_POSTHOG | yes |  | shell/src/dictation; shell/src/diagnostics/posthog.rs | e2e dictation, usage | Linux, in the app |
| ALTHAR_NATIVE_KEYRING | not needed | undoes Playwright's mock keychain |  |  |  |

## windows

### windows/windows.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Opens 1280×840 centred, never under 880×600; ALTHAR's icon at 128 px on Linux | yes |  | shell/src/windows/mod.rs:20-24; app/src/windows.rs:151-205; main.rs:1306 | main.rs gives_the_window_manager_althars_icon… | its unit tests: Linux, macOS, Windows |
| Sandbox, contextIsolation, preload args, session partitions, mine() checks | not needed | no renderer |  |  |  |
| Paper in the scheme's shade as it resizes and before the first frame | not needed | first frame is complete. The system's backing while resizing wasn't seen | GPUI draws it whole |  |  |
| Dress decided once for the run, sent again as the desktop changes | yes |  | app/src/chrome.rs:60-68; app/src/main.rs:733-756 | chrome.rs tests; e2e window | Linux, in the app |
| System accent followed | yes |  | shell/src/windows/accent.rs; app/src/main.rs:742 | accent.rs, window_accent.rs | its unit tests: Linux, macOS, Windows |
| Pictures and files served to the window, resized copies | yes | pictures only read; files not audited | app/src/pictures.rs; crates/web viewer | e2e shownPictures, sentPictures, files | Linux, in the app |
| HEIC decoded to JPEG for the viewer | no | no HEIC/HEIF decoder found in the app, shell or manifests; the extension is only classed as a photo. (Belongs to files/, confirm there) | none found | none |  |
| A workspace's window takes the asking window's place, the other parked; back; apart 28 px down-right; latest pick wins; already shown → brought forward | yes | one OS window with a Frame of views | app/src/windows.rs:499-690; shell/src/windows/places.rs | places.rs, 15 tests; e2e homesManage, workspaces | Linux, in the app |
| On a project, or New project with a picked folder, once loaded | yes |  | app/src/windows.rs:702-747 | new_project_wsl_folder.rs | its unit tests: Linux, macOS, Windows |
| Maximized/full-screen told to the page; a Mac's bar keeps no room for the lights in full screen | yes |  | window/src/views/chrome.rs:21-60 | e2e window, fullScreen | Linux, in the app |
| Own buttons: close, minimize, maximize/restore (win/linux) | yes |  | window/src/views/chrome.rs:62-100 | e2e window | Linux, in the app |
| Closing the shown window closes every one parked behind it | yes |  | app/src/windows.rs:753-784 | places.rs says_the_windows_parked… | its unit tests: Linux, macOS, Windows |
| Pages hide as the window closes or reloads | yes |  | app/src/pages.rs:530; windows.rs:802 | e2e browser | Linux, in the app |
| Usage hears a window shown or in front | yes |  | app/src/windows.rs:228,434 | e2e usage | Linux, in the app |
| Links open in the browser: https, or http on this computer | partly | shell's reader refuses more than Electron: any non-ASCII character, `"&lt;>\^`{}` and a bar, spaces, and https with credentials. A link such as …/wiki/Café opens nothing and says nothing; Electron escapes and opens it | app/src/windows.rs:296-304; app/src/window_host.rs:613-622; shell/src/windows/external.rs:73 | external.rs tests (don't cover it) | its unit tests: Linux, macOS, Windows |
| A thread's link opens any http page in the browser | partly | pages.rs passes thread_link_address, then calls host.open_page, which narrows again with outside_address: plain http to the web is dropped silently, against the comment at window_host.rs:614 | app/src/pages.rs:915-924 → window_host.rs:613 | external.rs what_a_threads_link_hands_there (function alone, not the path) | its unit tests: Linux, macOS, Windows |
| A link in a workspace's window opens only what the web reaches | yes | stricter: also refuses `localhost.` | app/src/elsewhere_host.rs:82-87; window/src/views/mod.rs:254 | external.rs a_link_from_a_workspace_elsewhere…; e2e workspaces | Linux, in the app |
| A worker's preview opened from a link | yes | not audited in depth | app/src/elsewhere_host.rs:231; app/src/previews.rs | none checked | nowhere |
| Terminal paste key (Ctrl+V win, Ctrl+Shift+V linux) (win/linux) | yes | native also takes Shift+Insert | kit-chrome/src/terminal_view.rs:197-237; terminal/src/pane.rs:353 | terminal_view.rs, terminal/tests/window.rs | its unit tests: Linux, macOS, Windows |
| Bring forward: this computer's or any; opened where none; restored from minimized; app activated | yes | Linux: GPUI's app activate is a no-op, the window's own is used (_NET_ACTIVE_WINDOW, xdg-activation). On Wayland the compositor may only mark it as wanting attention when there was no recent press | app/src/windows.rs:546-599 | e2e profileInUse, links, inTray | Linux, in the app |
| openThread, with `asked` for a prompt shown in place; openDraft; showWorkspaces | yes |  | app/src/main.rs:894,1045,1082; app/src/windows.rs:271-281 | tabs_link_drafts.rs; e2e links, app, computerUse | Linux, in the app |

### windows/externalLink.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| outsideAddress / threadLinkAddress | partly | as the two link rows above | shell/src/windows/external.rs:73-81 | external.rs | its unit tests: Linux, macOS, Windows |

### windows/bringForward.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Focus order, available windows, forward, edge open then settle | yes | shell/src/windows/forward.rs is used only by its own tests: dead code | logic in app/src/windows.rs:100-111,467-475 | forward.rs, 3 tests; e2e quit "reopens when activation arrives…" | Linux, in the app |

### windows/appLinks.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| althar://new parsed: project, text, too long, a command, hidden characters | yes |  | shell/src/links.rs:158-206 | links.rs; e2e links | Linux, in the app |
| Held until a window; other links and a bare second launch bring it forward | yes |  | shell/src/links.rs:265-314; app/src/main.rs:1030-1074 | links.rs | its unit tests: Linux, macOS, Windows |
| Packaged Windows app claims the scheme as it starts (win) | yes | said unverified on Windows | shell/src/links.rs:326-362; app/src/main.rs:603-630 | the_scheme_is_said_by_the_packaged_app_on_windows… | its unit tests: Linux, macOS, Windows |
| Scheme in Info.plist, the Linux packages and the installer (mac/linux/win) | yes | no native Flatpak desktop file | apps/native/scripts/package/mac.ts:65; smoke.ts:126,138 | package smoke | its unit tests: Linux, macOS, Windows |

### windows/windowOptions.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Mac inset title bar, lights at 16,14 (mac) | yes |  | app/src/chrome.rs:36,143-158 | e2e fullScreen | its spec has run on Linux alone |
| Frameless off a Mac; a frame only where the X11 window manager can't move it (win/linux) | yes | also asks _MOTIF_WM_HINTS with no compositor; its own resize edges, 5 px and 16 px corners | app/src/chrome.rs:143-194 | chrome.rs tests; e2e window | Linux, in the app |
| Trimmed menu's shortcuts: Computers Ctrl+Shift+H, Quit, edit, zoom, F11, reload/devtools in dev (win/linux) | yes | Reload and DevTools do nothing (no page) | shell/src/windows/menu.rs:259-309; app/src/menus.rs:144-187 | menu.rs; e2e language, inTray | Linux, in the app |
| Text zoom | yes | Chromium's steps, kept for the next launch | app/src/zoom.rs | zoom.rs | its unit tests: Linux, macOS, Windows |

### windows/windowPlaces.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Which windows share a place | yes |  | shell/src/windows/places.rs | places.rs | its unit tests: Linux, macOS, Windows |
| takePlace: bounds, maximize and full screen handed over | not needed | one OS window shows another view |  |  |  |

### windows/menu.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Mac menu: About, Check for Updates… (packaged), Services, Hide, Quit; Computers, Close; Help › Report a Problem… (mac) | partly | missing from Electron's roles: Edit › Paste and Match Style, Delete, Speech and Substitutions; View › Force Reload. No setHelpMenu, so Help has no search field. menus.rs:8-11's comment that Computers and Report only bring the window forward is out of date (main.rs:642-650 does both) | shell/src/windows/menu.rs:150-227; app/src/menus.rs | holds_check_for_updates…; e2e report, language | its spec has run on Linux alone |

### windows/appearance.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Light, dark or system, all windows at once | yes |  | app/src/window_host.rs:84-113,633-694 | e2e appearance | Linux, in the app |
| nativeTheme.themeSource also turns the system's own parts and web pages (mac for system parts; all for pages) | no | with Althar set to the opposite of the system: Mac dialogs, pickers and menus keep the system's shade, and I found nothing giving pages in crates/web the chosen prefers-color-scheme | none (gpui App::set_window_appearance exists, app.rs:2086, never called from crates) | none |  |
| Linux: the desktop's scheme followed while "system" (linux) | yes | "no preference" is light; Electron left it to Chromium's guess | app/src/main.rs:1121-1136; app/src/edge.rs:153 | scheme.rs | its unit tests: Linux, macOS, Windows |

### windows/colorScheme.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Portal read and followed (linux) | partly | over zbus. If the bus connection ends it isn't followed again; Electron restarts its monitor, 1 s doubling to 60 s (kept for the dress, chrome.rs `listen`) | shell/src/windows/portal.rs | portal.rs | its unit tests: Linux, macOS, Windows |
| Last scheme kept in window-scheme.json and opened on (linux) | yes | no first-word wait, see main.ts | shell/src/windows/scheme.rs:123-143; app/src/main.rs:331-336,1126 | keeps_the_scheme_in_the_profile… | its unit tests: Linux, macOS, Windows |
| Windows taskbar theme read (win) | partly | read, not followed (see the edge row) | shell/src/windows/portal.rs taskbar_light | reads_the_taskbar_theme… (for an unused parser) | its unit tests: Linux, macOS, Windows |

### windows/desktopChrome.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Reads of each desktop: portal, gsettings, files, GNOME version, xprop; 2 s probes; only gdbus/xprop/gsettings run (linux) | yes | one `gdbus monitor` per setting (3), where Electron shares one | shell/src/windows/chrome.rs | chrome.rs, about 35 tests | its unit tests: Linux, macOS, Windows |
| window-chrome.json cache for the same desktop, opened on next time (linux) | yes |  | shell/src/windows/chrome.rs take_cache, FileCache | takes_last_times_findings…, opens_on_what_it_opened_on_last_time… | its unit tests: Linux, macOS, Windows |
| gdbus monitors stopped on exit (linux) | partly | FollowedChrome::stop has no caller in app/. Monitors aren't killed as Althar goes; each ends only when it next writes to the closed pipe | none called | none | nowhere |

### windows/desktop.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Family, session, window manager; decision (mac/frame/drawn/bare), look, tone, layout, every parser | yes |  | shell/src/windows/desktop.rs | desktop.rs, about 45 tests; e2e window (KDE) | Linux, in the app |
| Double-click on the bar maximizes, as the desktop has it | yes |  | app/src/chrome.rs:81; kit-chrome/src/window_drag.rs | desktop.rs | its unit tests: Linux, macOS, Windows |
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
| (native only) Dock quit, logout, shutdown wait for the answer | yes | more than Electron | app/src/main.rs:537; gpui patch 59; app/src/signals.rs | app/tests/launch.rs | its unit tests: Linux, macOS, Windows |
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
| Notifications actually shown by the system | partly | Linux: talks to org.freedesktop.Notifications directly, never the portal. The current Flatpak manifest grants no talk-name for it, so a native Flatpak would show none (no native Flatpak is packaged today). Mac: none from a build with no bundle. attention/mod.rs:10-12's comment that Mac/Windows show none is out of date | shell/src/attention/{bus,banners,toasts}.rs | toasts/banners tests; the system itself unverified | its unit tests: Linux, macOS, Windows |
| Dock/launcher count: this computer's plus every workspace's, redrawn on switch change and when a workspace goes (mac) | partly | Mac: the badge is set only in Told::Waiting, with this computer's count alone. Workspaces' counts never join, workspace_gone and the badge switch don't redraw it. The right total goes to Banners::count, which is a no-op (banners.rs:86). Windows none, as Electron | linux: attention/bus.rs launcher_count; mac: app/src/main.rs:1106-1111, app/src/dock.rs:101 | counts_each_workspace_s_waiting… (fake desktop, so doesn't catch the Mac gap); e2e app | its spec has run on Linux alone |
| Waiting count to the edge's mark | yes |  | app/src/main.rs:1112 | none | nowhere |
| Work running holds updates back and keeps the computer awake; the runtime going clears both | yes |  | shell/src/attention/mod.rs:206-210,249; services.rs:155,428 | attention tests; e2e app | Linux, in the app |
| Workspace attention heard / gone | yes |  | app/src/elsewhere.rs:109-122 | e2e workspaceWork | Linux, in the app |
| Settings: notification state, test notification (replaces the last), system settings opened, state then forgotten (mac/win (state); all (test)) | yes |  | shell/src/attention/mod.rs:299-412; app/src/window_host.rs:802-818 | says_what_became_of_each_notification… | its unit tests: Linux, macOS, Windows |
| Refused hold said in Settings and logged | yes |  | shell/src/attention/mod.rs:163-173; app/src/window_host.rs:798 | where_the_system_won_t_hold… | its unit tests: Linux, macOS, Windows |
| Power source followed: on-battery/on-ac events, plus each minute on Linux (mac/win (linux too where UPower says it)) | partly | no events anywhere, only the 60 s look, so plugging or unplugging acts up to a minute late | shell/src/attention/mod.rs:280-291 | awake.rs holds_on_battery_only… (logic); e2e app drives the change by a hook | Linux, in the app |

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
| A switch for each kind, unknown as a call; silent/system/named sound; count switch | yes |  | shell/src/attention/notify.rs:12-44 | notify.rs tests | its unit tests: Linux, macOS, Windows |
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
| Island 600×640 centred on the notch, no focus, no shadow, over the menu bar, every Space and full screen, click-through but on what it draws (80 ms) (mac) | partly | only a notch on the primary screen. hiddenInMissionControl isn't set (GPUI's collection behaviour has only all-Spaces and full-screen auxiliary). The module says nobody has seen it on a real notch | app/src/island.rs:192-366; gpui patch 21 | shell edge island tests; no e2e uses ALTHAR_FAKE_NOTCH | its spec has run on Linux alone |
| Notch looked for again 400 ms after a display is added, removed or changed; island moved or redrawn for a new size (mac) | no | looked for once at start (island.rs:17-20 says so) |  | none |  |
| Island hides while an Althar window is in front, comes back at rest; focus settles 120 ms (mac) | yes |  | app/src/island.rs:316-366; shell edge Front | althar_is_in_front_once…, the_island_hides… | its unit tests: Linux, macOS, Windows |
| Mark in the menu bar/tray: tooltip, dot while something waits, click toggles the sheet, menu off a Mac | yes |  | app/src/tray.rs; app/src/edge.rs:326-340 | tray.rs test; e2e inTray (a stand-in tray) | Linux, in the app |
| Mac's mark leaves the menu bar while Althar is in front, after the 120 ms settle (mac) | partly | no settle for the mark: moving between two Althar windows takes it out and in (possible flicker), and closes the sheet | app/src/edge.rs:201,214; app/src/windows.rs:467-484 | none | nowhere |
| Mark's colour follows the taskbar (Windows, SystemUsesLightTheme) as it changes (win) | partly | read right when drawn, but nothing redraws the mark when the theme changes, only when the waiting count changes (scheme_now fires once with None off Linux) | app/src/edge.rs:302-314 | none for the redraw | nowhere |
| Mark's colour follows the desktop's scheme (linux) | yes |  | app/src/edge.rs:153-163,290 | scheme.rs has_a_light_mark… | its unit tests: Linux, macOS, Windows |
| Tray asked afresh each time (Settings, Quit, last window closed); the mark is put there even with no tray, so it shows once a panel comes (linux) | partly | asked once at start and kept. With no tray then, no mark is ever put, and Settings and Quit go on saying none; a tray that goes later is still taken as there, so closing the last window can leave Althar out of reach | app/src/edge.rs:164-179,207-223 | none | nowhere |
| Sheet 360 wide, fitted to its content, gone on blur (mac, win) | partly | Mac: opens on the primary screen only (top right there, if the click was on another's menu bar). A sheet that grows keeps its top, so over a taskbar at the foot it can be off its place | app/src/edge.rs:351-445,485 | none | nowhere |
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
| Online said at start and on change, every 2 s (win (missing); mac (approximate)) | partly | Windows: always online, so work never waits out a lost connection there. Mac: read from the interfaces, not reachability | shell/src/runtime_process/online.rs; services.rs:380-392 | online.rs; e2e connection | its spec has run on Linux alone |

### runtimeProcess/restarts.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| 3 restarts a minute, then give up; stays on quit or a stopped store; retry starts | yes |  | shell/src/runtime/restarts.rs | restarts.rs, 3 tests; shell/tests/host.rs | its unit tests: Linux, macOS, Windows |

### runtimeProcess/runtimeAttention.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| WatchAttention over an internal connection for each launch, unknown events passed over, failure logged | yes |  | shell/src/runtime_process/attention.rs; services.rs:513 | e2e app | Linux, in the app |

### runtimeProcess/runtimeProcess.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Runtime started with main's environment (ALTHAR_PROFILE, WORKTREES, CHOSEN_WORKTREES, APP_VERSION, LOCALE_IN_USE, LOGS, COMPILE_CACHE, LAG_LOG, DEVELOPMENT, ACCOUNTS, NODE) | yes | also strips NODE_*, sets the proxy, system CAs and malloc tunables | shell/src/runtime/launch.rs:152-262 | gives_the_runtime_what_electrons_main_gives_it… | its unit tests: Linux, macOS, Windows |
| Output kept in runtime.log | yes | passing it on to the terminal in development wasn't checked | shell/src/runtime/host.rs:617-625 | shell/tests/host.rs | its unit tests: Linux, macOS, Windows |
| Startup stage shown in the window | yes | the stage goes to stderr, not main.log | app/src/here.rs:118-123 | e2e startup | Linux, in the app |
| Crash: restarted, each window reconnects | yes | screens stay as they were, no reload | app/src/here.rs:92-112; shell/src/runtime/host.rs:539-593 | shell/tests/host.rs; e2e restarts | Linux, in the app |
| Keeps stopping: crash report, an error box, then Althar quits | partly | reported and logged as "quitting", but Althar doesn't quit: the window shows the words with no button (no Try again, no Quit). With no window open nothing is said and Althar stays with no runtime | shell/src/services.rs:435-442; app/src/here.rs:106; window/src/views/window.rs:1607 | services.rs test (the log line alone) | its unit tests: Linux, macOS, Windows |
| Runtime can't be started at all (no Node or bundle) | partly | writes to stderr and exits 1 before any window: from the desktop, Althar silently doesn't open. Electron's failing starts end in the error box | app/src/main.rs:222-228 | none | nowhere |
| Store failure or a profile in use shown in every window, Try again, reason logged | yes |  | app/src/here.rs:125-147,279-292; services.rs:480-503 | store_failure.rs; e2e profileInUse, update | Linux, in the app |
| Show the copy in the file manager (win, linux) | partly | uses its own show_in_folder. Windows: runs `xdg-open`, so nothing opens. Linux: opens the folder without selecting the file. The shell's right one, shell/src/system/open.rs:41 (Explorer /select, FileManager1), isn't used here or in app/src/worker_copy.rs:153 | app/src/here.rs:295-389 | e2e update (a hook catches the path) | Linux, in the app |
| Asks answered, or as nothing once the runtime goes: facts, names, work, own servers/skills, folder grants | yes |  | shell/src/runtime_process/asks.rs; runtime/host.rs:501-516 | asks.rs; host.rs answers_as_gone… | its unit tests: Linux, macOS, Windows |
| settledAmong asked | no | nothing asks at start which owners are over, so pages' leftovers from before may stay (browser/'s use, confirm there) | shell control message exists (runtime/host.rs test); never posted from app/ or services.rs | host.rs (the message alone) |  |
| Ports the runtime listens on, for canvases | yes |  | app/src/control.rs:77; app/src/pages.rs | control.rs | its unit tests: Linux, macOS, Windows |
| Usage events checked by time; crashes reported | yes |  | shell/src/services.rs:468-479 | e2e usage, crashReports | Linux, in the app |
| Meter, command line, first screen, accounts, language told to a runtime that starts later | yes |  | shell/src/runtime/host.rs:188-204,334 | tells_each_launch_the_last_of_how_things_stand… | its unit tests: Linux, macOS, Windows |
| Window's port, 15 s before "didn't start" | yes |  | app/src/here.rs:39,154-210 | none by name | nowhere |

### runtimeProcess/storeFailure.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Message checked; the copy shown from ~ (win) | partly | on Windows the home is read from HOME alone (not USERPROFILE), so the full path is shown | shell/src/runtime_process/store_failure.rs; app/src/here.rs:65 | store_failure.rs | its unit tests: Linux, macOS, Windows |

### runtimeProcess ("show the backup")

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Copy from before an update shown in the file manager (win, linux) | partly | This second show_in_folder runs xdg-open on Windows (fails) and on Linux opens the folder without selecting; shell/system/open.rs:41 does both right. app/worker_copy.rs:153 also calls show_in_folder: check which one it imports | app/here.rs:365 | update.spec | Linux, in the app |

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
| failure to hear a workspace is written to main.log | partly | eprintln to stderr, not main.log | app/src/elsewhere.rs:119 | none | nowhere |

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
| usage events home_pairing, home_ssh_check, home_wsl_check, home_connection | no | Options.usage is left at its default no-op (controller.rs:138); app/src/elsewhere.rs never sets it, though shell/src/diagnostics/usage.rs:186-196 allows the events. Nothing is sent | CE/controller.rs:121 raises them; no app wiring | CLI tests the raising only |  |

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
| editors found on this computer by main itself (editorsHere) | partly | asks this computer's runtime (ListEditors); offers none while that runtime isn't running | app/src/editors_elsewhere.rs:26 | none | nowhere |

### workspaces/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| actions on a workspace forgotten while its window is still open (editors, update, this computer's servers/skills, pictures) | partly | native looks up the saved list, so all four stop (update/check returns an empty error string); Electron uses the window's own state and goes on | app/src/windows.rs:285, workspace_updates.rs:134, main.rs:1016,353 | none | nowhere |
| pairing code read: origin, workspace id, expiry, relayed; expired refused | yes |  | app/src/elsewhere.rs:479 | WN workspaces_connect; CO https_workspace; pairing.spec | Linux, in the app |
| device is listed on the workspace under this computer's host name (120 max), at pairing and owner claim (win affected) | partly | host name read only under cfg(unix); on Windows it is always the generic words computer_name (shell/src/diagnostics/crashes.rs:57 already reads COMPUTERNAME) | app/src/elsewhere.rs:65 | none | nowhere |
| connect a window: device key for HTTPS; owner key over SSH else socket; "could not start" where the key can't open | yes | one connection per workspace, shared by its windows, not one per window | CE/connections.rs:263,332 | CLI elsewhere_connections (13); workspaces.spec, pairing.spec | Linux, in the app |
| drop says disconnected and why, screens stay; Reconnect only on the person's press | yes | window isn't reloaded | CE/connections.rs:480,165 | CLI; workspaces.spec, pairing.spec | Linux, in the app |
| relay names said by the workspace are kept, validated, for next time | yes |  | CE/connections.rs:441; CE/controller.rs:407; CE/store.rs:457 | CLI "keeps_the_relay_names…", elsewhere_store | its unit tests: Linux, macOS, Windows |
| security-key page for a permission answer and key enrolment on a paired workspace; one at a time; given up when the connection goes | yes | a browser that fails to open is only logged (eprintln, app/src/elsewhere.rs:281) and the wait runs its 90 s; Electron fails at once | CE/approvals.rs:39,47,58; CT/https.rs:212,240,274 | CLI "answers_a_paired_workspaces_permission…"; CO https_workspace (2) | its unit tests: Linux, macOS, Windows |
| permission handlers of a remote window's session, sender/main-frame IPC checks, partitions, 24-process cap, preload ports | not needed | no web page or IPC in the native window; own store per workspace via app/src/windows.rs:329 |  |  |  |
| WSL look cached 5 s, afresh on Look again (win) | yes | no cache: `fresh` ignored, always read; no overall 20 s limit (10 s per command) | app/src/elsewhere.rs:523, setups.rs:144 | SH workspaces_wsl_parts | its unit tests: Linux, macOS, Windows |
| set-up refused inside Flatpak, and a distro refused off Windows (linux flatpak / mac,linux) | yes |  | app/src/elsewhere.rs:494,507 | WN workspaces_connect (words) | its unit tests: Linux, macOS, Windows |
| newest host release: kept 10 min, fresh on ask, failure not kept and logged | yes |  | app/src/workspace_updates.rs:83 | WN workspaces_updating; SH workspaces_release | its unit tests: Linux, macOS, Windows |
| update refused with "only over SSH or WSL" for a paired workspace | partly | says "can't be reached" (unreachable) instead of words.onlySsh; only seen if the window offers it | SW/update.rs:412 | none | nowhere |
| a distro is kept running once a window connects to its workspace (win) | no | WslKeepers exists only inside AppSetups (app/src/setups.rs:89) and is used only by a setup; CE/connections.rs / app/src/elsewhere.rs never call keep. The distro and its tasks stop after the last window closes |  | keeper unit only |  |
| at start, a distro already running with a saved workspace in it is kept running (win) | no | no startup look; look_at_wsl is only called from the connect dialog |  | none |  |
| forgetting the last workspace in a distro lets its keeper go (win) | no | CE/connections.rs:204 does nothing for WSL |  | none |  |
| quitting stops every keeper (win) | no | app/src/setups.rs:155 stops only the setup; the keeper's wsl.exe isn't in run.rs's RUNNING list either, so `sleep 2147483647` can outlive Althar and hold the distro up | none (WslKeepers::stop at SW/wsl/keeper.rs has no caller) | SH workspaces_wsl_parts tests stop() alone |  |
| WSL folder picked or dropped is held by id, opened on New project in its distro only (win) | yes |  | app/src/window_host.rs:145-163; CE/controller.rs:659,717; SW/wsl/paths.rs:76 | CLI "opens_a_distros_workspace…"; WN new_project_wsl_folder; SH wsl_parts | its unit tests: Linux, macOS, Windows |
| this computer's MCP servers offered on a workspace's window by name and variables; asked in a system dialog, Cancel default | yes | dialog can attach to the window in front, not necessarily the asking one | app/src/tools_here.rs:47,54,90 | CLI elsewhere_servers; WN settings_from_this_computer; workspaceTools.spec | Linux, in the app |
| this computer's GitHub skills offered, shape checked, bad shape logged | yes | the bad-shape line goes to stderr, not main.log | app/src/tools_here.rs:143 | CLI; WN settings_from_this_computer | its unit tests: Linux, macOS, Windows |
| orderly quit: connections, keys, glances, setup, workers, updates stopped (12 s limit) | partly | all but the keepers (above); no 12 s wait, needed only for child processes | app/src/elsewhere.rs:360; app/src/workers.rs:232; app/src/main.rs:1177 | none | nowhere |
| dev-only ALTHAR_HOST_RELEASE_KEY, ALTHAR_HOST_RELEASE_MANIFEST, ALTHAR_SSH_TOOLS | yes | gated by test-hooks or debug build instead of app.isPackaged | app/src/workers.rs:41,57; app/src/elsewhere.rs:378 | workspaceSetup.spec | Linux, in the app |

### workspaces/glances.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| projects a window reports, validated (200 max, https remotes, inks, counts), live while connected, else names and inks | yes |  | CE/glances.rs:151,222+; app/src/main.rs:963 | CLI elsewhere_glances; WN workspaces_manage; workspaces.spec | Linux, in the app |
| home-glances.json: 60 per workspace, 1 MiB, pruned, unreadable ignored | yes | written at once with fsync on the window's thread at each change, not 1 s debounced off it | CE/glances.rs:261,329 | CLI elsewhere_glances | its unit tests: Linux, macOS, Windows |

### workspaces/main.ts/process.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| dialed through the relay only while Accounts is on; Accounts off re-dials those without it | yes |  | CE/dialing.rs:15,30; app/src/window_host.rs:861 | CLI (3 relay tests) | its unit tests: Linux, macOS, Windows |

### workspaces/owner.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| claim-owner over SSH after a set-up or update; 3 min; other workspace or refusal only logged (all (flatpak affected)) | partly | in a Flatpak it runs /usr/bin/ssh, not /app/bin/althar-host-ssh (app/src/setups.rs:32); logged at warn | SW/owner.rs:93; app/src/setups.rs:41 | SH workspaces_owner (3), workspaces_setup, workspaces_update | its unit tests: Linux, macOS, Windows |

### workspaces/pictures.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| a workspace's pictures by digest over its connection, kept in home-pictures apart from this computer's | yes | same picture asked twice at once is fetched twice; no retry on a fresh connection after a drop | app/src/pictures.rs:97,135,169 | app/src/pictures.rs unit; workspaceWork.spec | Linux, in the app |
| a thread's file (PDF, video, workbook, picture) read in pieces from the workspace for the viewer | yes | whole file read before it shows, not on demand; no second try after a drop | window/src/shared/files/viewing.rs:145 | WN files_viewer; viewer.spec (this computer only) | Linux, in the app |
| a canvas version's picture or file read from the workspace (ReadCanvasPiece / ReadPicture) | no | canvas_file reads only this computer's artifacts folder; no ReadCanvasPiece call exists in native, so a picture canvas on a workspace elsewhere can't draw | app/src/pages.rs:1095 | none |  |

### workspaces/process.ts, connection/connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| a process per connection, its messages, 45 s deadline and forced kill, log silencing, locale env | not needed | connections run in-process on threads (SW/transports.rs:142) |  |  |  |

### workspaces/process.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check of a host given up as the window cancels ends its ssh | yes | cancelled says "could not start" (app/src/elsewhere.rs:222) rather than "cancelled" | SW/transports.rs:173 | transports.rs unit "a_check_given_up_ends_its_ssh" | its unit tests: Linux, macOS, Windows |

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
| adds servers in turn, 30 s to open, 200 s each, errors in the workspace's words, pressed again gives up quietly | partly | uses the window's connection, so the 30 s never applies; Signal::abort is never called when the window or connection goes, so a drop yields one connection error per remaining server instead of ending with "silent on X" | CE/servers.rs:288,327; app/src/tools_here.rs:134 | CLI elsewhere_servers; workspaceTools.spec | Linux, in the app |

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
| homes.json v1/v2, WSL apart, 50/384 KiB caps, unsafe file or folder refused and never overwritten, dedupe, atomic | yes | on read, relay names aren't checked (Electron refuses the file); read and written on the window's thread | CE/store.rs:267-498 | CLI elsewhere_store (8) | its unit tests: Linux, macOS, Windows |
| names, SSH targets, distros, pairing origins validated | yes |  | CE/store.rs:50-136 | CLI elsewhere_store | its unit tests: Linux, macOS, Windows |

### workspaces/update.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check what an update changes (release-info vs newest manifest): none / api / data | yes |  | SW/update.rs:234,438 | SH workspaces_update; WN workspaces_updating | its unit tests: Linux, macOS, Windows |
| update: one per workspace, confirm a data move, 16 min, 0.1.0 download tried 3 times, claim after, trouble in words, full text logged | yes | logged at warn | SW/update.rs:134,173,464-532; app/src/workspace_updates.rs:39 | SH workspaces_update (10); WN workspaces_updating | its unit tests: Linux, macOS, Windows |
| the update runs the very ssh the connection runs, wsl.exe by full path (flatpak, win) | partly | Flatpak: /usr/bin/ssh instead of /app/bin/althar-host-ssh. Windows: bare "ssh.exe" and "wsl.exe" found by PATH instead of System32\OpenSSH\ssh.exe and System32\wsl.exe | app/src/setups.rs:32; app/src/workspace_updates.rs:67 | none | nowhere |

### workspaces/workerMain.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| add/check/reach/sign in only from this computer's or an SSH workspace's window | yes |  | app/src/workers.rs:263; app/src/elsewhere_host.rs:233 | none in app; WN computers_* use fakes | nowhere |
| release able to add a worker: kept 10 min, afresh on ask, failure not kept | partly | the two main.log lines (what was found, why not) aren't written | app/src/workers.rs:114,328 | WN computers_worker_release, settings_add_worker; computers.spec | Linux, in the app |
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
| one hidden wsl.exe keeper per distro, restarted if its distro stopped (win) | partly | module complete; used by set-up only (see main.ts keeper rows) | SW/wsl/keeper.rs | SH wsl_parts, wsl_live | its unit tests: Linux, macOS, Windows |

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
| over SSH signs in as owner, else falls back to the account's socket | partly | the fallback needs AuthenticationFailed. A host from before owners ends ssh with "--device-id requires revoke-device" on stderr, which native discards (ssh.rs:355), so it gets HostUnavailable and no fallback | CT/ssh.rs:400,471 | CO ssh_bridge (7); this case untested | its unit tests: Linux, macOS, Windows |
| why WSL failed: distro gone, WSL not installed, won't start, silent, naming the distro (win) | no | words.main.processes.connection.wsl.* unused; a WSL check or connection says "The SSH host…" | CT/wsl.rs:211; SW/transports.rs:202 | none |  |
| ssh used in a Flatpak is the way out to the device's own (linux flatpak) | partly | ssh_program looks for FLATPAK_ID in the environment already stripped by ssh_environment (no FLATPAK_ID in its list, ssh.rs:270), so it always picks /usr/bin/ssh | CT/ssh.rs:305; SW/transports.rs:58-68 | none | nowhere |
| ssh.exe / wsl.exe run with no console window (windowsHide) (win) | no | spawn sets no CREATE_NO_WINDOW, and the app is windows_subsystem="windows" (app/src/main.rs:15): a console window would show for each SSH or WSL connection | CT/ssh.rs:336 | none |  |
| paired HTTPS/WSS: pinned key, own address 4 s then relay names on 443 | yes |  | CT/https.rs:152-205 | CO https_workspace; pairing.spec | Linux, in the app |

### connection/bridge.ts, connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| why SSH failed to connect or check: host key refused, key refused, OpenSSH missing, each with what to do | no | no SshHostKeyRejected / SshAuthenticationFailed / SshUnavailable in native: a connection always says "did not become ready", a check always "did not answer" | CT/ssh.rs:336 (stderr null); SW/transports.rs:202 | CO "says_the_host_didnt_become_ready…" asserts the generic line |  |

### connection/connection.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| check: `status --json` must say state ready, 16 KiB at most, 30 s over SSH, 60 s in WSL | partly | `state` isn't looked at; last JSON line taken (banners tolerated); 60 s for both; 1 MiB cap | SW/transports.rs:40,164,173 | transports.rs unit; workspaces.spec | Linux, in the app |
| pairing: exchange signed, then one connection to prove it | yes | I didn't read the end of https::pair | SW/transports.rs:224; CT/https.rs:388 | CO https_workspace; pairing.spec | Linux, in the app |

## browser

### browser/addresses.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| only http/https at top; about/data/blob also in frames; file, scheme or address refusal | yes |  | web/src/addresses.rs:78 | rules:loads_web_pages…, refuses_files…, lets_a_frame…; e2e browser, leadDrivesPage | Linux, in the app |
| typed address: scheme kept, http for local hosts, https elsewhere, words with spaces refused | yes |  | web/src/addresses.rs:159 | rules:reads_a_typed_address…; e2e browser | Linux, in the app |
| sign-in pages of Claude, GitHub, GitLab, Linear recognised by host + path | yes | same table | web/src/addresses.rs:262 | rules:finds_claudes_githubs…; e2e browser, leadDrivesPage | Linux, in the app |
| shown address in the bar (no https://, no lone /) | yes |  | web/src/addresses.rs:273 | rules:shows_an_address…; pane.rs unit; e2e browser | Linux, in the app |
| outsideOf: only web addresses go to the person's browser | yes | wired check is refusal_of / an http(s) prefix rather than outside_of | web/src/addresses.rs:97 (pure fn only in tests); the wired equivalents are web/src/beside.rs:800 and web-view/src/lib.rs:482 | rules:is_any_web_pages_address…, is_never_a_file… | its unit tests: Linux, macOS, Windows |

### browser/guards.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| navigation verdict, sign-in in a frame left alone | yes |  | web/src/guards.rs:19, wired web-helper/src/schemes.rs:402 | rules; live:a_page_beside_the_conversation_goes_only_where_the_guards_let_it; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| pop-up: web page in same view, sign-in outside, else refused | yes |  | web/src/guards.rs:34, wired web-helper/src/cef_page.rs:482 | rules:opens_a_pop_ups…; same live test; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| one permission only: sanitized clipboard write | yes | by CEF default, not by this fn; every prompt that reaches the handler is denied | web/src/guards.rs:71 (used only by tests); actual refusal cef_page.rs:614,641 | rules:gets_writing…; live:what_a_page_copies_is_on_the_system_s_clipboard… | engine alone: Linux, macOS, Windows |
| line says what a refused permission was | partly | notifications and geolocation are denied by CEF's Alloy runtime before the handler, so NO line appears (web/src/lib.rs note, live test comment); plain `midi` (non-sysex) not mapped; host is the page's own, not the requesting frame's (beside.rs:1052) | web/src/guards.rs:76, wired cef_page.rs:631,658 | rules:says_what_a_refused_request…; live guards test asserts denial only; e2e browser (camera only) | Linux, in the app; engine alone: Linux, macOS, Windows |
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
| window's PageState, line kinds, move words | yes | `run` is kept window-side (app/src/page_runs.rs) | web/src/beside.rs:75,94,113 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| runKnownOf: untrusted run facts over IPC | not needed | no IPC between window and pages |  |  |  |

### browser/bridge.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| every field of an agent call checked, with limits (selector 4000, address 8192, words 500, key 64, values 100, script/text 20000, wait 1–60 s) | yes |  | web/src/bridge.rs:291,495 | bridge:* (13) | its unit tests: Linux, macOS, Windows |
| runtime cancels a call: not begun → not done; under way → stops at next step; no reply sent | yes | a cancelled `evaluate` still runs to its end, as in Electron | app/src/pages.rs:297-323; driven.rs:302; acting.rs:283,765 | acting.rs:a_call_the_runtime_gave_up_on_presses_nothing | its unit tests: Linux, macOS, Windows |
| duplicate request id ignored while one is under way | partly | a repeat id overwrites and runs twice | app/src/pages.rs:308 | none | nowhere |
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
| page opens beside a conversation, in its owner's profile, sandboxed, with no bridge | yes | CEF helper process; CEF is downloaded the first time | web/src/beside.rs:889; app/src/pages.rs:731 | live:an_owner_s_page…, a_page_runs_in_chromiums_sandbox*; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| redirect or in-page link refused where the page was, and said | yes |  | web-helper/src/schemes.rs:373 | live guards test; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| sign-in goes to the person's browser at what was asked for: on a REDIRECT, the address the navigation set out for | partly | native opens the sign-in URL itself, not the original address (no `starting` kept) | schemes.rs:405; web-view/src/lib.rs:482 | none for the redirect case | nowhere |
| same, when nothing shows the page (out of sight, other conversation) | partly | only a drawn PageView calls open_url (web-view/src/lib.rs:482); with no view the line says it opened in the browser but nothing opens. An agent's page_open of a sign-in does open (driven.rs:608) | beside.rs:1047 (line only) | none | nowhere |
| single-page app routing itself to a sign-in (did-navigate-in-page): goes back, previous address opens outside | no | helper has no address-change handler; on_before_browse is not asked for pushState |  | none |  |
| address, back and forward in the bar follow in-page (pushState/hash) navigations | partly | address said only on loading-state change; no OnAddressChange. Likely stale after pushState (not run) | web-helper/src/cef_page.rs:409 | none | nowhere |
| failed load said with its host; aborted loads ignored | yes |  | cef_page.rs:430; beside.rs:978 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| "The page stopped" when its renderer dies, with Reload | no | helper implements no on_render_process_terminated; `Crashed` is said only when a page can't be made (web-helper/src/pages.rs:200,289,325) | beside.rs:1060 handles it; nothing sends it | none (pane.rs unit covers the words only) |  |
| (native only) the whole helper dies | partly | owner's page is dropped, the pane goes empty with no line, no Reload, address lost | beside.rs:1063; web-view/src/lib.rs:509 | web.rs unit covers PageEvent::Gone only | its unit tests: Linux, macOS, Windows |
| download refused, named, "Download in your browser" | partly | name is the URL's last path part, not Content-Disposition or the `download` attribute (a blob: shows its uuid) | cef_page.rs:581; beside.rs:982; pane.rs:701 | live guards test | engine alone: Linux, macOS, Windows |
| HID, serial, USB, Bluetooth choosers answered with none | partly | no explicit handler; relies on CEF Alloy offering no chooser (not verified) |  | none | nowhere |
| page asking to stay (beforeunload) as the PERSON leaves: page's to stop | partly | native always leaves, for the person too; unsaved work is lost silently | cef_page.rs:546 | none for the person | nowhere |
| same as an AGENT leaves: left, and the agent told | yes |  | cef_page.rs:554; beside.rs:972; driven.rs:332 | e2e leadDrivesPage | Linux, in the app |
| alert/confirm/prompt answered by the person | partly | drawn in the page. A dialog already open when a view starts watching is not drawn (Beside::watch, beside.rs:357, resends frame, address and title only). Prompt has no text field: OK sends the default | web-view/src/lib.rs:922-972, 305 | live:a_dialog_holds_the_page…; e2e leadDrivesPage (agent's answer) | Linux, in the app; engine alone: Linux, macOS, Windows |
| back, forward, reload, stop from the bar; clears failed/gone line | yes | also clears `preview` | beside.rs:748 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| keys in the page: ⌘/Ctrl+R, F5, ⌘[ ], Alt+arrows, ⌘L | yes |  | web-view/src/pane.rs:107,588 | pane.rs unit; e2e browser | Linux, in the app |
| ⇧⌘C (comment) and ⇧⌘D (dictate) from inside the page | yes | left to the window's own shortcuts | web-view/src/lib.rs:882 | pane.rs unit | its unit tests: Linux, macOS, Windows |
| pointing keys: Escape, arrows, Enter | yes |  | pane.rs:107; web/src/commenting.rs:122 | pane.rs unit | its unit tests: Linux, macOS, Windows |
| point at an element: crop, position, viewport, address; touch off meanwhile | partly | crop not shrunk to 1600px wide. Emulating a phone while pointing turns touch back on (beside.rs:578 ignores `pointing`) | web/src/commenting.rs:92,188 | live:a_page_is_pointed_at…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| still picture of the page behind the comment box / window menus (still, cover) | not needed | page is painted in the window, so menus and boxes draw over it |  |  |  |
| comments' pins drawn on their page, again after each load; which are gone | yes | redrawn on load only; same as Electron's dom-ready | commenting.rs:160; pane.rs:413 | live:a_page_is_pointed_at…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| comment reopened on its element, going back to its page first | yes |  | commenting.rs:139; pane.rs:387 | live:a_page_is_pointed_at… | engine alone: Linux, macOS, Windows |
| viewport chosen by the person; reload when phone↔computer | yes |  | beside.rs:512,780 | live:the_person_s_bar…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| hidden page laid out at its viewport's own full size (1280×800 for fit), scale 1 | partly | keeps the panel's last size and the last drawn scale; 1280×800 only until first shown. Agent's out-of-sight pictures and layout differ | beside.rs:455 (visibility only) | live test covers a never-shown page only | engine alone: Linux, macOS, Windows |
| at most 3 hidden pages awake; oldest sleep, not while a call is under way | yes |  | beside.rs:165,483 | live:pages_not_on_show_past_the_few…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| sleeping page wakes with its address, title, VIEWPORT and LOG MARK | partly | only url and title kept: viewport falls back to fit, log mark restarts at 0, page_state says "fit" and mark 0 | beside.rs:152,495,903 | live sleep test (address only); drive:carries_a_log_on… tests the unused argument | engine alone: Linux, macOS, Windows |
| refs from before a sleep refused as stale | partly | desk is new on waking and has no refs recorded, so an old ref is not refused by name; it goes to the driver | driven.rs:49,290 | none | nowhere |
| page's own address / download opened in the browser | yes |  | beside.rs:800; pane.rs:634 | live:the_person_s_bar…; e2e browser | Linux, in the app; engine alone: Linux, macOS, Windows |
| line dismissed; cleared by a new page | yes |  | beside.rs:794,951 | live:the_person_s_bar… | engine alone: Linux, macOS, Windows |
| close: cookies go where kept "until the page closes" | yes | folder removed 2 s later unless reopened | beside.rs:818 | live:a_page_s_cookies_go_as_it_closes… | engine alone: Linux, macOS, Windows |
| clear one owner's cookies and storage, then reload | partly | needs an open page; clears cookies, cache, and storage of sites in althar-sites.json, not HTTP auth cache | beside.rs:850,871 | live:clearing_a_page_clears… | engine alone: Linux, macOS, Windows |
| Settings › Browser: clear every page's cookies (clearAll) | no | AppHost does not implement clear_pages (only the elsewhere host forwards to it); the button is drawn and does nothing (settings/page.rs:868) | window/src/host.rs:371 default `None` | none (e2e browser only opens the section) |  |
| quit: clears where kept until quit | yes |  | beside.rs:234; app/src/main.rs:1198 | live:a_page_s_cookies_go… | engine alone: Linux, macOS, Windows |
| start: clears what a quit cut short left | yes |  | beside.rs:218 | none | nowhere |
| task settled: page closes and data goes | partly | with "as long as each site asks" Electron leaves the page open; native closes it | beside.rs:382; app/src/pages.rs:292 | live:the_runtime_s_page_calls… (close only) | engine alone: Linux, macOS, Windows |
| settled page's tab goes from the window (onClosed → forget) | partly | attach() acts only on the conversation on show; a page in a tab of its own keeps its tab, dead | app/src/pages.rs:697,710 | none | nowhere |
| window closed: its pages hidden, shown again in the next | yes |  | app/src/pages.rs:454-480,530 | e2e browser (windowAgain) | Linux, in the app |
| states of open pages for a window opened later | yes | window reads the keeper directly | app/src/pages.rs:417 | e2e browser | Linux, in the app |
| preview progress: files counted, told every 10 | yes |  | beside.rs:1037; pane.rs:254 | pane.rs unit; live:a_page_reaches_a_run… | engine alone: Linux, macOS, Windows |
| failed script or stylesheet of a worker run said | yes |  | beside.rs:1030 | live:a_page_reaches_a_run… | engine alone: Linux, macOS, Windows |
| file inputs show the system picker (Chromium's own in Electron) | partly | `accept` filters and folder inputs not passed on | web/src/web.rs:330,493; web-view/src/lib.rs:386 | live:a_file_input_pressed… | engine alone: Linux, macOS, Windows |
| page_state | yes | but see asleep row | driven.rs:528 | live:the_runtime_s_page_calls… | engine alone: Linux, macOS, Windows |
| page_open: guards, waits for load, offered to the window, words | partly | waits 15 s in all (Electron up to 15 s + 15 s); a sign-in with the page asleep leaves it asleep | driven.rs:345,580,591 | live:an_agent_drives…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_move, with no earlier/later page said | yes |  | driven.rs:389 | live:an_agent_drives…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_viewport | yes |  | driven.rs:417 | live:the_runtime_s_page_calls…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_snapshot, scope, limit, stale refs, still loading | yes |  | acting.rs:385; driven.rs:290 | acting.rs unit; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| page_screenshot at 1×: a Retina/HiDPI picture scaled down (all with scale > 1) | partly | no scaling: on a 2× screen the PNG should be twice the pixels while the words say "at 1×" (page device scale is the window's, web-view/src/lib.rs:980) | acting.rs:466-487 | tests run at 1× only; e2e leadDrivesPage at 1× | Linux, in the app |
| whole-page screenshot; falls back to what shows, and says so, when drawn scaled or it fails | partly | no fallback and no note "The whole page couldn’t be taken…"; tried at any scale, failure is an error | acting.rs:457 | live:an_agent_drives… (unscaled) | engine alone: Linux, macOS, Windows |
| element screenshot; outlines removed first | yes | clip can reach beyond the viewport; same crop rule | acting.rs:414,434 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| click, double, right, middle; disabled / out of view / covered said | yes |  | acting.rs:491 | acting.rs units; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| hover | yes |  | acting.rs:533 | e2e leadDrivesPage | Linux, in the app |
| type: replace, clear, submit, ignored typing set, mask noted | yes |  | acting.rs:556 | live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| press key or chord | yes |  | acting.rs:641 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| scroll | yes |  | acting.rs:659 | none | nowhere |
| select options | yes |  | acting.rs:687 | none | nowhere |
| wait: takes the time asked for, however slow each look; "The page closed while waiting" | partly | each look may take up to 15 s (agent.rs:49; 20 s with a rootless document), so a 1 s wait can overrun; page-closed wording absent | acting.rs:716,750 | live:an_agent_drives…; acting.rs unit | engine alone: Linux, macOS, Windows |
| evaluate: expression or statements, own world, 30 s | yes |  | acting.rs:784; agent.rs:157 | live:an_agent_drives… | engine alone: Linux, macOS, Windows |
| dialog: action hears it, others held, answered in words | yes | answered through the helper, not CDP | driven.rs:442; acting.rs:261 | acting.rs unit; live; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| dialog the PERSON answers: page's focus emulation and touch put back | no | DialogClosed only clears it; `relax` runs only when an agent answers or at the next action | beside.rs:975 | none |  |
| logs: console with where it came from, " (app.js:12)" | no | source file and line not added | beside.rs:1110 | live checks text only |  |
| logs: failed requests "GET url failed: …" / "answered 404 …" | yes | main-frame failures are "url: words" without the method | schemes.rs:258,315; beside.rs:1022 | live:a_page_reaches_a_run… (partly) | engine alone: Linux, macOS, Windows |
| "Meanwhile:" trouble counts only real failed requests | partly | refused downloads and refused addresses are logged as network entries, so counted as "failed requests" (Electron logs neither) | beside.rs:996,1009 | none | nowhere |
| calls on one page one at a time; queued ones dropped after the person used it | yes |  | driven.rs:299 | acting.rs units (yield); queue: none | its unit tests: Linux, macOS, Windows |
| stops while the person points | yes |  | driven.rs:282; acting.rs:287 | none | nowhere |
| "The lead is at work" line, 2.5 s fade, gone at once when the person acts | yes |  | beside.rs:633-654 | live:the_person_s_bar…; e2e leadDrivesPage | Linux, in the app; engine alone: Linux, macOS, Windows |
| no window open → said | yes | counts this computer's window only, not windows on other workspaces | driven.rs:626; app/src/pages.rs:424,530 | drive words only | its unit tests: Linux, macOS, Windows |
| Althar quitting → said | no | QUITTING unused; window-less words or no answer instead |  | none |  |

### browser/ipc.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| sender and argument checks, pins max 100 | not needed | no renderer or IPC |  |  |  |

### browser/main.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| runtime-ready: pages of tasks settled while Althar wasn't running are cleared | no | shell/src/runtime/control.rs:121 has SettledAmong but nothing in app/ sends it; beside.rs:217 says so too |  | shell unit for the message only |  |
| page call before pages are ready answered in words | partly | `hear` returns with no answer if set_up hasn't run | app/src/pages.rs:283 | none | nowhere |
| screenshot request answered with picture or reason | yes |  | app/src/pages.rs:330 | e2e screenshots | Linux, in the app |
| settled message closes pages | yes |  | app/src/pages.rs:292 | live | engine alone: Linux, macOS, Windows |
| drivePage / takeScreenshot / listenAs test hooks | yes |  | app/src/pages.rs:360-373; page_hooks.rs | used by e2e | Linux, in the app |

### browser/screenshots.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| page drawn offscreen at the viewport, fonts and two frames waited for, 1×, title | yes |  | web/src/shots.rs:115 | live:a_screenshot_is_taken_offscreen…; e2e screenshots | Linux, in the app; engine alone: Linux, macOS, Windows |
| whole page to 16000px; element by selector with its three errors; fit | yes |  | shots.rs:191-240 | same live test; shots.rs units | engine alone: Linux, macOS, Windows |
| 30 s limit, in words | partly | words only if late while loading; late afterwards the agent hears "Runtime.evaluate wasn't answered in time" | shots.rs:18,155 | none | nowhere |
| page never followed off http(s); said | partly | "went on to …" detected only until the first load ends; a page leaving during settling is refused but not named | schemes.rs:238; shots.rs:178 | live:a_shot_s_page_never_goes…; e2e screenshots | Linux, in the app; engine alone: Linux, macOS, Windows |
| canvas_look never reaches Althar's ports | yes | WebSockets by a SOCKS gate | web/src/gate.rs:50; schemes.rs:236 | gate.rs units; e2e screenshots | Linux, in the app |

### browser/screenshotWindow.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| nothing kept, no permission, no download, no window | yes | in-memory context per shot | web-helper/src/pages.rs:268; cef_page.rs:494 | live shot tests | engine alone: Linux, macOS, Windows |
| sound muted while drawing | no | no mute anywhere in the helper: a page that plays by itself may be heard |  | none |  |

### browser/workerTunnels.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| one tunnel a run, per owner, closed with the last page | yes |  | web/src/tunnels/mod.rs:104,146 | tunnels units | its unit tests: Linux, macOS, Windows |
| secret goes only with the tunnel's own page or where Althar sent it (30 s) | partly | "sent" read from CEF's transition type and ends with the load, no 30 s cap; a page's own history.back() to a tunnel counts as sent | tunnels/mod.rs:187; schemes.rs:337,390 | tunnels unit; live:a_page_reaches_a_run… | engine alone: Linux, macOS, Windows |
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
| older workspace: page read whole | partly | only for a workspace elsewhere; this computer's returns none | loopback.rs:731; app/src/tunnels.rs:137 | loop:reads_a_page_whole… | its unit tests: Linux, macOS, Windows |

### browser/workerPreviewTransport.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| sockets over the workspace connection, 32 KB pieces | yes |  | app/src/tunnels.rs:25,112-271 | app/src/tunnels.rs units (unix only) | its unit tests: Linux, macOS, Windows |

### browser/workerPreview.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| run's window for a workspace elsewhere: 1080×740, max 4, brought forward, confined to its run, nothing kept | partly | runs still opening are not counted (pushed at :128 after the window opens): a quick second press can open two or pass the limit; no engine → blank window | app/src/previews.rs:85; web-helper/src/pages.rs:214 | live:a_preview_reaches_its_own_run…; e2e none | engine alone: Linux, macOS, Windows |
| closes with its workspace's window | yes |  | app/src/previews.rs:142; windows.rs:779 | none | nowhere |
| spared from language reload | not needed | no renderer reload |  |  |  |

## canvases

### canvases/views.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| page canvas beside a conversation, per-project profile, own origin | yes |  | web/src/canvases/shown.rs:66; app/src/pages.rs:926 | live:a_canvas_version_is_drawn…; e2e canvases | Linux, in the app; engine alone: Linux, macOS, Windows |
| only versions a window shows or is downloading are served, in their own project | partly | versions opened are never let go, and the lookup ignores the project | shown.rs:102,135 | canv:are_nothing_for_a_version… (pure fn) | its unit tests: Linux, macOS, Windows |
| never reaches Althar's listeners, however named, sockets too | yes |  | web/src/gate.rs:157; schemes.rs:236 | gate.rs, live:no_socket_of_a_canvas…; e2e screenshots | Linux, in the app; engine alone: Linux, macOS, Windows |
| reaches the web as the project's network does (system proxy, PAC) | partly | an https:// proxy is skipped (gate.rs:185); PAC scripts run on Linux through pac.rs, others via the shell's network | gate.rs:157; app/src/pages.rs:117-131 | gate.rs, pac.rs, live:a_proxy_script…; e2e canvasProxy (linux, native only) | Linux, in the app; engine alone: Linux, macOS, Windows |
| permissions refused, downloads refused | yes | also lets canvases reach the local network when Chromium asks | cef_page.rs:581,641 | none | nowhere |
| link off its version: web link to the browser, else nowhere; frames of the web allowed | yes |  | rules.rs:94; schemes.rs:418 | canv:goes_on_within…; live:a_frame_of_a_canvas…; e2e canvases | Linux, in the app; engine alone: Linux, macOS, Windows |
| pop-ups to the browser | yes |  | cef_page.rs:493; web-view/src/lib.rs:482 | none | nowhere |
| light or dark as Althar's own setting (nativeTheme) for canvases, tokens.css and pages beside | no | nothing tells CEF the colour scheme (no setEmulatedMedia or equivalent); it follows what CEF reads of the system, or light |  | e2e boards "in dark" and boardDownload "in dark" run, but only take pictures of the canvas and assert the window's own appearance |  |
| "shown" (version seen) only for a load that didn't fail (no ≥400) | partly | said at the first painted frame of a page canvas, whatever the load's status | web-view/src/canvas.rs:93 | none for failure | nowhere |
| picture kept 1.8 s after drawing, 640 wide, JPEG 80, once a version | yes | taken from the drawn frame; not skipped if the window covers it (nothing covers it) | app/src/stills.rs:16-60 | stills.rs unit; e2e boards | Linux, in the app |
| picture not kept if the page loaded again or shows another version | partly | only checks the view still exists | stills.rs:60 | none | nowhere |
| ground of boards started each load, laid out as it was; locale; news heard | yes |  | web/src/canvases/ground.rs:184,346 | live:a_canvas_of_boards_is_laid_out…; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| view, page, board, zoom, tool changed from the window (`change`) | not needed | nothing calls it in either app: controls are on the ground | ground.rs:404 |  |  |
| pins on parts, found again, outline cleared | yes |  | ground.rs:423,451,486; app/src/pages.rs:1280-1318 | live:a_canvas_of_boards…; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| part pointed at: crop + place | partly | crop not shrunk to 1600px | ground.rs:265 | live; e2e boards | Linux, in the app; engine alone: Linux, macOS, Windows |
| keyboard back to the window for the comment | yes | comment box takes focus itself | window/src/features/canvases/view.rs:368 | e2e boards | Linux, in the app |
| boards' chip (title, Comment, close) | yes | set when the view is made | ground.rs:437; app/src/pages.rs:937 | e2e boards | Linux, in the app |
| page canvas's chip drawn inside the page (chip.ts) | not needed | window draws its own chip over the page | window/src/features/canvases/view.rs (CanvasPanelChip) |  |  |
| reload in the artifact's room | yes |  | web-view/src/canvas.rs:138; app/src/pages.rs:1276 | none directly | nowhere |
| still, cover | not needed | drawn in the window |  |  |  |
| middle button pans boards from anywhere | yes | distance by place in the page, not on the screen | web/src/canvases/pan.rs:62; web-view/src/lib.rs:584 | canv:is_kept_from_its_pages…; e2e boards | Linux, in the app |
| deleted canvas's storage goes | partly | does nothing where CEF isn't set up this launch | shown.rs:159; app/src/pages.rs:1030 | live:a_canvas_version_is_drawn… (forget) | engine alone: Linux, macOS, Windows |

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
| save dialog in Downloads, with the kind's file filter | partly | no file-type filter; nothing appends the extension if the person drops it | app/src/pages.rs:1146 | e2e boards, boardDownload (dialog answered by a hook) | Linux, in the app |
| folder dialog opens at Downloads, can create folders | partly | no starting folder given | app/src/window_host.rs:260 | e2e boards (hook) | Linux, in the app |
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
| HEIC/HEIF photo made a JPEG with /usr/bin/sips, 20 s, 64 MB (mac) | no | no converter anywhere. On a Mac shown_as_on (window/src/shared/files/shown.rs:67) still offers the photo; the raw HEIC goes to the viewer page as octet-stream (viewer.rs:88), so it cannot be drawn |  | window/tests/files_viewer.rs tests only the address `as=jpeg`; e2e none |  |
| elsewhere a photo opens in its own app (win/linux) | yes |  | window/src/shared/files/shown.rs:67; own_app.rs | files_viewer.rs | its unit tests: Linux, macOS, Windows |

### files/serveFile.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| thread file shown from its workspace, read in 2 MB pieces | partly | pictures ≤64 MB held whole; all others read WHOLE to a temp file first, so a long video doesn't start until all of it has come | window/src/shared/files/viewing.rs:146 | viewing.rs units; e2e viewer | Linux, in the app |
| ranges, 206/416, nosniff, no-store, strict policy | yes | served from the local copy | web/src/viewer.rs:119,135 | viewer.rs units | its unit tests: Linux, macOS, Windows |
| file changed as read, gone, too large, away: said | yes | too large: 64 MB for pictures natively read (Electron has no such cap) | viewing.rs:131,175,209 | e2e viewer (broken file) | Linux, in the app |
| .mov served as video/mp4 so Chromium plays it | no | served as video/quicktime | web/src/viewer.rs:106 | none |  |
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
| canAsk: not quitting and a window on this computer's workspace is open | partly | Counts any GPUI window (tray sheet, mac island, a window on another workspace), so it asks where Electron answers "Open the task in Althar…" (the ask then opens the window); quitting isn't checked | app/computer.rs:101,173 | none | nowhere |
| Whole display shared on Linux only with one display (linux) | yes |  | app/computer.rs:105 | ut:the_display_stays_shut_where_it_cant_be_shared | its unit tests: Linux, macOS, Windows |
| mac Screen Recording / Accessibility grants read, named when missing (mac) | yes |  | shell/computer/away.rs:137; sessions.rs:239 | ut:the_systems_grants_it_lacks_are_said_rather_than_asking_the_person | its unit tests: Linux, macOS, Windows |
| Protected windows = Althar's visible, unminimized windows | partly | Every GPUI window's bounds, with no visible/minimized filter: a minimized window still blocks its old area | app/computer.rs:149-156 | none (ut:display.rs tests only the geometry) | nowhere |
| An ask opens its thread in Althar's window | yes |  | app/computer.rs:209; app/windows.rs:271 | computerUse.spec | Linux, in the app |
| Runtime gone → all stop; task settled → its session stops | yes |  | app/here.rs:101; app/computer.rs:245 | none | nowhere |
| Screen locked → all stop | yes | Polled each second while a session exists, not an event; Linux reads logind LockedHint | shell/computer/away.rs; sessions.rs:738 | ut:away.rs | its unit tests: Linux, macOS, Windows |
| Another user's session takes the screen → stop (mac (native: all)) | yes | Also on Linux and Windows (Electron: mac only); polled | shell/computer/away.rs | ut:away.rs | its unit tests: Linux, macOS, Windows |
| Computer sleeps → stop | yes | Windows registration comes with GPUI's own on_system_wake (vendor/gpui/src/app.rs:1258) | app/computer.rs:221 | none | nowhere |
| Display added/removed/metrics changed → stop (linux X11) | partly | On X11 GPUI never reports it: gpui_platform_linux 0.3.0 calls displays_changed only from its Wayland client and on a connection switch (platform.rs:461). Fires on Wayland, mac, win | app/computer.rs:225 | none | nowhere |
| Cmd/Ctrl+Shift+Esc from anywhere stops all | yes | Pure Wayland has none, warned in main.log | app/hotkey.rs:30; app/main.rs:1156 | ut:hotkey.rs | its unit tests: Linux, macOS, Windows |
| Last window closed / quitting → stop, saying why | yes |  | app/windows.rs:795; app/main.rs:1187 | none | nowhere |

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
| Error's causes (up to 5) and frames sent | partly | App panics carry no frames, only " (at file:line:col)" in the message; one exception, no causes. Runtime stacks are parsed | shell/diagnostics/crash_reports.rs:241; crashes.rs:95 | ut:crashes.rs; crashReports.spec | Linux, in the app |
| Process gone badly (crashed, oom, abnormal-exit, launch-failed, integrity-failure) reported | no | `gone`, `gone_badly`, `gone_reason` exist but nothing calls them. A single runtime crash reports only the restart loop's end (services.rs:440); speech, computer driver and web helper never do | shell/diagnostics/crash_reports.rs:649 | none |  |
| "Runtime keeps stopping" report | yes |  | shell/services.rs:440 | ut:services.rs (log line) | its unit tests: Linux, macOS, Windows |
| Native crash said once next launch; remembered in desktop.json even with the switch off; at most 200 | partly | A marker, not a minidump (no dump on disk); covers the app's own process only, not web helper/speech/driver; an abort on Windows leaves none. Electron's old dumps still read | shell/diagnostics/crash_reports.rs:825; crashes.rs:82,142 | ut:crash_reports.rs, crashes.rs; crashReports.spec | Linux, in the app |

### diagnostics/crashes.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Hides project/repository names, asked of the runtime (2 s), learned names kept | partly | With no runtime, Electron reads the names from the SQLite store itself; native hides none | shell/services.rs:250-261; crash_reports.rs:458 | crashReports.spec (runtime up) | Linux, in the app |
| The window's own uncaught errors/rejections reported | not needed | No page; a window panic is the app's panic, process "main" | shell/diagnostics/crashes.rs:115 |  |  |
| Waits for prefs+install; release key; DO_NOT_TRACK; ALTHAR_FAKE_POSTHOG | yes |  | shell/diagnostics/posthog.rs:41; preferences/mod.rs:488 | crashReports.spec | Linux, in the app |

### diagnostics/lag.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Every 5 s logs main thread lateness over 100 ms (max/p99/mean) | yes | Sampled every 50 ms by timer, not a histogram | shell/diagnostics/lag.rs; app/main.rs:1332 | ut:lag.rs | its unit tests: Linux, macOS, Windows |

### diagnostics/lag.ts, logs.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Window's slow frames and presses in main.log ("Long frame in the window", "Slow press…", "More…") | no | Model and tests exist; nothing feeds or uses `Frames`, nothing logs it | window/shared/window/frames.rs:179 | wt:window_frames (unwired model) |  |

### diagnostics/launch.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| "Startup" stages with elapsed, duration, window id | partly | Only process-start, main-entry, runtime-ready, first-screen-drawn. Not logged: runtime-start, port-handed-over, renderer-entry, port-received, open-window-start, open-window-resolved, open.ts's per-stage lines, updater-start, updater-done; no window_id or duration. Runtime's stages go to stderr (app/here.rs:120) | shell/diagnostics/launch.rs; services.rs:467,561 | ut:launch.rs; startup.spec | Linux, in the app |
| First screen releases background work and tells the runtime; also at login or with no window | yes |  | app/main.rs:448; app/windows.rs:367,797 | ut:launch.rs; startup.spec | Linux, in the app |
| Keeps V8 compiled code 5 s after first screen | not needed | No JS in the app; the runtime still gets compile_cache (app/places.rs:125) | none for the app |  |  |
| Login item from a packaged app only; opened at login → no window (mac, win) | yes | Differences under loginItem.ts | shell/preferences/login.rs:33; app/main.rs:293 | ut:login.rs | its unit tests: Linux, macOS, Windows |

### diagnostics/logs.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| main.log: logfmt, 1 MB, 4 kept, a week, lines cut at 4,000 | yes |  | shell/diagnostics/logs.rs | ut:logs.rs; report.spec | Linux, in the app |
| "Althar started" with version, os, release, arch, packaged, pid (win) | partly | `native=true` for electron's version; `release` is empty on Windows (logs.rs:437) | shell/diagnostics/logs.rs:410 | ut:services.rs | its unit tests: Linux, macOS, Windows |
| Uncaught errors in main.log with stack | partly | Message, place and thread; no stack | shell/diagnostics/crashes.rs:115 | ut:services.rs | its unit tests: Linux, macOS, Windows |
| "A process of Althar's stopped" (type, name, reason, code) | no | Only "Runtime started"/"Runtime exited" are logged; speech, driver, web helper aren't |  | none |  |
| "Althar quitting" as quitting begins | no | Only "Althar quit" at the end (services.rs:659) |  | none |  |
| runtime.log: stamped, stderr tagged, 2 MB, 4 kept | partly | No week's pruning and no turning over of a stale file; lines cut at 16 KB, not 4,000 chars; not passed to the terminal in development | shell/runtime/log.rs | ut:log.rs; report.spec, startup.spec | Linux, in the app |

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
| home_pairing, home_ssh_check, home_wsl_check, home_connection sent | no | The app never sets the controller's `usage` option (app/elsewhere.rs has none), so it stays the no-op default | client/elsewhere/controller.rs:121,138,567,629,912,955 | none |  |

### diagnostics (net.fetch)

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| PostHog/reports/updates go through the system's proxy (mac, win, linux KDE/PAC) | partly | GNOME-family GSettings (manual) or env only; mac, Windows and KDE system proxies and PAC aren't read for these (system/proxies serves only web pages) | shell/net.rs:109; shell/runtime/proxy.rs:182 | ut:proxy.rs | its unit tests: Linux, macOS, Windows |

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
| Files copied in the file manager and pasted (linux) | partly | mac and Windows work through GPUI's clipboard (NSFilenamesPboardType, CF_HDROP). On Linux GPUI's clipboard reads only text and images (gpui_platform_linux 0.3.0 wayland/clipboard.rs; x11/clipboard.rs:82 has URI_LIST commented out): text/uri-list and x-special/gnome-copied-files are not read | kit-composer/src/composer/mod.rs:828-862 | files.spec (puts paths on the clipboard itself, so doesn't catch it) | Linux, in the app |
| A pasted picture file comes with its bytes, to go as an image (linux) | partly | Read by path as a dropped one on mac/win; Linux as above | app/window_host.rs:487 | wt:composer_adding, items_images | its unit tests: Linux, macOS, Windows |

### places/savePicture.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Original saved: safe name, extension by bytes, starts in Downloads, written aside then renamed | partly | Save dialog has no type filter; no 64 MB limit | app/save_picture.rs:77 | ut:save_picture.rs; savePicture.spec | Linux, in the app |
| A picture the window holds itself (`data:`: latest frame of computer use) saved | no | Its ImageRef has no address: saving fails with "cannot"; `data:` is refused too | app/save_picture.rs:80; window/features/task/computer_view.rs:122-137 | none |  |
| Works in a window on another workspace | no | ElsewhereHost leaves the trait's default: Save does nothing, answered as cancelled (window/host.rs:346) | app/elsewhere_host.rs (no save_picture) | none |  |

### places/storage.ts, places.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Profile, logs, task folders shown by path; one opened in the file manager, or why not | partly | A missing folder isn't said: open_external returns Ok once the opener starts (shell/system/open.rs:18) | app/window_host.rs:820,829 | about.spec (draws About) | Linux, in the app |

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
| Picker opens at the current place's parent, with title and message | partly | GPUI's picker takes a prompt only: no title, message or starting folder | app/window_host.rs:260; app/task_folders.rs:82 | none | nowhere |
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
| Pick a project's or account's folder, granted | partly | Account picker doesn't show hidden folders (Electron: showHiddenFiles) nor start at home; no title | app/window_host.rs:394 | wt:accounts_sign_in, start_first_project | its unit tests: Linux, macOS, Windows |
| Several folders; where a new repository goes; clone place and another | partly | "Another place" and new-repository pickers don't open at home and lose their button/title words | app/window_host.rs:405,422,434,447 | wt:new_project; newProject, newRepository, cloneInto specs | Linux, in the app |
| WSL folder known by its grant (win) | partly | Only from pick_folders and drops; pick_folder, pick_place, pick_clone_place grant without it. No window code asks wsl_folder of those today | app/window_host.rs:149,476 | wt:new_project_wsl_folder | its unit tests: Linux, macOS, Windows |
| Dropped folder granted, only a folder | yes |  | app/window_host.rs:466 | wt:start_first_project | its unit tests: Linux, macOS, Windows |
| Repositories found, by stable id, granted only if still the one | yes |  | shell/places/repositories.rs:175,257; app/window_host.rs:577 | ut:repositories.rs; firstRun, newProject specs | Linux, in the app |
| mac Files & Folders settings opened (mac) | yes |  | app/window_host.rs:456 | none | nowhere |

## preferences

### preferences/loginItem.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Offered on mac and Windows; `--hidden` on Windows; mac's own word (mac, win) | partly | mac needs SMAppService (macOS 13+), an error below that; both marked unverified in the file | shell/preferences/login.rs | ut:login.rs | its unit tests: Linux, macOS, Windows |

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
| Off in a package; changed only from source; kept; runtime told; relays off | partly | "From source" also needs debug_assertions or test-hooks: an unpackaged release build has them off | shell/preferences/flags.rs; app/window_host.rs:848; app/main.rs:198 | ut:flags.rs; featureFlags.spec | Linux, in the app |

### preferences/language.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Setting else system's; ALTHAR_LOCALE, ALTHAR_OFFER_PSEUDO in test builds | yes | Linux reads LANGUAGE/LC_ALL/LC_MESSAGES/LANG | shell/preferences/language.rs; app/main.rs:1279 | ut:language.rs; wt:window_language; language.spec | Linux, in the app |
| New language: menu, runtime, windows made again; previews and shots spared | yes |  | app/windows.rs:414 | language.spec | Linux, in the app |

### preferences/preferences.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| desktop.json written whole, a key at a time; damaged file turns usage, crash reports and command line off | yes |  | shell/preferences/file.rs:235; mod.rs:320 | ut:file.rs, mod.rs | its unit tests: Linux, macOS, Windows |

## report

### report/reports.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Opens from Help and from what went wrong, one a window; closed with its window | partly | One for the whole app (REPORTS_FROM = 0); `window_gone` (mod.rs:332) never called, so a report outlives a closed window | shell/report/mod.rs:220; app/window_host.rs:872 | wt:around; ut:report/mod.rs; report.spec | Linux, in the app |
| Screenshot of the asking window before the dialog (linux (window choice: all)) | partly | None on Wayland, nor on X11 with no compositor; takes the active, else first window, not the one that asked; waits 300 ms | app/window_host.rs:873-879; app/picture.rs | ut:app/picture.rs; report.spec | Linux, in the app |
| PNG over 3.5 MB goes as JPEG (Worker takes 4 MB); preview at 720 px | no | Always PNG at up to 1,600 px: LARGEST_PNG and WIDEST_PREVIEW (shell/report/mod.rs:41,45) are unused; a large one can be refused | app/window_host.rs:346 | none |  |
| 96 KB of main, runtime, agents logs; runtime facts within 8 s; install id | yes |  | shell/report/mod.rs:159 | ut:report/mod.rs; report.spec | Linux, in the app |
| System named as people do ("macOS 26.5", "Windows 10.0.…") (mac, win) | partly | mac says the Darwin kernel's version; Windows' is empty ("Windows ") | shell/services.rs:171 | none | nowhere |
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
| Without the runtime: migrations, names to hide and agents' versions read by main (SQLite read-only, CLI versions, adapters) | no | gather (shell/report/mod.rs:159) keeps `runtime: None`: agents and migrations absent, and project/repository names go UNMASKED in the logs sent, as after an update that couldn't move the store |  | none |  |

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
| "default" plays the system's beep (win) | partly | Windows: beep() has no branch, so silent | shell/system/sounds.rs:56 | none | nowhere |

### system/clipboard.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| A token alone: 20-400 chars, 7 prefixes, one word | yes |  | shell/system/clipboard.rs:19; app/window_host.rs:624 | ut:clipboard.rs; wt:connections_walk | its unit tests: Linux, macOS, Windows |

### system/sealing.ts, keyring.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Secrets sealed as Electron's safeStorage; no plain-text fallback; keyring named when missing (mac, win, linux) | partly | Opens Electron's v11 on Linux. mac's account name and Windows' path are unverified, by the file's own words. A failed open also marks `keyring: true`, with the portal's words (Electron off the portal: error + unreadable only) | shell/system/sealing.rs, oscrypt.rs; services.rs:367 | ut:sealing.rs, oscrypt.rs; shell/tests/workspaces_credentials.rs | its unit tests: Linux, macOS, Windows |

### system/keyring.ts

| Feature | Ported | What differs | In the native app | Tested by | Seen |
| --- | --- | --- | --- | --- | --- |
| Flatpak: seals with the Secret portal's per-app key (v12), session keyring as fallback (linux Flatpak) | no | v12 is neither made nor opened: a Flatpak person's sign-ins read unreadable and are asked again; seals go straight to the Secret Service (v11) | shell/system/sealing.rs:171 | none |  |
| Chooses gnome-libsecret on unrecognised desktops, KDE, Flatpak; honours --password-store (linux) | not needed | Chromium switches; native always asks the Secret Service | shell/system/sealing.rs:254 |  |  |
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
| Icon on the Dock at start and as chosen; Cobalt the moment a season ends (mac) | partly | The season timer is set once, for the icon at start: choosing a season's icon later sets none, and choosing another after starting on a season's icon still puts Cobalt on the Dock at the season's end, over the choice | app/main.rs:1139; app/dock.rs:77; app/window_host.rs:755 | ut:dock.rs; christmasIcons.spec (mac) | its spec has run on Linux alone |
| An editor's own icon, by id, in Settings › Editor (mac (where bundles exist)) | no | No Host member; editors listed without icons (Electron: bundleOf + thumbnail/file icon) | window/features/settings/sections_view.rs:292 (`picture: None`) | none |  |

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
| Downloads by difference (blockmaps, electron-updater's own) | partly | Whole file each time | shell/updates/updater.rs:180 | ut:updater.rs | its unit tests: Linux, macOS, Windows |
| Check for Updates… in the mac menu and About; dialog says what it found; Restart/Later (mac mostly) | partly | With no window open the dialog isn't shown (say_check returns); Electron shows it unattached | app/updating.rs:29,46; shell/updates/mod.rs:400 | ut:mod.rs, shell/windows/menu.rs | its unit tests: Linux, macOS, Windows |
| Every window told as it changes; quit question names a ready update | yes |  | app/window_host.rs:204; shell/services.rs:276 | none (update.spec is about the store's move, not the updater) | nowhere |
