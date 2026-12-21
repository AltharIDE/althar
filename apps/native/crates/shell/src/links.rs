//! Links that open Althar (apps/desktop/src/main/windows/appLinks.ts, and the parser it uses, contracts'
//! `draftLinkIn`): `althar://new?project=…&text=…` opens the project with the task drafted in its composer, waiting for
//! the person to send it. A link comes from anywhere on the web, so it is read here as anything from outside is: only a
//! plain draft comes out, or why it can't be followed. Nothing is sent, started or changed. Links are held until the
//! first window is open, so each opens in the scheme the person chose, then brings the window forward.

use regex::Regex;
use std::sync::OnceLock;

/// The scheme of a link to Althar.
pub const APP_SCHEME: &str = "althar";

/// The most a link's task may say, in characters: a long issue's description fits.
pub const DRAFT_LINK_TEXT: usize = 8_000;

/// The most its project may be named by, in characters: an id, or a repository's address.
pub const DRAFT_LINK_PROJECT: usize = 300;

/// The most a whole link may be, before it is read at all.
const LINK: usize = 128 * 1024;

/// The address a draft link starts with.
const DRAFT_LINK: &str = "althar://new";

/// Why a link can't be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It names no project.
    NoProject,
    /// It says too much.
    TooLong,
    /// Its words would be done as a command by the composer.
    Command,
}

/// What a draft link asks, read: the project it names and the task to draft there, or why it can't be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftLink {
    /// A task drafted in a project.
    Draft {
        /// The project's id or repository's address.
        project: String,
        /// The task, cleaned.
        text: String,
    },
    /// A link that can't be followed.
    Refused {
        /// Why.
        why: Refusal,
    },
}

/// JavaScript's whitespace, as `trim` and `\s` know it.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// What hides text: control characters and those that format it unseen.
fn hiding() -> &'static Regex {
    static HIDING: OnceLock<Regex> = OnceLock::new();
    HIDING.get_or_init(|| Regex::new(r"[\p{Cc}\p{Cf}]").expect("a valid pattern"))
}

/// Control characters but a tab and a line's end, and the characters that format text unseen, which would let a link
/// show the person one thing and say another to the agent that reads it. The joiners that writing needs stay.
fn without_hiding(text: &str, keep: &[char]) -> String {
    hiding()
        .replace_all(text, |m: &regex::Captures| {
            let c = m[0].chars().next().unwrap_or('\0');
            if keep.contains(&c) {
                c.to_string()
            } else {
                String::new()
            }
        })
        .into_owned()
}

/// A link's words as the composer takes them: its lines' ends as a line's end, nothing that hides what it says, no
/// space round it.
fn cleaned(text: &str) -> String {
    let lines = text.replace("\r\n", "\n").replace('\r', "\n");
    without_hiding(&lines, &['\t', '\n', '\u{200c}', '\u{200d}'])
        .trim_matches(js_space)
        .to_string()
}

/// Its project as the window shows it and the workspace looks for it: one line, with nothing in it unseen.
fn named(project: &str) -> String {
    without_hiding(project, &[])
        .trim_matches(js_space)
        .to_string()
}

/// Words a composer would take as one of its commands (`/model haiku`, `/clear`, or a lone `/word`) rather than send. A
/// path that only starts with a slash (`/api/users returns 500`) is words.
fn is_command(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    if !rest.chars().any(js_space) {
        return true;
    }
    let word: usize = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .map(char::len_utf8)
        .sum();
    word > 0 && rest[word..].chars().next().is_some_and(js_space)
}

/// A percent-decoded form value: `+` as a space, bad escapes left as they are, bytes read as UTF-8.
fn form_decoded(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len()
                && bytes[i + 1].is_ascii_hexdigit()
                && bytes[i + 2].is_ascii_hexdigit() =>
            {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(0));
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first value of `name` in a query, as `URLSearchParams.get` reads it.
fn query_get(query: &str, name: &str) -> Option<String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decoded(key) == name).then(|| form_decoded(value))
        })
}

