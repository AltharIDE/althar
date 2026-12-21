//! Ports the pure parts of `apps/desktop/tests/main/browser/browserRules.test.ts`: the rules a page beside the
//! conversation follows (ADR-100), each on its own: addresses, guards and cookies.
//!
//! Skipped:
//! - `the size a page is drawn at` (`devices.ts`: `placed`, `DEVICES`, `deviceOf`, `isViewport`, `mobileAgent`,
//!   `browserAgent`): another module, ported on its own with its own tests.
//! - `an element pointed at, as the page says it` (`picked.ts`: `pickedOf`, `cropOf`, `scaled`) and
//!   `what the window sends about pages` (`ipc.ts`: `rectOf`, `pinsOf`): other modules, and `ipc.ts` needs `electron`.
//! - In `keeps_them_until_the_task_is_done_unless_the_person_says_otherwise_and_opens_thread_links_by_address_local_beside_the_web_in_the_browser`
//!   the lines on `DEFAULT_PREFERENCES` and `holds` (`preferences/appPreferences`): another module. `is_cookie_keep` is ported.

use althar_web::addresses::{
    FrameKind::{Frame, Top},
    Refusal, SignInService, is_local_host, outside_of, refusal_of, shown_address, sign_in_of,
    typed_address,
};
use althar_web::cookies::{
    COOKIE_KEEPS, CookieKeep, Moment, Owner, OwnerKind, clears_at, is_cookie_keep, owner_of,
    owner_of_folder, partition_of,
};
use althar_web::guards::{
    Asked, Verdict, allowed, asked_of, blocked_file, download_offered, navigation, pop_up,
};
use serde_json::{Value, json};

fn task() -> String {
    format!("task_{}", "a1".repeat(16))
}

fn project() -> String {
    format!("proj_{}", "b2".repeat(16))
}

fn refused(refusal: Refusal) -> Verdict {
    Verdict::Refuse(refusal)
}

#[test]
fn loads_web_pages_on_http_and_https_alone() {
    assert_eq!(refusal_of("https://althar.ai/changelog", Top), None);
    assert_eq!(refusal_of("http://localhost:5321/", Top), None);
    assert_eq!(navigation("http://127.0.0.1:8080/a?b#c", Top), Verdict::Go);
}

#[test]
fn refuses_files_scripts_data_blobs_and_every_other_scheme_at_the_top_the_page_staying_where_it_was()
 {
    assert_eq!(
        refusal_of("file:///Users/someone/.ssh/id_ed25519", Top),
        Some(Refusal::File)
    );
    assert_eq!(
        navigation("file:///etc/passwd", Top),
        refused(Refusal::File)
    );
    let picture = format!("althar-picture://shot/{}", "0".repeat(64));
    for address in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "blob:https://althar.ai/1234",
        "about:blank",
        "chrome://settings",
        "devtools://devtools/bundled/inspector.html",
        picture.as_str(),
        "vscode://file/etc/passwd",
        "mailto:someone@example.com",
        "ftp://example.com/file",
    ] {
        assert_eq!(
            navigation(address, Top),
            refused(Refusal::Scheme),
            "{address}"
        );
    }
    assert_eq!(refusal_of("not a url", Top), Some(Refusal::Address));
}

#[test]
fn lets_a_frame_inside_a_page_hold_the_pages_own_blank_inline_data_and_blob_documents_never_a_file_or_another_scheme()
 {
    for address in [
        "about:blank",
        "about:srcdoc",
        "data:text/html,hi",
        "blob:https://althar.ai/1",
    ] {
        assert_eq!(navigation(address, Frame), Verdict::Go, "{address}");
    }
    assert_eq!(
        navigation("file:///etc/hosts", Frame),
        refused(Refusal::File)
    );
    assert_eq!(
        navigation("javascript:alert(1)", Frame),
        refused(Refusal::Scheme)
    );
    assert_eq!(navigation("vscode://x", Frame), refused(Refusal::Scheme));
}

