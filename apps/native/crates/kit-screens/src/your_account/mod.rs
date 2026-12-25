//! `screens/YourAccount`: the parts of Settings › Your account: who the person is, a card on top of Settings' side
//! ([`AccountCard`]) and at the head of their page ([`ProfileHead`]); signed out, the way in, in the same shape
//! ([`SignInHero`]); the ways they sign in ([`SignInWays`]) and where they're signed in ([`SignedInPlaces`]); and deleting
//! the account ([`DeleteAccount`], [`delete_account_dialog`], [`DeletionBanner`]).

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaCurrent, AriaExt as _, Live},
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        Brand, BrandMark, HalftoneMark, Icon, IconName, device::device, picture::Picture,
    },
    observe::Observe as _,
    primitives::{
        Align, Button, ButtonSize, ButtonVariant, Dialog, HeadingLevel, IconButton, IconButtonSize,
        KeyValues, Menu, MenuItem, MenuTone, Pressable, Problem, ProblemSize, Skeleton,
        VisuallyHidden,
    },
};
use althar_kit_setup::{SettingGroup, SettingList, SettingRow};
use althar_words::{
    types::{KitScreensYourAccountOn, YourAccountText},
    words,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div,
};
use serde::Deserialize;

mod kept_field;
mod picture;

pub use picture::OnPictureDrop;

use crate::account_door::{Press, nothing, pressed};
use crate::whats_new::{heading, sub};
use kept_field::KeptField;
use picture::{Changes, person_picture, picture_edit};

static STYLES: Module = Module::new("screens/YourAccount/YourAccount.module.css");

/// What Settings › Your account says.
pub fn text() -> YourAccountText {
    words().kit.screens.your_account(&KitScreensYourAccountOn {
        this: device().this,
        This: device().This,
    })
}

fn notice(id: ElementId, said: SharedString) -> Problem {
    Problem::new(id, said).size(ProblemSize::Small)
}

/// Who the person is: their name, and their picture as an address the window can show.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct AccountPerson {
    pub name: SharedString,
    #[serde(default)]
    pub picture: Option<SharedString>,
}

/// Who the person is, a card above everything on Settings' side: pressed, the account's page.
#[derive(IntoElement)]
pub struct AccountCard {
    id: ElementId,
    /// Signed in, or signed out of without choosing to. Nobody, and the card offers signing in.
    pub person: Option<AccountPerson>,
    /// Under the name: the handle, Signed out, or what is under way.
    pub line: SharedString,
    /// Signed out without choosing to: the picture quieter, and the dot of something to do, which this says.
    pub attention: Option<SharedString>,
    /// The account's page is open.
    pub current: bool,
    /// Its focus, where it outlives the page it is on.
    pub focus: Option<FocusHandle>,
    on_open: Press,
}

impl AccountCard {
    pub fn new(
        id: impl Into<ElementId>,
        line: impl Into<SharedString>,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AccountCard {
        AccountCard {
            id: id.into(),
            person: None,
            line: line.into(),
            attention: None,
            current: false,
            focus: None,
            on_open: Rc::new(on_open),
        }
    }
}

impl RenderOnce for AccountCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, id) = (text(), self.id);
        let named =
            (self.person.as_ref()).map_or(t.sign_in_title.clone().into(), |one| one.name.clone());
        let also = self.attention.map(|said| t.also_attention(&said));
        let name = match &also {
            Some(also) => format!("{named} {} {also}", self.line),
            None => format!("{named} {}", self.line),
        };
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(pressed(self.on_open))),
            focus: self.focus,
            ..Pressable::new(id.clone(), name.into(), forced::take(Kind::new("button")))
        }
        .build(window, cx);
        let current = self.current;
        let face = match &self.person {
            Some(person) => {
                let picture = person.picture.as_ref();
                let faded = also.is_some();
                person_picture(
                    &sub(&id, "face"),
                    &person.name,
                    picture,
                    36.,
                    faded,
                    window,
                    cx,
                )
            }
            None => el(&STYLES, "cardMark")
                .tag("span")
                .attr("aria-hidden", "true")
                .element(HalftoneMark::new(sub(&id, "mark")).size(20.).rise(false)),
        };
        let card = el(&STYLES, "card")
            .tag("button")
            .when(current, |card| card.class(&STYLES, "cardOpen"))
            .id(id)
            .pointer(pointer)
            .on(root)
            .finish(move |card| {
                card.aria(Aria {
                    current: current.then_some(AriaCurrent::Page),
                    ..Aria::default()
                })
                .observe()
                .into_any_element()
            })
            .child(face)
            .child(
                el(&STYLES, "cardWords")
                    .tag("span")
                    .child(el(&STYLES, "cardName").tag("span").text(named))
                    .child(el(&STYLES, "cardLine").tag("span").text(self.line)),
            );
        match also {
            None => card.child(
                el(&STYLES, "cardGo")
                    .tag("svg")
                    .styling(Icon::new(IconName::Chevron).size(12.)),
            ),
            Some(also) => card
                .child(
                    el(&STYLES, "cardDot")
                        .tag("span")
                        .attr("aria-hidden", "true"),
                )
                .element(VisuallyHidden::new(also)),
        }
    }
}