/// What a draft link asks, or none for any other: another address of Althar's (`althar://pair`, the phone's), or none at
/// all. A link with no text opens its project with nothing drafted.
pub fn draft_link_in(given: &str) -> Option<DraftLink> {
    let trimmed = given.trim_matches(js_space);
    let head = trimmed.get(..DRAFT_LINK.len())?;
    if !head.eq_ignore_ascii_case(DRAFT_LINK) {
        return None;
    }
    if !matches!(
        trimmed[DRAFT_LINK.len()..].chars().next(),
        None | Some('/' | '?' | '#')
    ) {
        return None;
    }
    if given.encode_utf16().count() > LINK {
        return Some(DraftLink::Refused {
            why: Refusal::TooLong,
        });
    }
    // A URL's parser takes tabs and line ends out of what it is given.
    let url: String = trimmed[DRAFT_LINK.len()..]
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    let before_fragment = url.split('#').next().unwrap_or("");
    let (path, query) = before_fragment
        .split_once('?')
        .unwrap_or((before_fragment, ""));
    if !path.is_empty() && path != "/" {
        return None;
    }
    let project = named(&query_get(query, "project").unwrap_or_default());
    let text = cleaned(&query_get(query, "text").unwrap_or_default());
    if project.is_empty() {
        return Some(DraftLink::Refused {
            why: Refusal::NoProject,
        });
    }
    if project.encode_utf16().count() > DRAFT_LINK_PROJECT || text.chars().count() > DRAFT_LINK_TEXT
    {
        return Some(DraftLink::Refused {
            why: Refusal::TooLong,
        });
    }
    if is_command(&text) {
        return Some(DraftLink::Refused {
            why: Refusal::Command,
        });
    }
    Some(DraftLink::Draft { project, text })
}

/// A draft link for a project and its task, as [`draft_link_in`] reads it.
pub fn draft_link_of(project: &str, text: &str) -> String {
    let escaped = |s: &str| {
        let mut out = String::new();
        for b in s.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                    out.push(b as char)
                }
                _ => out.push_str(&format!("%{b:02X}")),
            }
        }
        out
    };
    format!(
        "{DRAFT_LINK}?project={}&text={}",
        escaped(project),
        escaped(text)
    )
}

/// A link to Althar among a launch's arguments, as Windows and Linux start it with one.
pub fn link_among<S: AsRef<str>>(argv: &[S]) -> Option<&str> {
    argv.iter().map(AsRef::as_ref).find(|arg| {
        arg.get(..7)
            .is_some_and(|head| head.eq_ignore_ascii_case("althar:"))
    })
}

/// Whether Althar says to the system that it opens `althar://` links as it starts: a packaged app on Windows, where its
/// installer doesn't.
pub fn claims_scheme(packaged: bool, platform: &str) -> bool {
    packaged && platform == "win32"
}

/// What of the system's app links reach: whether this is a packaged app, and the scheme Althar says it opens.
pub trait LinkApp {
    /// Whether this is the packaged app.
    fn is_packaged(&self) -> bool;
    /// Whether Althar already opens `protocol` links.
    fn is_default_protocol_client(&self, protocol: &str) -> bool;
    /// Says Althar opens `protocol` links.
    fn set_as_default_protocol_client(&self, protocol: &str) -> bool;
}

/// What a link does once there is a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkDoes {
    /// Draft the task in its project, or say why it can't be.
    Open(DraftLink),
    /// Bring the window forward as it was.
    BringForward,
}

/// Links as main is handed them, heard from the start, since macOS hands one over before the app is ready. Each waits
/// for the first window to be open, then opens the draft, or brings the window forward for another of Althar's links or
/// a second launch on none. Althar started on another link opens its window as any launch does.
pub struct HeldLinks<A: LinkApp> {
    app: A,
    held: Option<Vec<LinkDoes>>,
}

impl<A: LinkApp> HeldLinks<A> {
    /// Starts holding links for a launch with these arguments on this platform, queueing the one it started on when it
    /// reads, and saying the scheme is Althar's where the packaged app should.
    pub fn new<S: AsRef<str>>(app: A, argv: &[S], platform: &str) -> Self {
        let mut held = Vec::new();
        if let Some(link) = link_among(argv).and_then(draft_link_in) {
            held.push(LinkDoes::Open(link));
        }
        if claims_scheme(app.is_packaged(), platform) && !app.is_default_protocol_client(APP_SCHEME)
        {
            app.set_as_default_protocol_client(APP_SCHEME);
        }
        HeldLinks {
            app,
            held: Some(held),
        }
    }

