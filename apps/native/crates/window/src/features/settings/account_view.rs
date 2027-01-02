//! Settings › Your account, in this computer's own window (the renderer's `features/settings/account`): signed in, the
//! person's whole account on one page (who they are, how they sign in, where they're signed in, and deleting it); signed
//! out, the way in, in the same shape, or why they were signed out and that their projects here still work. And what every
//! section has of it: the card on top of the side, and the banner while the account waits to be deleted.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::{Again, keys};
use althar_client::{Pressed, Presses, Workspace, command_id};
use althar_contract::{
    CancelCloudDeletionPayload, CloudAccount, CloudEnded, CloudEndedWhy, CloudPerson, Lane, calls,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::IconName;
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, LinkButton, Problem, ProblemSize};
use althar_kit_screens::your_account::{
    self as kit, AccountCard, AccountPerson, AccountPlace, AccountRows, AccountWay, DeleteAccount,
    DeletionBanner, ProfileHead, ProfilePerson, SignInHero, SignInWays, SignedInPlaces, text,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement, SharedString, Window};

use crate::data::while_shown::WhileShown;
use crate::features::phones::model::PairedPhones;
use crate::host::Hosted;
use crate::model::{Scope, State};
use crate::shared::account::cloud_account::{
    By, CloudAccountModel, DeletingStage, PlaceKind, SignInWay, SignedInPlace, WayKind, day_of,
};
use crate::shared::account::cloud_sign_in::{AccountDoorStep, CloudSignIn};
use crate::shared::account::signed_out::known_why;
use crate::shared::account::view::sign_in_code;
use crate::shared::relay::view::RelayPlace;
use crate::shared::words::device;

static STYLES: Module = Module::new("renderer/features/settings/account/AccountSection.module.css");

fn person_of(person: &CloudPerson) -> AccountPerson {
    AccountPerson {
        name: person.name.clone().into(),
        picture: person.picture.clone().map(Into::into),
    }
}

fn said_under(id: &'static str, said: String) -> Problem {
    Problem::new(id, said).size(ProblemSize::Small)
}

/// The account as every section of Settings has it.
pub struct OwnAccount {
    workspace: Rc<Workspace>,
    account: WhileShown<CloudAccount>,
    /// Why the deletion wasn't cancelled.
    said: State<Option<String>>,
    presses: Presses,
    /// The sign-in the window's bar asked for, until Your account takes it.
    asked: Cell<bool>,
}

impl OwnAccount {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> Rc<OwnAccount> {
        Rc::new(OwnAccount {
            account: WhileShown::new(workspace.clone(), keys::cloud_account, scope),
            workspace,
            said: State::new(None, scope),
            presses: Presses::new(),
            asked: Cell::new(false),
        })
    }

    /// Your account is to start signing in, once.
    pub fn ask(&self) {
        self.asked.set(true);
    }