#[test]
fn opens_a_pop_ups_web_page_in_the_same_view_and_refuses_one_that_isnt_a_web_page() {
    assert_eq!(pop_up("https://althar.ai/docs"), Verdict::Go);
    assert_eq!(pop_up("javascript:void(0)"), refused(Refusal::Scheme));
    assert_eq!(pop_up("file:///tmp/x"), refused(Refusal::File));
}

#[test]
fn reads_a_typed_address_as_a_web_pages_http_for_this_computer_https_for_anywhere_else() {
    let typed = |text: &str| typed_address(text);
    assert_eq!(
        typed("localhost:5321").as_deref(),
        Some("http://localhost:5321/")
    );
    assert_eq!(
        typed("localhost:5321/settings?x=1").as_deref(),
        Some("http://localhost:5321/settings?x=1")
    );
    assert_eq!(
        typed("127.0.0.1:8080").as_deref(),
        Some("http://127.0.0.1:8080/")
    );
    assert_eq!(
        typed("app.localhost").as_deref(),
        Some("http://app.localhost/")
    );
    assert_eq!(typed("[::1]:3000").as_deref(), Some("http://[::1]:3000/"));
    assert_eq!(
        typed("althar.ai/changelog").as_deref(),
        Some("https://althar.ai/changelog")
    );
    assert_eq!(
        typed("  https://althar.ai  ").as_deref(),
        Some("https://althar.ai/")
    );
    assert_eq!(
        typed("http://example.com").as_deref(),
        Some("http://example.com/")
    );
    // A scheme typed stays the scheme typed, to be refused after.
    assert_eq!(
        typed("javascript:alert(1)").as_deref(),
        Some("javascript:alert(1)")
    );
    assert_eq!(
        typed("file:///etc/passwd").as_deref(),
        Some("file:///etc/passwd")
    );
    assert_eq!(typed(""), None);
    assert_eq!(typed("how do i center a div"), None);
    assert_eq!(typed("intranet"), None);
}

#[test]
fn knows_this_computers_hosts() {
    for host in [
        "localhost",
        "app.localhost",
        "127.0.0.1",
        "127.1.2.3",
        "0.0.0.0",
        "[::1]",
    ] {
        assert!(is_local_host(host), "{host}");
    }
    for host in ["localhost.example.com", "10.0.0.1", "althar.ai"] {
        assert!(!is_local_host(host), "{host}");
    }
}

#[test]
fn shows_an_address_without_its_scheme_where_it_goes_without_saying() {
    assert_eq!(shown_address("http://localhost:5321/"), "localhost:5321");
    assert_eq!(
        shown_address("https://althar.ai/changelog?x=1#y"),
        "althar.ai/changelog?x=1#y"
    );
    assert_eq!(
        shown_address("http://example.com/a"),
        "http://example.com/a"
    );
}

#[test]
fn is_any_web_pages_address_plain_http_off_this_computer_too_as_the_page_was_on_it_already() {
    let outside = |address: &str| outside_of(address);
    assert_eq!(
        outside("https://example.com/a?b=1").as_deref(),
        Some("https://example.com/a?b=1")
    );
    assert_eq!(
        outside("http://example.com/").as_deref(),
        Some("http://example.com/")
    );
    assert_eq!(
        outside("http://192.168.1.20:3000/refunds").as_deref(),
        Some("http://192.168.1.20:3000/refunds")
    );
    assert_eq!(
        outside("http://localhost:5173").as_deref(),
        Some("http://localhost:5173/")
    );
}

#[test]
fn is_never_a_file_a_script_another_apps_scheme_or_what_isnt_an_address() {
    assert_eq!(outside_of("file:///etc/hosts"), None);
    assert_eq!(outside_of("javascript:alert(1)"), None);
    assert_eq!(outside_of("vscode://file/etc/hosts"), None);
    assert_eq!(outside_of("data:text/html,<p>x</p>"), None);
    assert_eq!(outside_of("not an address"), None);
}