    /// The app the links reach.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// A link handed over, from macOS's `open-url` or a second launch's arguments (`link_among`): what it does now if
    /// the windows are open, or none when it is held until they are.
    pub fn handed(&mut self, url: Option<&str>) -> Option<LinkDoes> {
        let does = match url.and_then(draft_link_in) {
            Some(link) => LinkDoes::Open(link),
            None => LinkDoes::BringForward,
        };
        match &mut self.held {
            None => Some(does),
            Some(held) => {
                held.push(does);
                None
            }
        }
    }

    /// The first window is open, or Althar started at login with none: what waited, in order; links go to the window
    /// at once from now on.
    pub fn windows_open(&mut self) -> Vec<LinkDoes> {
        self.held.take().unwrap_or_default()
    }
}

/// The command Windows opens an `althar://` link with, as Electron's `setAsDefaultProtocolClient` writes it: the app,
/// and the link as its one argument.
pub fn open_command(program: &std::path::Path) -> String {
    format!("\"{}\" \"%1\"", program.display())
}

/// Windows' own record of who opens a scheme's links, under the person's classes
/// (`HKCU\Software\Classes\althar`), as Electron's `isDefaultProtocolClient` reads it and `setAsDefaultProtocolClient`
/// writes it: `URL:althar` with an empty `URL Protocol`, and `shell\open\command` opening this app with the link.
/// Unverified: there is no Windows runner.
#[cfg(windows)]
pub struct RegistryLinks {
    pub packaged: bool,
}