/// Who the person is, as the head of their account's page shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ProfilePerson {
    pub name: SharedString,
    #[serde(default)]
    pub handle: Option<SharedString>,
    #[serde(default)]
    pub picture: Option<SharedString>,
}

/// What was refused of a change to the profile, said where it was made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileProblems {
    pub name: Option<SharedString>,
    pub handle: Option<SharedString>,
    pub picture: Option<SharedString>,
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// What is wrong with a name as typed: one line, with no control characters, as the cloud takes it.
fn name_problem(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().any(|one| one.is_ascii_control()) {
        return Some(text().name_empty);
    }
    (length(trimmed) > 200).then(|| text().name_long)
}

/// What is wrong with a handle as typed: lowercase letters and numbers, single hyphens between them, up to 39
/// characters, as the cloud takes one.
fn handle_problem(handle: &str) -> Option<String> {
    let trimmed = handle.trim();
    let plain = |part: &str| {
        !part.is_empty()
            && (part.bytes()).all(|one| one.is_ascii_lowercase() || one.is_ascii_digit())
    };
    let takes = trimmed.len() <= 39 && trimmed.split('-').all(plain);
    (!takes).then(|| text().handle_malformed)
}

type OnKeep = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Who the person is, at the head of their account's page: the picture, large, to change by pressing it or dropping one on
/// it; beside it, the name and the handle, the same size, each kept as it is left.
#[derive(IntoElement)]
pub struct ProfileHead {
    id: ElementId,
    person: ProfilePerson,
    problems: ProfileProblems,
    /// The name, and the handle, given that didn't go through: each stays in its field, to send again.
    unsent: (Option<SharedString>, Option<SharedString>),
    on_name: OnKeep,
    on_handle: OnKeep,
    changes: Changes,
}

impl ProfileHead {
    pub fn new(
        id: impl Into<ElementId>,
        person: ProfilePerson,
        problems: ProfileProblems,
    ) -> ProfileHead {
        ProfileHead {
            id: id.into(),
            person,
            problems,
            unsent: (None, None),
            on_name: Rc::new(|_, _, _| {}),
            on_handle: Rc::new(|_, _, _| {}),
            changes: Changes {
                choose: nothing(),
                drop: Rc::new(|_, _, _| {}),
                remove: nothing(),
            },
        }
    }

    /// The name, and the handle, given that didn't go through: each stays in its field, to send again.
    pub fn unsent(
        mut self,
        name: Option<SharedString>,
        handle: Option<SharedString>,
    ) -> ProfileHead {
        self.unsent = (name, handle);
        self
    }

    pub fn on_name(mut self, on: impl Fn(String, &mut Window, &mut App) + 'static) -> ProfileHead {
        self.on_name = Rc::new(on);
        self
    }