    /// Who the person is, a card above everything on the side: signed out, the way in; signed out without choosing to, who
    /// it was, quieter, with the dot of something to do. None until read, which it is from here on.
    pub fn card(
        &self,
        current: bool,
        on_open: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Option<AccountCard> {
        self.account.set_shown(true);
        let (account, t) = (self.account.data()?, text());
        let (person, ended) = (account.person.as_ref(), account.ended.as_ref());
        let line = match (person, ended) {
            (None, None) => t.or_make,
            (None, Some(_)) => t.signed_out,
            (Some(person), _) => match &person.handle {
                None => person.email.clone(),
                Some(handle) => format!("@{handle}"),
            },
        };
        let mut card = AccountCard::new("your-account", line, on_open);
        card.attention = (person.is_none() && ended.is_some()).then(|| t.sign_in_again.into());
        card.person = person.or(ended.map(|ended| &ended.person)).map(person_of);
        card.current = current;
        Some(card)
    }

    /// Across the top of Settings while the account waits to be deleted: when, and Cancel deletion.
    pub fn banner(self: &Rc<OwnAccount>) -> Option<El> {
        let account = self.account.data()?;
        let deletion = account.person.as_ref()?.deletion.as_ref()?;
        let cancels = self.clone();
        let on = day_of(&deletion.due_at, false, althar_words::clock::now());
        let mut banner = El::new().element(DeletionBanner::new("deletion", on, move |_, _| {
            cancels.cancel_deletion();
        }));
        if let Some(said) = self.said.get().clone() {
            banner = banner.element(Problem::new("deletion-kept", said).banner(true));
        }
        Some(banner)
    }

    /// Takes the deletion away at once, and puts it back, with its line, where the cloud didn't take it.
    fn cancel_deletion(self: &Rc<OwnAccount>) {
        let deletion = self
            .account
            .data()
            .and_then(|account| account.person.as_ref()?.deletion.clone());
        let (shown, back) = (self.clone(), self.clone());
        let send =
            self.workspace
                .calls()
                .call::<calls::CancelCloudDeletion>(CancelCloudDeletionPayload {
                    command_id: command_id(),
                    ..Default::default()
                });
        self.presses.press(
            self.workspace.runtime().spawn.as_ref(),
            Pressed::new(
                move |_| {
                    shown.said.update(|said| *said = None);
                    shown.person(|person| person.deletion = None);
                },
                send,
                move |failed, _| {
                    back.person(|person| person.deletion = deletion);
                    back.workspace.reads().invalidate(
                        &keys::cloud_account().key,
                        Again::Shown,
                        Lane::Immediate,
                    );
                    back.said.update(|said| *said = Some(failed.words()));
                },
            ),
        );
    }

    fn person(&self, change: impl FnOnce(&mut CloudPerson)) {
        self.workspace
            .reads()
            .set::<CloudAccount>(&keys::cloud_account().key, |was| {
                let mut account = was?.clone();
                account.person.as_mut().map(change)?;
                Some(account)
            });
    }
}

/// Your account's page.
pub struct AccountSection {
    sign_in: Rc<CloudSignIn>,
    model: Rc<CloudAccountModel>,
    /// Reaching this computer from anywhere, and the phones that would.
    relay: Option<RelayPlace>,
    phones: Rc<PairedPhones>,
    host: Hosted,
    scope: Scope,
    /// Signed out from here: the way in says so.
    left: State<bool>,
    /// Somebody was signed in as the page was last drawn.
    held: Cell<bool>,
}

impl AccountSection {
    pub fn new(workspace: Rc<Workspace>, host: Hosted, scope: &Scope) -> Rc<AccountSection> {
        let sign_in = CloudSignIn::new(workspace.clone(), scope, true);
        Rc::new(AccountSection {
            relay: RelayPlace::new(&workspace, host.clone(), scope),
            phones: PairedPhones::new(workspace.clone(), scope),
            model: CloudAccountModel::new(
                workspace,
                scope,
                Rc::new(sign_in.clone()),
                althar_words::clock::now(),
            ),
            sign_in,
            host,
            scope: scope.clone(),
            left: State::new(false, scope),
            held: Cell::new(false),
        })
    }

    /// The window came back to the front, as from the page a passkey proves them on.
    pub fn came_forward(&self) {
        self.model.window_focused();
    }

    /// Its parts, and `at_top` as they become the short way in: the page goes back to its top, as a browser's scroll
    /// anchoring takes it, rather than stay past the end of what is left.
    pub fn draw(
        self: &Rc<AccountSection>,
        own: &OwnAccount,
        at_top: impl FnOnce(),
    ) -> Vec<AnyElement> {
        self.model.sign_in_moved();
        let Some(account) = self.model.account() else {
            return Vec::new();
        };
        // Taken once: signing out later starts nothing, and signed in there is nothing to start.
        if own.asked.take() && account.person.is_none() {
            self.sign_in.sign_in();
        }
        if self.held.replace(account.person.is_some()) && account.person.is_none() {
            at_top();
        }
        match &account.person {
            Some(person) => self.signed_in(person),
            None => vec![self.signed_out(account.ended.as_ref()).into_any_element()],
        }
    }