#[test]
fn finds_claudes_githubs_gitlabs_and_linears_sign_in_sign_up_and_app_granting_pages() {
    use SignInService::{Claude, GitHub, GitLab, Linear};
    let cases = [
        ("https://claude.ai/login?returnTo=%2Fnew", Claude),
        ("https://claude.ai/oauth/authorize?client_id=x", Claude),
        ("https://console.anthropic.com/login", Claude),
        ("https://platform.claude.com/login", Claude),
        ("https://github.com/login?return_to=%2Fsettings", GitHub),
        (
            "https://github.com/login/oauth/authorize?client_id=x",
            GitHub,
        ),
        ("https://github.com/session", GitHub),
        ("https://www.github.com/login", GitHub),
        ("https://gitlab.com/users/sign_in", GitLab),
        ("https://gitlab.com/oauth/authorize?client_id=x", GitLab),
        ("https://linear.app/login", Linear),
        ("https://linear.app/oauth/authorize?client_id=x", Linear),
    ];
    for (address, service) in cases {
        assert_eq!(sign_in_of(address), Some(service), "{address}");
    }
    assert_eq!(
        navigation("https://linear.app/login", Top),
        Verdict::SignIn(Linear)
    );
    assert_eq!(Linear.as_str(), "Linear");
}

#[test]
fn leaves_their_other_pages_and_look_alikes_elsewhere_to_load() {
    for address in [
        "https://github.com/AltharIDE/althar/pull/644",
        "https://github.com/loginator/repo",
        "https://gitlab.com/gitlab-org/gitlab/-/issues/1",
        "https://linear.app/althar/issue/DEV-83",
        "https://claude.ai/new",
        "https://github.com.evil.example/login",
        "https://evilgithub.com/login",
        "http://localhost:5321/login",
        "javascript:github.com/login",
    ] {
        assert_eq!(sign_in_of(address), None, "{address}");
    }
}

#[test]
fn leaves_a_sign_in_inside_a_frame_of_a_page_to_the_page() {
    assert_eq!(navigation("https://github.com/login", Frame), Verdict::Go);
}

#[test]
fn gets_writing_what_the_person_copies_and_nothing_else() {
    assert!(allowed("clipboard-sanitized-write"));
    for permission in [
        "media",
        "geolocation",
        "notifications",
        "clipboard-read",
        "midi",
        "midiSysex",
        "pointerLock",
        "fullscreen",
        "openExternal",
        "display-capture",
        "mediaKeySystem",
        "window-management",
        "idle-detection",
        "hid",
        "serial",
        "usb",
        "storage-access",
        "top-level-storage-access",
        "keyboardLock",
        "fileSystem",
        "unknown",
        "something-chromium-adds-later",
    ] {
        assert!(!allowed(permission), "{permission}");
    }
}

#[test]
fn says_what_a_refused_request_asked_for_where_the_person_would_notice_it() {
    assert_eq!(asked_of("media", &["video"]), Some(Asked::Camera));
    assert_eq!(asked_of("media", &["audio"]), Some(Asked::Microphone));
    assert_eq!(
        asked_of("media", &["video", "audio"]),
        Some(Asked::CameraAndMicrophone)
    );
    assert_eq!(asked_of("media", &[]), None);
    assert_eq!(asked_of("geolocation", &[]), Some(Asked::Location));
    assert_eq!(asked_of("notifications", &[]), Some(Asked::Notifications));
    assert_eq!(asked_of("clipboard-read", &[]), Some(Asked::Clipboard));
    assert_eq!(asked_of("midiSysex", &[]), Some(Asked::MidiDevices));
    assert_eq!(asked_of("display-capture", &[]), Some(Asked::Screen));
    assert_eq!(asked_of("fullscreen", &[]), None);
    assert_eq!(Asked::CameraAndMicrophone.as_str(), "camera and microphone");
    assert_eq!(Asked::MidiDevices.as_str(), "MIDI devices");
}