    pub fn on_handle(
        mut self,
        on: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> ProfileHead {
        self.on_handle = Rc::new(on);
        self
    }

    /// The picture is to be chosen, in the system's chooser.
    pub fn on_choose_picture(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ProfileHead {
        self.changes.choose = Rc::new(on);
        self
    }

    /// Pictures were dropped on it.
    pub fn on_drop_picture(
        mut self,
        on: impl Fn(&[std::path::PathBuf], &mut Window, &mut App) + 'static,
    ) -> ProfileHead {
        self.changes.drop = Rc::new(on);
        self
    }

    pub fn on_remove_picture(
        mut self,
        on: impl Fn(&mut Window, &mut App) + 'static,
    ) -> ProfileHead {
        self.changes.remove = Rc::new(on);
        self
    }
}

impl RenderOnce for ProfileHead {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, id, person) = (text(), self.id, self.person);
        let picture = sub(&id, "picture");
        let edit = picture_edit(
            &picture,
            &person.name,
            person.picture.as_ref(),
            self.changes,
            window,
            cx,
        );
        let field = |label: String, field: KeptField| {
            el(&STYLES, "heroField")
                .child(el(&STYLES, "heroLabel").tag("span").text(label))
                .element(field)
        };
        let name = KeptField {
            id: sub(&id, "name"),
            label: t.name.clone().into(),
            value: person.name,
            unsent: self.unsent.0,
            on_keep: self.on_name,
            problem_of: name_problem,
            refused: self.problems.name,
            prefix: None,
            shape_of: |typed| typed.to_owned(),
        };
        let handle = KeptField {
            id: sub(&id, "handle"),
            label: t.handle.clone().into(),
            value: person.handle.unwrap_or_default(),
            unsent: self.unsent.1,
            on_keep: self.on_handle,
            problem_of: handle_problem,
            refused: self.problems.handle,
            prefix: Some("@"),
            shape_of: |typed| {
                let lower = typed.to_lowercase();
                lower.strip_prefix('@').unwrap_or(&lower).to_owned()
            },
        };
        let refused = self.problems.picture;
        el(&STYLES, "hero")
            .child(el(&STYLES, "heroPicture").tag("span").child(edit))
            .child(
                el(&STYLES, "heroFields")
                    .child(field(t.name, name))
                    .child(field(t.handle, handle))
                    .when_some(refused, |fields, said| {
                        fields.element(notice(sub(&id, "picture-problem"), said))
                    }),
            )
    }
}

/// The account's page signed out, in the same shape as signed in, so nothing jumps as the person signs in or out: the
/// large circle where their picture will be, with Althar's mark, or theirs as it was; beside it, the way in.
#[derive(IntoElement)]
pub struct SignInHero {
    id: ElementId,
    person: Option<AccountPerson>,
    title: SharedString,
    line: SharedString,
    way_in: Option<AnyElement>,
}

impl SignInHero {
    /// `person`: signed out without choosing to, who it was; `way_in`: Sign in, or the code in its place.
    pub fn new(
        id: impl Into<ElementId>,
        person: Option<AccountPerson>,
        title: impl Into<SharedString>,
        line: impl Into<SharedString>,
        way_in: impl IntoElement,
    ) -> SignInHero {
        SignInHero {
            id: id.into(),
            person,
            title: title.into(),
            line: line.into(),
            way_in: Some(way_in.into_any_element()),
        }
    }
}