    fn signed_in(self: &Rc<AccountSection>, person: &CloudPerson) -> Vec<AnyElement> {
        let mut drawn = vec![self.profile(person).into_any_element()];
        let phone = self.phones.first_name();
        drawn.extend(
            self.relay
                .iter()
                .flat_map(|relay| relay.card(phone.clone())),
        );
        drawn.push(self.ways().into_any_element());
        drawn.push(self.places().into_any_element());
        let deleting = self.model.deleting();
        if person.deletion.is_none() {
            let asks = self.model.clone();
            let mut delete = DeleteAccount::new("delete-account", move |_, _| asks.ask_delete());
            delete.said = deleting.said.map(Into::into);
            drawn.push(delete.into_any_element());
        }
        if let Some(stage) = deleting.stage {
            let (deletes, opens, closes) =
                (self.model.clone(), self.model.clone(), self.model.clone());
            let dialog = kit::delete_account_dialog(
                "deleting-account",
                kit::Deleting {
                    stage: match stage {
                        DeletingStage::Ask => kit::DeletingStage::Ask,
                        DeletingStage::Busy => kit::DeletingStage::Busy,
                        DeletingStage::Confirm => kit::DeletingStage::Confirm,
                        DeletingStage::Confirming => kit::DeletingStage::Confirming,
                        DeletingStage::SignIn => kit::DeletingStage::SignIn,
                    },
                    handle: person.handle.clone().map(Into::into),
                    on: deleting.on.into(),
                    problem: deleting.problem.map(Into::into),
                    sign_in: Some(self.prove_by_signing_in("deleting").into_any_element()),
                    on_delete: Rc::new(move |_, _| deletes.delete_account()),
                    on_open_page: Rc::new(move |_, _| opens.open_proof_page_now()),
                    on_close: Rc::new(move |_, _| closes.close_delete()),
                },
            );
            drawn.push(dialog.into_any_element());
        }
        drawn
    }

    fn profile(self: &Rc<AccountSection>, person: &CloudPerson) -> ProfileHead {
        let problems = self.model.problems();
        let (names, handles, removes) =
            (self.model.clone(), self.model.clone(), self.model.clone());
        let (chooses, drops) = (self.clone(), self.clone());
        ProfileHead::new(
            "profile",
            ProfilePerson {
                name: person.name.clone().into(),
                handle: person.handle.clone().map(Into::into),
                picture: person.picture.clone().map(Into::into),
            },
            kit::ProfileProblems {
                name: problems.name.map(Into::into),
                handle: problems.handle.map(Into::into),
                picture: problems.picture.map(Into::into),
            },
        )
        .unsent(
            self.model.profile_unsent("name").map(Into::into),
            self.model.profile_unsent("handle").map(Into::into),
        )
        .on_name(move |name, _, _| names.set_name(&name))
        .on_handle(move |handle, _, _| handles.set_handle(&handle))
        .on_choose_picture(move |_, _| chooses.take_picture(chooses.host.pick_portrait()))
        .on_drop_picture(move |paths, _, _| {
            if let Some(path) = paths.first() {
                drops.take_picture(drops.host.read_portrait(path.clone()));
            }
        })
        .on_remove_picture(move |_, _| removes.remove_picture())
    }

    /// The picture chosen, once it is read.
    fn take_picture(
        &self,
        read: futures_lite::future::BoxedLocal<
            Option<crate::shared::account::cloud_account::Picture>,
        >,
    ) {
        let model = self.model.clone();
        self.scope.detach(async move {
            if let Some(picture) = read.await {
                model.choose_picture(picture);
            }
        });
    }

