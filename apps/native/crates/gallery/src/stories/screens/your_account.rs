//! `screens/YourAccount`: Settings › Your account, as its story puts the parts together: the card on top of the side, and
//! the account's page.

use althar_kit::css::El;
use althar_kit::foundations::IconName;
use althar_kit::primitives::Button;
use althar_kit_screens::AccountDoorStep;
use althar_kit_screens::account_door::sign_in_code_compact;
use althar_kit_screens::your_account::{
    AccountCard, AccountPerson, AccountPlace, AccountRows, AccountWay, DeleteAccount, Deleting,
    DeletingStage, DeletionBanner, PlaceKind, ProfileHead, ProfilePerson, ProfileProblems,
    SignInHero, SignInWays, SignedInPlaces, WayKind, delete_account_dialog, text,
};
use althar_kit_setup::{SettingsLayout, SettingsNav, SettingsNavProps};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div,
};

use crate::tree::{Props, Registry};

/// A picture, as the cloud serves one: drawn, so the story needs nothing from outside.
const PICTURE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 80 80"><rect width="80" height="80" fill="#c9b79c"/><circle cx="58" cy="24" r="10" fill="#f3e6c8"/><path d="M0 62 Q22 40 44 56 T80 50 V80 H0Z" fill="#6f7d5a"/><path d="M0 70 Q30 56 80 68 V80 H0Z" fill="#4c5a3e"/></svg>"##;

pub fn register(registry: &mut Registry) {
    registry.local(
        "src/screens/YourAccount/YourAccount.stories.tsx",
        "Page",
        page,
    );
}

fn picture() -> SharedString {
    let encoded: String = (PICTURE.bytes())
        .map(|byte| format!("%{byte:02X}"))
        .collect();
    format!("data:image/svg+xml;utf8,{encoded}").into()
}

fn rows<T>(rows: Vec<T>) -> AccountRows<T> {
    AccountRows {
        rows: Some(rows),
        failed: None,
        notice: None,
    }
}

fn way(id: &'static str, kind: WayKind, title: String, note: &'static str) -> AccountWay {
    AccountWay {
        id: id.into(),
        kind,
        title: title.into(),
        note: Some(note.into()),
    }
}

fn place(
    id: &'static str,
    kind: PlaceKind,
    title: &'static str,
    note: &'static str,
) -> AccountPlace {
    AccountPlace {
        id: id.into(),
        kind,
        title: title.into(),
        note: Some(note.into()),
    }
}