impl RenderOnce for SignInHero {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let face = match &self.person {
            Some(person) => {
                let picture = person.picture.as_ref();
                person_picture(
                    &sub(&id, "face"),
                    &person.name,
                    picture,
                    80.,
                    true,
                    window,
                    cx,
                )
            }
            None => el(&STYLES, "heroMark")
                .tag("span")
                .attr("aria-hidden", "true")
                .element(HalftoneMark::new(sub(&id, "mark")).size(34.).rise(false)),
        };
        el(&STYLES, "hero")
            .child(el(&STYLES, "heroPicture").tag("span").child(face))
            .child(
                el(&STYLES, "heroOffer")
                    .child(heading(
                        &STYLES,
                        "heroTitle",
                        sub(&id, "title"),
                        HeadingLevel::H2,
                        self.title,
                    ))
                    .child(el(&STYLES, "heroLine").tag("p").text(self.line))
                    .when_some(self.way_in, El::element),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WayKind {
    Email,
    Passkey,
    Github,
    Google,
    Apple,
}

/// A way into the account, as a row: a code by email, a passkey, or an account elsewhere.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AccountWay {
    /// The passkey's id, or the account elsewhere's name (github); `email` for the code by email.
    pub id: SharedString,
    pub kind: WayKind,
    pub title: SharedString,
    #[serde(default)]
    pub note: Option<SharedString>,
}

/// Google's and Apple's marks, in the ink around them as the kit draws every product's (Simple Icons, CC0).
const GOOGLE: &str = "M12.48 10.92v3.28h7.84c-.24 1.84-.853 3.187-1.787 4.133-1.147 1.147-2.933 2.4-6.053 2.4-4.827 0-8.6-3.893-8.6-8.72s3.773-8.72 8.6-8.72c2.6 0 4.507 1.027 5.907 2.347l2.307-2.307C18.747 1.44 16.133 0 12.48 0 5.867 0 .307 5.387.307 12s5.56 12 12.173 12c3.573 0 6.267-1.173 8.373-3.36 2.16-2.16 2.84-5.213 2.84-7.667 0-.76-.053-1.467-.173-2.053H12.48z";
const APPLE: &str = "M12.152 6.896c-.948 0-2.415-1.078-3.96-1.04-2.04.027-3.91 1.183-4.961 3.014-2.117 3.675-.546 9.103 1.519 12.09 1.013 1.454 2.208 3.09 3.792 3.039 1.52-.065 2.09-.987 3.935-.987 1.831 0 2.35.987 3.96.948 1.637-.026 2.676-1.48 3.676-2.948 1.156-1.688 1.636-3.325 1.662-3.415-.039-.013-3.182-1.221-3.22-4.857-.026-3.04 2.48-4.494 2.597-4.559-1.429-2.09-3.623-2.324-4.39-2.376-2-.156-3.675 1.09-4.61 1.09zM15.53 3.83c.843-1.012 1.4-2.427 1.245-3.83-1.207.052-2.662.805-3.532 1.818-.78.896-1.454 2.338-1.273 3.714 1.338.104 2.715-.688 3.559-1.701";

/// What leads a way's row: an icon of the kit's, or a product's mark.
enum WayMark {
    Glyph(Box<Icon>),
    Mark(Box<El>),
}

fn way_mark(kind: WayKind) -> WayMark {
    let path = match kind {
        WayKind::Email => return WayMark::Glyph(Box::new(Icon::new(IconName::Mail).size(14.))),
        WayKind::Passkey => return WayMark::Glyph(Box::new(Icon::new(IconName::Key).size(14.))),
        WayKind::Github => {
            let mark = BrandMark::new(Brand::GitHub).size(17.);
            return WayMark::Mark(Box::new(El::new().tag("svg").styling(mark)));
        }
        WayKind::Google => GOOGLE,
        WayKind::Apple => APPLE,
    };
    let mark = el(&STYLES, "providerMark")
        .tag("svg")
        .style("width", "16px")
        .style("height", "16px")
        .element(Picture::new(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><path d="{path}"/></svg>"#
        )));
    WayMark::Mark(Box::new(mark))
}

/// A row's own menu, there on hover or reached by keys.
fn more_menu(id: &ElementId, title: &SharedString, item: MenuItem) -> AnyElement {
    let button = IconButton::new(sub(id, "more"), IconName::More, text().more(title))
        .size(IconButtonSize::Small)
        .dressed(|button| button.class(&STYLES, "more"));
    Menu::new(sub(id, "menu"), button, title.clone())
        .align(Align::End)
        .child(item)
        .into_any_element()
}

/// Rows, as far as they are read: none yet, or why they couldn't be, and what is said under them.
pub struct AccountRows<T> {
    pub rows: Option<Vec<T>>,
    pub failed: Option<SharedString>,
    pub notice: Option<AnyElement>,
}

fn failed_rows(id: &ElementId, said: SharedString, again: Press) -> Problem {
    Problem::new(sub(id, "failed"), said).action(
        Button::new(sub(id, "again"), text().try_again)
            .size(ButtonSize::Small)
            .on_click(pressed(again)),
    )
}

fn holding(id: &ElementId) -> El {
    el(&STYLES, "rowHolding").styling(Skeleton::new(sub(id, "holding")))
}

type OnWay = Rc<dyn Fn(&AccountWay, &mut Window, &mut App)>;
type OnPlace = Rc<dyn Fn(&AccountPlace, &mut Window, &mut App)>;

/// The ways into the account, each a row, with Add a passkey at the group's head; each but the email's removed from its
/// menu.
#[derive(IntoElement)]
pub struct SignInWays {
    id: ElementId,
    ways: AccountRows<AccountWay>,
    pub on_retry: Press,
    /// Removes a passkey, or unlinks an account elsewhere. A code by email always stays, so there is always a way in.
    pub on_remove: OnWay,
    /// Opens the page in the browser where a passkey is added.
    pub on_add_passkey: Press,
}

impl SignInWays {
    pub fn new(id: impl Into<ElementId>, ways: AccountRows<AccountWay>) -> SignInWays {
        SignInWays {
            id: id.into(),
            ways,
            on_retry: nothing(),
            on_remove: Rc::new(|_, _, _| {}),
            on_add_passkey: nothing(),
        }
    }
}