    fn ways(self: &Rc<AccountSection>) -> SignInWays {
        let ways = self.model.ways();
        let notice = match self.model.proving() {
            Some(proving) => Some(self.proving(proving.by, proving.busy, proving.problem)),
            None => ways
                .said
                .map(|said| said_under("ways-said", said).into_any_element()),
        };
        let mut drawn = SignInWays::new(
            "ways-in",
            AccountRows {
                rows: ways
                    .rows
                    .map(|rows| rows.into_iter().map(kit_way).collect()),
                failed: ways.failed.map(Into::into),
                notice,
            },
        );
        let (reads, removes, adds) = (self.model.clone(), self.model.clone(), self.model.clone());
        let host = self.host.clone();
        drawn.on_retry = Rc::new(move |_, _| reads.read_ways_again());
        drawn.on_remove = Rc::new(move |way, _, _| removes.remove_way(&own_way(way)));
        drawn.on_add_passkey = Rc::new(move |_, _| {
            if let Some(page) = adds.add_passkey() {
                host.open_page(&page);
            }
        });
        drawn
    }

    fn places(self: &Rc<AccountSection>) -> SignedInPlaces {
        let places = self.model.places();
        let mut drawn = SignedInPlaces::new(
            "signed-in-places",
            AccountRows {
                rows: (places.rows).map(|rows| rows.into_iter().map(kit_place).collect()),
                failed: places.failed.map(Into::into),
                notice: places
                    .said
                    .map(|said| said_under("places-said", said).into_any_element()),
            },
        );
        let (reads, leaves, ends) = (self.model.clone(), self.clone(), self.model.clone());
        drawn.on_retry = Rc::new(move |_, _| reads.read_places_again());
        drawn.on_sign_out_here = Rc::new(move |_, _| {
            leaves.left.update(|left| *left = true);
            leaves.sign_in.sign_out();
        });
        drawn.on_sign_out = Rc::new(move |place, _, _| ends.sign_out_place(&own_place(place)));
        drawn
    }

    /// Under the ways in: the proof a removal waits on.
    fn proving(
        self: &Rc<AccountSection>,
        by: By,
        busy: bool,
        problem: Option<String>,
    ) -> AnyElement {
        let t = text();
        let line = match by {
            By::Passkey => t.confirm_line,
            By::SignIn => t.sign_in_again_line,
        };
        let stops = self.model.clone();
        let leave = LinkButton::new("proving-cancel", t.cancel)
            .on_click(move |_, _, _| stops.stop_proving());
        let mut drawn =
            el(&STYLES, "proving").child(el(&STYLES, "provingLine").tag("p").text(line));
        if let Some(problem) = problem {
            drawn = drawn.element(said_under("proving-problem", problem));
        }
        let ways = el(&STYLES, "provingWays").tag("span");
        match by {
            By::Passkey => {
                let (again, opens) = (self.model.clone(), self.model.clone());
                drawn.child(
                    ways.element(
                        Button::new("proving-done", t.confirmed_delete)
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ink)
                            .busy(busy)
                            .on_click(move |_, _, _| again.prove_again()),
                    )
                    .element(
                        Button::new("proving-open", t.open_page_again)
                            .size(ButtonSize::Small)
                            .icon(IconName::External)
                            .on_click(move |_, _, _| opens.open_proof_page_now()),
                    )
                    .element(leave),
                )
            }
            By::SignIn => drawn
                .child(self.prove_by_signing_in("proving"))
                .child(ways.element(leave)),
        }
        .into_any_element()
    }

    /// Signing in again to prove it is them: the way in, then its code in place.
    fn prove_by_signing_in(self: &Rc<AccountSection>, id: &'static str) -> El {
        let proves = self.model.clone();
        self.way_in(id, text().sign_in_again, true, move || {
            proves.sign_in_to_prove();
        })
    }