#[cfg(windows)]
impl LinkApp for RegistryLinks {
    fn is_packaged(&self) -> bool {
        self.packaged
    }
    fn is_default_protocol_client(&self, protocol: &str) -> bool {
        let Ok(program) = std::env::current_exe() else {
            return false;
        };
        windows_registry::CURRENT_USER
            .open(format!(
                "Software\\Classes\\{protocol}\\shell\\open\\command"
            ))
            .and_then(|key| key.get_string(""))
            .is_ok_and(|command| command.eq_ignore_ascii_case(&open_command(&program)))
    }
    fn set_as_default_protocol_client(&self, protocol: &str) -> bool {
        let Ok(program) = std::env::current_exe() else {
            return false;
        };
        let classes = format!("Software\\Classes\\{protocol}");
        let written = (|| {
            let key = windows_registry::CURRENT_USER.create(&classes)?;
            key.set_string("", format!("URL:{protocol}"))?;
            key.set_string("URL Protocol", "")?;
            windows_registry::CURRENT_USER
                .create(format!("{classes}\\shell\\open\\command"))?
                .set_string("", open_command(&program))
        })();
        written.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Electron's app as links reach it, recording what Althar says to the system.
    struct Fake {
        packaged: bool,
        claimed: bool,
        said: Cell<u32>,
    }

    impl LinkApp for Fake {
        fn is_packaged(&self) -> bool {
            self.packaged
        }
        fn is_default_protocol_client(&self, _: &str) -> bool {
            self.claimed
        }
        fn set_as_default_protocol_client(&self, protocol: &str) -> bool {
            assert_eq!(protocol, "althar");
            self.said.set(self.said.get() + 1);
            true
        }
    }

    fn started(argv: &[&str], platform: &str, packaged: bool, claimed: bool) -> HeldLinks<Fake> {
        HeldLinks::new(
            Fake {
                packaged,
                claimed,
                said: Cell::new(0),
            },
            argv,
            platform,
        )
    }

    fn launched(argv: &[&str]) -> HeldLinks<Fake> {
        started(argv, "linux", false, false)
    }

    fn draft(project: &str, text: &str) -> LinkDoes {
        LinkDoes::Open(DraftLink::Draft {
            project: project.into(),
            text: text.into(),
        })
    }

    fn refused(why: Refusal) -> LinkDoes {
        LinkDoes::Open(DraftLink::Refused { why })
    }

    const BIN: &str = "/opt/Althar/althar";

    #[test]
    fn a_link_among_a_launchs_arguments_is_the_one_in_althars_scheme_as_windows_and_linux_start_it()
    {
        let argv = [BIN, "--no-sandbox", "althar://new?project=acme/api&text=Hi"];
        assert_eq!(
            link_among(&argv),
            Some("althar://new?project=acme/api&text=Hi")
        );
        assert_eq!(
            link_among(&["C:\\Althar\\Althar.exe", "ALTHAR://new?project=acme/api"]),
            Some("ALTHAR://new?project=acme/api")
        );
    }

    #[test]
    fn a_link_among_a_launchs_arguments_is_none_where_althar_was_started_as_it_always_is() {
        assert_eq!(link_among(&[BIN, "--hidden", "https://althar.ai/"]), None);
    }

    #[test]
    fn the_scheme_is_said_by_the_packaged_app_on_windows_alone_where_it_isnt_already_althars() {
        let said = |platform, packaged, claimed| {
            started(&[BIN], platform, packaged, claimed)
                .app()
                .said
                .get()
        };
        assert_eq!(said("win32", true, false), 1);
        assert_eq!(said("win32", true, true), 0);
        assert_eq!(said("win32", false, false), 0);
        assert_eq!(said("darwin", true, false), 0);
        assert_eq!(said("linux", true, false), 0);
    }

    #[test]
    fn links_wait_for_the_first_window_then_go_to_it_in_the_order_they_came_the_one_althar_started_on_then_macoss()
     {
        let mut links = launched(&[BIN, "althar://new?project=acme/api&text=First"]);
        assert_eq!(
            links.handed(Some("althar://new?project=acme/web&text=Second")),
            None
        );
        assert_eq!(
            links.windows_open(),
            [draft("acme/api", "First"), draft("acme/web", "Second")]
        );
        assert_eq!(
            links.handed(Some("althar://new?project=acme/api&text=Third")),
            Some(draft("acme/api", "Third"))
        );
    }

    #[test]
    fn links_go_to_the_window_from_a_second_launch_on_one_as_windows_and_linux_hand_it_over() {
        let mut links = launched(&[BIN]);
        links.windows_open();
        let again = ["--no-sandbox", "althar://new?project=acme/api&text=Hi"];
        assert_eq!(
            links.handed(link_among(&again)),
            Some(draft("acme/api", "Hi"))
        );
    }

    #[test]
    fn links_go_to_the_window_as_why_they_cant_be_followed_where_main_cant_read_them() {
        let mut links = launched(&[BIN]);
        links.windows_open();
        assert_eq!(
            links.handed(Some("althar://new?text=Hi")),
            Some(refused(Refusal::NoProject))
        );
        let long = format!("althar://new?project=acme/api&text={}", "a".repeat(9_000));
        assert_eq!(links.handed(Some(&long)), Some(refused(Refusal::TooLong)));
        assert_eq!(
            links.handed(Some("althar://new?project=acme/api&text=%2Fmodel%20haiku")),
            Some(refused(Refusal::Command))
        );
    }

    #[test]
    fn links_bring_the_window_forward_as_it_is_on_any_other_link_the_phones_pairing_link_on_a_mac_too_or_a_second_launch_on_none()
     {
        let mut links = launched(&[BIN]);
        assert_eq!(links.handed(Some("althar://pair#abc")), None);
        assert_eq!(links.handed(link_among::<&str>(&[])), None);
        assert_eq!(
            links.windows_open(),
            [LinkDoes::BringForward, LinkDoes::BringForward]
        );
        let others = [
            Some("althar://new-thing?project=acme/api"),
            Some("althar://new/other?project=acme/api"),
        ];
        for other in others {
            assert_eq!(links.handed(other), Some(LinkDoes::BringForward));
        }
    }

    #[test]
    fn links_leave_a_launch_on_another_link_to_open_the_window_as_any_launch_does() {
        let mut links = launched(&[BIN, "althar://pair#abc"]);
        assert_eq!(links.windows_open(), []);
    }

    fn read(link: &str) -> Option<DraftLink> {
        draft_link_in(link)
    }

    fn drafted(project: &str, text: &str) -> Option<DraftLink> {
        Some(DraftLink::Draft {
            project: project.into(),
            text: text.into(),
        })
    }

    fn said_no(why: Refusal) -> Option<DraftLink> {
        Some(DraftLink::Refused { why })
    }

    #[test]
    fn a_link_that_drafts_a_task_reads_the_project_and_the_task_escaped_as_a_browser_or_a_script_escapes_them()
     {
        assert_eq!(
            read("althar://new?project=acme/api&text=Fix%20the%20retry%0A%0AIt%20loops."),
            drafted("acme/api", "Fix the retry\n\nIt loops.")
        );
        assert_eq!(
            read("althar://new/?text=Fix+it&project=proj_1"),
            drafted("proj_1", "Fix it")
        );
        // What else it says, as a link that would start, pick an agent or a model, is never read.
        assert_eq!(
            read("althar://new?project=p&text=t&start=now&agent=x&model=y&when=now"),
            drafted("p", "t")
        );
        assert_eq!(
            read(" ALTHAR://new?project=https%3A%2F%2Fgithub.com%2Facme%2Fapi "),
            drafted("https://github.com/acme/api", "")
        );
        let written = "Add a “retry” — 3 times, C++ & 50% off\r\nthen\tstop 👩‍💻 می‌خواهم";
        assert_eq!(
            read(&draft_link_of("acme/api", written)),
            drafted(
                "acme/api",
                "Add a “retry” — 3 times, C++ & 50% off\nthen\tstop 👩‍💻 می‌خواهم"
            )
        );
    }

    #[test]
    fn a_link_that_drafts_a_task_leaves_any_other_address_alone_the_phones_pairing_link_a_page_another_apps()
     {
        for other in [
            "althar://pair#1.abc",
            "althar://newer?project=p",
            "althar://new/other?project=p",
            "https://althar.ai/new?project=p",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read("not a link"), None);
    }

    #[test]
    fn a_link_that_drafts_a_task_takes_out_what_would_show_the_person_one_thing_and_say_another() {
        let hidden = "Fix it\u{202E}exe.txt\u{200B}\u{2066} \u{7}and\u{E0041}\u{E0042} go";
        assert_eq!(
            read(&draft_link_of("p", hidden)),
            drafted("p", "Fix itexe.txt and go")
        );
        // Its project too, which the window shows: reversed, `ipa/emca` would show as acme/api.
        assert_eq!(
            read("althar://new?project=%E2%80%AEipa%2Femca&text=Hi"),
            drafted("ipa/emca", "Hi")
        );
        assert_eq!(
            read("althar://new?project=acme%2Fapi%0A%09proj_2"),
            drafted("acme/apiproj_2", "")
        );
    }

    #[test]
    fn a_link_that_drafts_a_task_refuses_words_a_composer_would_do_as_a_command_rather_than_send() {
        for command in [
            "/model haiku",
            "/clear",
            "/interrupt\nnow",
            "/MODEL haiku",
            "/",
            "/the",
            "  /compact",
        ] {
            assert_eq!(
                read(&draft_link_of("p", command)),
                said_no(Refusal::Command),
                "{command:?}"
            );
        }
        for words in [
            "/api/users returns 500",
            "/etc/hosts is wrong",
            "Run /compact once it ends",
            "/ is the root",
        ] {
            assert_eq!(
                read(&draft_link_of("p", words)),
                drafted("p", words),
                "{words:?}"
            );
        }
    }

    #[test]
    fn a_link_that_drafts_a_task_refuses_one_that_names_no_project_or_says_too_much() {
        assert_eq!(
            read("althar://new?text=Fix%20it"),
            said_no(Refusal::NoProject)
        );
        assert_eq!(
            read("althar://new?project=%20%20&text=Fix%20it"),
            said_no(Refusal::NoProject)
        );
        assert!(matches!(
            read(&draft_link_of("p", &"a".repeat(DRAFT_LINK_TEXT))),
            Some(DraftLink::Draft { .. })
        ));
        assert_eq!(
            read(&draft_link_of("p", &"a".repeat(DRAFT_LINK_TEXT + 1))),
            said_no(Refusal::TooLong)
        );
        assert_eq!(
            read(&draft_link_of(
                &"p".repeat(DRAFT_LINK_PROJECT + 1),
                "Fix it"
            )),
            said_no(Refusal::TooLong)
        );
        let dashes = format!("althar://new?project=p&text={}", "%E2%80%94".repeat(50_000));
        assert_eq!(read(&dashes), said_no(Refusal::TooLong));
        // Counted as a person counts them: an emoji is one character, however it is escaped.
        assert!(matches!(
            read(&draft_link_of("p", &"😀".repeat(DRAFT_LINK_TEXT))),
            Some(DraftLink::Draft { .. })
        ));
        assert_eq!(
            read(&draft_link_of("p", &"😀".repeat(DRAFT_LINK_TEXT + 1))),
            said_no(Refusal::TooLong)
        );
    }

    #[test]
    fn opens_a_link_with_the_app_and_the_link_as_its_one_argument_as_windows_is_told() {
        assert_eq!(
            open_command(std::path::Path::new(r"C:\Program Files\Althar\Althar.exe")),
            r#""C:\Program Files\Althar\Althar.exe" "%1""#
        );
    }
}