impl RenderOnce for SignInWays {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (text(), self.id);
        let row = |way: AccountWay| {
            let row = ElementId::from((id.clone(), format!("{:?}-{}", way.kind, way.id)));
            let (inner, on_remove, one) = (row.clone(), self.on_remove.clone(), way.clone());
            let row = SettingRow::new(row, way.title.clone(), move |_, _, _| {
                if one.kind == WayKind::Email {
                    return gpui_kit::Empty.into_any_element();
                }
                let t = text();
                let says = match one.kind {
                    WayKind::Passkey => t.remove,
                    _ => t.unlink,
                };
                let title = one.title.clone();
                let item = MenuItem::new(says)
                    .tone(MenuTone::Danger)
                    .quiet(true)
                    .on_select(move |_, window, cx| on_remove(&one, window, cx));
                more_menu(&inner, &title, item)
            })
            .class(&STYLES, "withMore");
            let row = match way_mark(way.kind) {
                WayMark::Glyph(glyph) => row.glyph(*glyph),
                WayMark::Mark(mark) => row.mark(*mark),
            };
            match way.note {
                Some(note) => row.note(note),
                None => row,
            }
        };
        let group = SettingGroup::new(id.clone(), t.ways).action(
            Button::new(sub(&id, "add"), t.add_passkey)
                .size(ButtonSize::Small)
                .icon(IconName::External)
                .on_click(pressed(self.on_add_passkey)),
        );
        let group = match (self.ways.failed, self.ways.rows) {
            (Some(said), _) => group.child(failed_rows(&id, said, self.on_retry)),
            (None, None) => group.child(SettingList::new().child(holding(&id))),
            (None, Some(ways)) => {
                let list = ways
                    .into_iter()
                    .map(row)
                    .fold(SettingList::new(), SettingList::rows);
                group.child(list)
            }
        };
        match self.ways.notice {
            Some(notice) => group.child(notice),
            None => group,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceKind {
    Here,
    App,
    Browser,
}

/// Where the person is signed in, as a row: here, another of their computers (or a phone, or a server), or a browser.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AccountPlace {
    pub id: SharedString,
    pub kind: PlaceKind,
    pub title: SharedString,
    #[serde(default)]
    pub note: Option<SharedString>,
}

/// Where the person is signed in: this computer first, with Sign out at its end; then their other computers and browsers,
/// each signed out from its menu. Its projects stay on it and keep working. This computer's row is there whatever the
/// cloud says, or while it can't be asked, so signing out of it never waits on the cloud.
#[derive(IntoElement)]
pub struct SignedInPlaces {
    id: ElementId,
    places: AccountRows<AccountPlace>,
    pub on_retry: Press,
    /// Signs this computer out.
    pub on_sign_out_here: Press,
    /// Signs another place out.
    pub on_sign_out: OnPlace,
}

impl SignedInPlaces {
    pub fn new(id: impl Into<ElementId>, places: AccountRows<AccountPlace>) -> SignedInPlaces {
        SignedInPlaces {
            id: id.into(),
            places,
            on_retry: nothing(),
            on_sign_out_here: nothing(),
            on_sign_out: Rc::new(|_, _, _| {}),
        }
    }
}

impl RenderOnce for SignedInPlaces {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (text(), self.id);
        let (here, elsewhere): (Vec<_>, Vec<_>) = (self.places.rows.iter().flatten().cloned())
            .partition(|place| place.kind == PlaceKind::Here);
        let here = here.into_iter().next().unwrap_or(AccountPlace {
            id: "here".into(),
            kind: PlaceKind::Here,
            title: t.here.into(),
            note: None,
        });
        let row = |place: AccountPlace| {
            let row = ElementId::from((id.clone(), place.id.clone()));
            let (inner, one) = (row.clone(), place.clone());
            let (leaves, ends) = (self.on_sign_out_here.clone(), self.on_sign_out.clone());
            let glyph = match place.kind {
                PlaceKind::Here => IconName::Computer,
                PlaceKind::App => IconName::Worker,
                PlaceKind::Browser => IconName::Globe,
            };
            let row = SettingRow::new(row, place.title.clone(), move |_, _, _| {
                let t = text();
                if one.kind == PlaceKind::Here {
                    return Button::new(sub(&inner, "sign-out"), t.sign_out)
                        .size(ButtonSize::Small)
                        .icon(IconName::SignOut)
                        .on_click(pressed(leaves))
                        .into_any_element();
                }
                let title = one.title.clone();
                let item = MenuItem::new(t.sign_out_there)
                    .icon(IconName::SignOut)
                    .tone(MenuTone::Danger)
                    .quiet(true)
                    .on_select(move |_, window, cx| ends(&one, window, cx));
                more_menu(&inner, &title, item)
            })
            .glyph(Icon::new(glyph).size(14.))
            .class(&STYLES, "withMore");
            match place.note {
                Some(note) => row.note(note),
                None => row,
            }
        };
        let mut list = SettingList::new().rows(row(here));
        if self.places.failed.is_none() {
            list = match self.places.rows {
                None => list.child(holding(&id)),
                Some(_) => elsewhere.into_iter().map(row).fold(list, SettingList::rows),
            };
        }
        let group = SettingGroup::new(id.clone(), t.places)
            .note(t.places_note)
            .child(list);
        let group = match self.places.failed {
            Some(said) => group.child(failed_rows(&id, said, self.on_retry)),
            None => group,
        };
        match self.places.notice {
            Some(notice) => group.child(notice),
            None => group,
        }
    }
}