fn page(props: &Props, window: &mut Window, _: &mut App) -> AnyElement {
    let (id, t) = (props.id(), text());
    let part = |name: &'static str| -> ElementId { (id.clone(), name).into() };
    let state = props.str("state").unwrap_or("signedIn");
    let signed_in = matches!(state, "signedIn" | "scheduled" | "deleting" | "confirming");
    let ended = state == "ended";
    let mara = || AccountPerson {
        name: "Mara Okafor".into(),
        picture: Some(picture()),
    };
    let line = match (signed_in, ended) {
        (true, _) => "@mara".to_owned(),
        (_, true) => t.signed_out.clone(),
        _ => t.or_make.clone(),
    };
    let mut card = AccountCard::new(part("card"), line, |_, _| {});
    card.person = (signed_in || ended).then(mara);
    card.attention = ended.then(|| t.sign_in_again.clone().into());
    card.current = true;
    let nav: SettingsNavProps = serde_json::from_value(serde_json::json!({
        "label": "Settings",
        "groups": [
            [
                { "id": "agents", "title": "Agents", "icon": "agents" },
                { "id": "code-hosts", "title": "Code hosts and trackers", "icon": "plug" },
            ],
            [
                { "id": "this-mac", "title": "Work on this Mac", "icon": "computer" },
                { "id": "notifications", "title": "Notifications", "icon": "bell" },
            ],
            [{ "id": "about", "title": "About Althar", "icon": "info" }],
        ],
        "value": "account",
    }))
    .expect("the page's sections read as SettingsNav's props");
    let side = El::new()
        .style("display", "grid")
        .style("gap", "20px")
        .element(card)
        .element(SettingsNav::new(part("nav"), nav));
    let mut body = El::new().style("display", "grid").style("gap", "30px");
    if signed_in {
        let person = ProfilePerson {
            name: "Mara Okafor".into(),
            handle: Some("mara".into()),
            picture: Some(picture()),
        };
        let ways = vec![
            way(
                "cred_1",
                WayKind::Passkey,
                "iCloud Keychain".into(),
                "Added 2 December",
            ),
            way(
                "email",
                WayKind::Email,
                t.code_by_email.clone(),
                "mara@kestrel.dev",
            ),
            way(
                "github",
                WayKind::Github,
                "GitHub".into(),
                "Linked 2 December",
            ),
            way(
                "google",
                WayKind::Google,
                "Google".into(),
                "Linked 9 December",
            ),
            way("apple", WayKind::Apple, "Apple".into(), "Linked 9 December"),
        ];
        let places = vec![
            place(
                "ses_1",
                PlaceKind::Here,
                "Mara’s MacBook Pro",
                "This Mac · Signed in 2 December",
            ),
            place(
                "ses_2",
                PlaceKind::App,
                "build-box",
                "Last seen 3h ago · signed in with a code by email",
            ),
            place(
                "ses_3",
                PlaceKind::Browser,
                "In a browser",
                "Last seen 12m ago · signed in with a passkey",
            ),
        ];
        body = body
            .element(ProfileHead::new(
                part("head"),
                person,
                ProfileProblems::default(),
            ))
            .element(SignInWays::new(part("ways"), rows(ways)))
            .element(SignedInPlaces::new(part("places"), rows(places)));
        if state != "scheduled" {
            body = body.element(DeleteAccount::new(part("delete"), |_, _| {}));
        }
        let stage = match state {
            "deleting" => Some(DeletingStage::Ask),
            "confirming" => Some(DeletingStage::Confirm),
            _ => None,
        };
        if let Some(stage) = stage {
            let nothing = || std::rc::Rc::new(|_: &mut Window, _: &mut App| {});
            body = body.element(delete_account_dialog(
                part("deleting"),
                Deleting {
                    stage,
                    handle: Some("mara".into()),
                    on: "5 January 2027".into(),
                    problem: None,
                    sign_in: None,
                    on_delete: nothing(),
                    on_open_page: nothing(),
                    on_close: nothing(),
                },
            ));
        }
    } else {
        let code = state == "code";
        let (title, line) = match (code, ended) {
            (true, _) => (t.finish, t.finish_line),
            (_, true) => (t.why.elsewhere, t.still_work),
            _ => (t.sign_in_title, t.sign_in_line),
        };
        let way_in = match code {
            true => {
                let step = AccountDoorStep::Code {
                    code: "KX4-27Q".into(),
                    left: "9:41".into(),
                };
                sign_in_code_compact(&part("code"), &step, |_, _| {}, |_, _| {}, |_, _| {})
                    .expect("a code")
                    .into_any_element()
            }
            false => {
                let says = if ended { t.sign_in_again } else { t.sign_in };
                Button::new(part("sign-in"), says)
                    .icon(IconName::External)
                    .into_any_element()
            }
        };
        body = body.element(SignInHero::new(
            part("hero"),
            ended.then(mara),
            title,
            line,
            way_in,
        ));
    }
    let mut layout = SettingsLayout::new(part("layout"), "account", "Your account", side, body);
    if state == "scheduled" {
        layout = layout.banner(DeletionBanner::new(part("banner"), "5 January", |_, _| {}));
    }
    div()
        .h(window.viewport_size().height)
        .child(layout)
        .into_any_element()
}