    /// The code of the sign-in under way, or the button that starts one, with why the last stopped over it.
    fn way_in(
        self: &Rc<AccountSection>,
        id: &'static str,
        says: String,
        small: bool,
        sign_in: impl Fn() + Clone + 'static,
    ) -> El {
        let (step, again) = (self.sign_in.step(), sign_in.clone());
        let code = sign_in_code(id, &self.sign_in, &self.host, again);
        if let Some(code) = code {
            return code;
        }
        let mut ways = el(&STYLES, "provingWays").tag("span");
        if let AccountDoorStep::Failed { said } = step {
            ways = ways.element(said_under("sign-in-failed", said));
        }
        let mut button = Button::new(SharedString::from(format!("{id}-sign-in")), says)
            .icon(IconName::External)
            .on_click(move |_, _, _| sign_in());
        if small {
            button = button.size(ButtonSize::Small);
        }
        ways.element(button)
    }

    /// Signed out: the way in; signed out without choosing to, why, and whose.
    fn signed_out(self: &Rc<AccountSection>, ended: Option<&CloudEnded>) -> SignInHero {
        let (t, step) = (text(), self.sign_in.step());
        let code = matches!(
            step,
            AccountDoorStep::Starting
                | AccountDoorStep::Code { .. }
                | AccountDoorStep::RanOut { .. }
        );
        let title = match ended {
            _ if code => t.finish,
            None => t.sign_in_title,
            Some(ended) => match known_why(&ended.why) {
                Some(CloudEndedWhy::Elsewhere) => t.why.elsewhere,
                Some(CloudEndedWhy::RanOut) => t.why.ran_out,
                _ => t.signed_out,
            },
        };
        let line = match ended {
            _ if code => t.finish_line,
            Some(_) => t.still_work,
            None if step == AccountDoorStep::Stopped => {
                let door = words().kit.screens.account_door(device().this);
                door.stopped_line.to_owned()
            }
            None if *self.left.get() => t.sign_in_line_after,
            None => t.sign_in_line,
        };
        let says = match ended {
            None => t.sign_in,
            Some(_) => t.sign_in_again,
        };
        let signs_in = self.sign_in.clone();
        let way_in = self.way_in("signed-out", says, false, move || signs_in.sign_in());
        SignInHero::new(
            "sign-in-hero",
            ended.map(|ended| person_of(&ended.person)),
            title,
            line,
            way_in,
        )
    }
}

fn kit_way(way: SignInWay) -> AccountWay {
    AccountWay {
        id: way.id.into(),
        kind: match way.kind {
            WayKind::Passkey => kit::WayKind::Passkey,
            WayKind::Email => kit::WayKind::Email,
            WayKind::Github => kit::WayKind::Github,
            WayKind::Google => kit::WayKind::Google,
            WayKind::Apple => kit::WayKind::Apple,
        },
        title: way.title.into(),
        note: Some(way.note.into()),
    }
}

/// The way in a row stands for, as the model takes it.
fn own_way(way: &AccountWay) -> SignInWay {
    SignInWay {
        id: way.id.to_string(),
        kind: match way.kind {
            kit::WayKind::Passkey => WayKind::Passkey,
            kit::WayKind::Email => WayKind::Email,
            kit::WayKind::Github => WayKind::Github,
            kit::WayKind::Google => WayKind::Google,
            kit::WayKind::Apple => WayKind::Apple,
        },
        title: way.title.to_string(),
        note: way.note.clone().unwrap_or_default().to_string(),
    }
}

fn kit_place(place: SignedInPlace) -> AccountPlace {
    AccountPlace {
        id: place.id.into(),
        kind: match place.kind {
            PlaceKind::Here => kit::PlaceKind::Here,
            PlaceKind::Browser => kit::PlaceKind::Browser,
            PlaceKind::App => kit::PlaceKind::App,
        },
        title: place.title.into(),
        note: Some(place.note.into()),
    }
}

/// The place a row stands for, as the model takes it.
fn own_place(place: &AccountPlace) -> SignedInPlace {
    SignedInPlace {
        id: place.id.to_string(),
        kind: match place.kind {
            kit::PlaceKind::Here => PlaceKind::Here,
            kit::PlaceKind::Browser => PlaceKind::Browser,
            kit::PlaceKind::App => PlaceKind::App,
        },
        title: place.title.to_string(),
        note: place.note.clone().unwrap_or_default().to_string(),
    }
}