/// Deleting the account: set apart at the foot of its page, in the danger colour, asked once more before it is.
#[derive(IntoElement)]
pub struct DeleteAccount {
    id: ElementId,
    /// Under it: why what was asked wasn't done.
    pub said: Option<SharedString>,
    on_delete: Press,
}

impl DeleteAccount {
    pub fn new(
        id: impl Into<ElementId>,
        on_delete: impl Fn(&mut Window, &mut App) + 'static,
    ) -> DeleteAccount {
        DeleteAccount {
            id: id.into(),
            said: None,
            on_delete: Rc::new(on_delete),
        }
    }
}

impl RenderOnce for DeleteAccount {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (text(), self.id);
        el(&STYLES, "leave")
            .child(
                el(&STYLES, "leaveWords")
                    .tag("span")
                    .child(el(&STYLES, "leaveTitle").tag("span").text(t.delete_title))
                    .child(el(&STYLES, "leaveNote").tag("span").text(t.delete_note)),
            )
            .element(
                Button::new(sub(&id, "delete"), t.delete_account)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Danger)
                    .on_click(pressed(self.on_delete)),
            )
            .when_some(self.said, |leave, said| {
                leave.child(
                    el(&STYLES, "leaveNotice")
                        .tag("span")
                        .element(notice(sub(&id, "said"), said)),
                )
            })
    }
}

/// Where deleting stands: asked, with what goes and what stays; being asked of the cloud; waiting on the person to prove it
/// is them with their passkey in their browser; or, with no passkey, to sign in again, which is that proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeletingStage {
    Ask,
    Busy,
    Confirm,
    Confirming,
    SignIn,
}

/// What the delete dialog shows, and does.
pub struct Deleting {
    pub stage: DeletingStage,
    /// Their handle, in what is erased.
    pub handle: Option<SharedString>,
    /// When it would be deleted, as the person reads a date: 5 January 2027.
    pub on: SharedString,
    /// Why it wasn't asked for, under it.
    pub problem: Option<SharedString>,
    /// Signing in again: the way in, or its code, in place.
    pub sign_in: Option<AnyElement>,
    pub on_delete: Press,
    /// Opens the page where they prove it is them again.
    pub on_open_page: Press,
    pub on_close: Press,
}