#[test]
fn hears_a_file_link_chromium_blocked_in_the_page_which_never_became_a_navigation() {
    assert!(blocked_file(
        "error",
        "Not allowed to load local resource: file:///etc/hosts"
    ));
    assert!(!blocked_file(
        "warning",
        "Not allowed to load local resource: file:///etc/hosts"
    ));
    assert!(!blocked_file("error", "Uncaught TypeError: x is undefined"));
}

#[test]
fn keeps_no_download_and_offers_the_persons_browser_one_with_a_web_address() {
    assert_eq!(
        download_offered("https://althar.ai/Althar.dmg").as_deref(),
        Some("https://althar.ai/Althar.dmg")
    );
    assert_eq!(
        download_offered("http://localhost:5321/report.csv").as_deref(),
        Some("http://localhost:5321/report.csv")
    );
    assert_eq!(download_offered("blob:http://localhost:5321/1234"), None);
    assert_eq!(download_offered("data:text/csv,a,b"), None);
    assert_eq!(download_offered("file:///tmp/x"), None);
}

fn at(keep: CookieKeep) -> Vec<Moment> {
    [
        Moment::Closed,
        Moment::Quit,
        Moment::Started,
        Moment::Settled,
    ]
    .into_iter()
    .filter(|moment| clears_at(keep, *moment))
    .collect()
}

#[test]
fn until_the_page_closes_at_every_moment() {
    assert_eq!(
        at(CookieKeep::Page),
        [
            Moment::Closed,
            Moment::Quit,
            Moment::Started,
            Moment::Settled
        ]
    );
}

#[test]
fn until_althar_quits_as_it_quits_as_it_starts_after_a_quit_cut_short_and_when_the_task_is_done() {
    assert_eq!(
        at(CookieKeep::Quit),
        [Moment::Quit, Moment::Started, Moment::Settled]
    );
}

#[test]
fn until_the_task_is_done_when_it_is() {
    assert_eq!(at(CookieKeep::Task), [Moment::Settled]);
}

#[test]
fn as_long_as_each_site_asks_never() {
    assert_eq!(at(CookieKeep::Site), []);
}

#[test]
fn keeps_them_until_the_task_is_done_unless_the_person_says_otherwise_and_opens_thread_links_by_address_local_beside_the_web_in_the_browser()
 {
    assert!(is_cookie_keep(&json!("quit")));
    assert!(is_cookie_keep(&json!("site")));
    assert!(!is_cookie_keep(&json!("forever")));
    assert!(!is_cookie_keep(&Value::Null));
    assert!(
        COOKIE_KEEPS
            .iter()
            .all(|keep| is_cookie_keep(&json!(keep.as_str())))
    );
}

#[test]
fn keeps_each_tasks_and_projects_pages_in_a_persistent_partition_of_their_own_read_back_from_its_folder()
 {
    let task_owner = owner_of(&json!(task())).unwrap();
    let project_owner = owner_of(&json!(project())).unwrap();
    assert_eq!(
        task_owner,
        Owner {
            kind: OwnerKind::Task,
            id: task()
        }
    );
    assert_eq!(
        partition_of(&task_owner),
        format!("persist:task-{}", "a1".repeat(16))
    );
    assert_eq!(
        partition_of(&project_owner),
        format!("persist:project-{}", "b2".repeat(16))
    );
    assert_eq!(
        owner_of_folder(&format!("task-{}", "a1".repeat(16))),
        Some(task_owner)
    );
    assert_eq!(
        owner_of_folder(&format!("project-{}", "b2".repeat(16))),
        Some(project_owner)
    );
    assert_eq!(owner_of_folder("althar-screenshots"), None);
    assert_eq!(owner_of(&json!("thr_abc")), None);
    assert_eq!(owner_of(&json!(format!("task_{}", "A1".repeat(16)))), None);
    assert_eq!(owner_of(&json!("../task_x")), None);
}