/// Asked once, with what goes and what stays; then, where the cloud asks it, proof that it is them.
pub fn delete_account_dialog(id: impl Into<ElementId>, asked: Deleting) -> Dialog {
    let (t, id, stage) = (text(), id.into(), asked.stage);
    let busy = matches!(stage, DeletingStage::Busy | DeletingStage::Confirming);
    let proving = matches!(stage, DeletingStage::Confirm | DeletingStage::Confirming);
    let (title, line) = match stage {
        _ if proving => (t.confirm_title.clone(), t.confirm_line.clone()),
        DeletingStage::SignIn => (t.sign_in_again_title.clone(), t.sign_in_again_line.clone()),
        _ => (t.delete_ask.clone(), t.delete_line(&asked.on)),
    };
    let mut actions = vec![
        Button::new(sub(&id, "cancel"), t.cancel.clone())
            .variant(ButtonVariant::Quiet)
            .on_click(pressed(asked.on_close.clone()))
            .into_any_element(),
    ];
    if proving {
        actions.push(
            Button::new(sub(&id, "open"), t.open_page_again.clone())
                .icon(IconName::External)
                .on_click(pressed(asked.on_open_page))
                .into_any_element(),
        );
    }
    if stage != DeletingStage::SignIn {
        let says = if proving {
            t.confirmed_delete.clone()
        } else {
            t.delete_do.clone()
        };
        actions.push(
            Button::new(sub(&id, "do"), says)
                .variant(ButtonVariant::Danger)
                .busy(busy)
                .on_click(pressed(asked.on_delete))
                .into_any_element(),
        );
    }
    let mut body = el(&STYLES, "deleting");
    if matches!(stage, DeletingStage::Ask | DeletingStage::Busy) {
        let erased = t.erased_what(asked.handle.as_deref());
        let fact = |key: String, value: String| {
            let said = El::new().text(value).into_any_element();
            (SharedString::from(key), said)
        };
        let facts = KeyValues::new([
            fact(t.erased.clone(), erased),
            fact(t.stays.clone(), t.stays_what.clone()),
        ]);
        body = body.child(el(&STYLES, "facts").styling(facts.key_width(64.)));
    }
    if let Some(sign_in) = asked.sign_in.filter(|_| stage == DeletingStage::SignIn) {
        body = body.element(sign_in);
    }
    if let Some(problem) = asked.problem {
        body = body.element(notice(sub(&id, "problem"), problem));
    }
    let close = asked.on_close;
    Dialog::new(sub(&id, "dialog"), title, move |window, cx| {
        close(window, cx)
    })
    .description(line)
    .holding(busy)
    .width(460.)
    .actions(actions)
    .child(body)
}

/// Across the top of Settings while the account waits to go: when, and Cancel deletion.
#[derive(IntoElement)]
pub struct DeletionBanner {
    id: ElementId,
    /// When it will be deleted: 5 January.
    on: SharedString,
    on_cancel: Press,
}

impl DeletionBanner {
    pub fn new(
        id: impl Into<ElementId>,
        on: impl Into<SharedString>,
        on_cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> DeletionBanner {
        DeletionBanner {
            id: id.into(),
            on: on.into(),
            on_cancel: Rc::new(on_cancel),
        }
    }
}

impl RenderOnce for DeletionBanner {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (t, id) = (text(), self.id);
        // The page's own column inside the banner's width: its padding there is a `max()` of a `calc()`, which the engine
        // doesn't read.
        let column = El::new()
            .style("display", "flex")
            .style("flex", "1")
            .style("align-items", "center")
            .style("gap", "10px")
            .style("max-width", "var(--page-width, 760px)")
            .style("margin", "0 auto")
            .style("padding", "0 var(--page-inline, 24px)")
            .child(
                el(&STYLES, "bannerMark")
                    .tag("svg")
                    .styling(Icon::new(IconName::Clock).size(14.)),
            )
            .child(
                el(&STYLES, "bannerWords")
                    .tag("span")
                    .text(t.banner(&self.on)),
            )
            .element(
                Button::new(sub(&id, "cancel"), t.cancel_deletion)
                    .size(ButtonSize::Small)
                    .on_click(pressed(self.on_cancel)),
            );
        el(&STYLES, "banner")
            .tag("output")
            .style("padding", "6px 0")
            .on(div().id(id).role(Role::Status))
            .finish(|banner| {
                banner
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe()
                    .into_any_element()
            })
            .child(column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_is_as_the_cloud_takes_one() {
        let takes = |handle: &str| handle_problem(handle).is_none();
        assert!(takes("mara") && takes("mara-okafor2") && takes(" mara "));
        assert!(!takes("") && !takes("-mara") && !takes("ma--ra") && !takes("Mara"));
        assert!(takes(&"a".repeat(39)) && !takes(&"a".repeat(40)));
    }

    #[test]
    fn a_name_is_one_line_and_not_too_long() {
        assert_eq!(name_problem("Mara Okafor"), None);
        assert_eq!(name_problem("  "), Some(text().name_empty));
        assert_eq!(name_problem("Mara\u{7}"), Some(text().name_empty));
        assert_eq!(name_problem(&"a".repeat(201)), Some(text().name_long));
    }

    /// Refused, or changed elsewhere, while it is typed in again: what is typed stays, and is kept as the field is left.
    #[test]
    fn what_is_being_typed_stays_where_the_name_changes_under_it() {
        use std::cell::RefCell;

        use althar_kit::harness;
        use gpui_kit::Role;

        let (name, kept) = (
            Rc::new(RefCell::new(String::from("Mara"))),
            Rc::new(RefCell::new(Vec::new())),
        );
        let (now, keeps) = (name.clone(), kept.clone());
        let mut app = harness::app();
        let cx = harness::open(&mut app, move |_, _| {
            let keeps = keeps.clone();
            let person = ProfilePerson {
                name: now.borrow().clone().into(),
                handle: None,
                picture: None,
            };
            ProfileHead::new("profile", person, ProfileProblems::default())
                .on_name(move |name, _, _| keeps.borrow_mut().push(name))
                .into_any_element()
        });
        // It hears its field left only in the window in front.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        harness::frame(cx);
        let field = (harness::nodes(cx).into_iter())
            .find(|node| node.node.role() == Role::TextInput)
            .expect("the name's field");
        harness::click(field.bounds.center(), cx);
        harness::keys("end", cx);
        harness::typed(" O", cx);
        *name.borrow_mut() = "Maria".to_owned();
        harness::frame(cx);
        harness::typed("k", cx);
        harness::keys("enter", cx);
        harness::frame(cx);
        assert_eq!(kept.borrow().len(), 1);
        assert_eq!(kept.borrow()[0].to_string(), "Mara Ok");
        // Changed while nothing is typed, the field shows it.
        *name.borrow_mut() = "Mara Okafor".to_owned();
        harness::frame(cx);
        harness::frame(cx);
        let field = (harness::nodes(cx).into_iter())
            .find(|node| node.node.role() == Role::TextInput)
            .expect("the name's field");
        assert_eq!(field.node.value().unwrap_or_default(), "Mara Okafor");
    }

    /// A name refused stays in its field with why under it, to send again; Escape puts back the one kept.
    #[test]
    fn a_name_that_didnt_go_through_stays_in_its_field() {
        use althar_kit::harness;
        use gpui_kit::Role;
        use std::cell::RefCell;
        let unsent = Rc::new(RefCell::new(None));
        let kept = Rc::new(RefCell::new(Vec::new()));
        let mut app = harness::app();
        let (given, keeps) = (unsent.clone(), kept.clone());
        let cx = harness::open(&mut app, move |_, _| {
            let keeps = keeps.clone();
            let person = ProfilePerson {
                name: "Mara".into(),
                handle: Some("mara".into()),
                picture: None,
            };
            ProfileHead::new("profile", person, ProfileProblems::default())
                .unsent(given.borrow().clone(), None)
                .on_name(move |name, _, _| keeps.borrow_mut().push(name))
                .into_any_element()
        });
        cx.update(|window, _| window.activate_window());
        let give = |name: Option<&str>, cx: &mut gpui_kit::VisualTestContext| {
            *unsent.borrow_mut() = name.map(|name| SharedString::from(name.to_owned()));
            cx.update(|window, _| window.refresh());
            harness::frame(cx);
            harness::frame(cx);
        };
        let name = text().name;
        let value = |cx: &mut gpui_kit::VisualTestContext| {
            let node = harness::node(cx, Role::TextInput, &name).node;
            node.value().map(str::to_owned)
        };
        give(Some("Mara O."), cx);
        assert_eq!(value(cx).as_deref(), Some("Mara O."));
        let field = harness::node(cx, Role::TextInput, &name);
        harness::click(field.bounds.center(), cx);
        harness::keys("enter", cx);
        harness::frame(cx);
        assert_eq!(*kept.borrow(), ["Mara O."], "sent again");
        let field = harness::node(cx, Role::TextInput, &name);
        harness::click(field.bounds.center(), cx);
        harness::keys("escape", cx);
        harness::frame(cx);
        assert_eq!(value(cx).as_deref(), Some("Mara"));
        assert_eq!(kept.borrow().len(), 1);
        // More typed since stays.
        give(None, cx);
        let field = harness::node(cx, Role::TextInput, &name);
        harness::click(field.bounds.center(), cx);
        harness::keys("ctrl-a", cx);
        cx.simulate_input("Mar");
        harness::frame(cx);
        give(Some("Mara O."), cx);
        assert_eq!(value(cx).as_deref(), Some("Mar"));
    }
}
