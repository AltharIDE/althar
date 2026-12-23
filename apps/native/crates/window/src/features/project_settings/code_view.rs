//! What a project's code and issues are (the renderer's `CodeSection.tsx` and `ArtifactsGroup.tsx`): its repositories, as
//! modules fanning into the code hosts their work goes to; then the trackers its tasks' issues are on, where its issues
//! go above them, each by its mark, saying who Althar is there, or in violet that it isn't connected or is signed out,
//! with the button that connects it or signs in again; one quiet line where there are none; then where artifacts are
//! saved. Connections are Althar's, for every project: managing them is in Althar's own settings.

use std::rc::Rc;

use althar_contract::{ArtifactsHow, ConnectionList, ProjectRepository};
use althar_kit::css::El;
use althar_kit::foundations::{BrandMark, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, HeadingLevel, IconButton, IconButtonSize, Problem,
    ProblemSize, Select, SelectOption,
};
use althar_kit_setup::control_center::{ControlLine, ControlTone};
use althar_kit_setup::{
    ContainerChoice, SettingGroup, SettingInfo, SettingItem, SettingItems, SettingList,
    SettingNote, SettingNoteTone, SettingRow, SettingSwitch, TrackerBinding, TrackerChoice,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, ParentElement as _, SharedString, Window};

use super::artifacts::{ArtifactsModel, Change};
use super::standing::{Standing, standing_of};
use super::tracker::{ContainerOption, ProjectTrackerModel};
use crate::features::connections::dialog_view::{Opening, opening_for};
use crate::features::connections::view::Connecting;
use crate::features::project::front::{Tracker, issues_text, tracker_id_of};
use crate::features::repositories::model::{Answer, RepositoriesModel};
use crate::features::repositories::view::OnConnect;
use crate::host::Hosted;
use crate::shared::repositories::host_repositories::service_of_product;
use crate::shared::words::{product_brand, product_name};
use crate::views::brands::service_mark;

/// KES issues · Linear; a tracker whose issues share no key by its name alone: Trello cards.
fn issues(tracker: &Tracker) -> String {
    let said = issues_text(tracker);
    match tracker.key {
        None => said,
        Some(_) => words()
            .app
            .settings
            .code
            .issues_on(&said, product_name(tracker.product)),
    }
}

/// The offer, once, to push a fork's tasks' branches to the repository it forks, where its host says the person can now.
pub fn fork_offer(model: &RepositoriesModel) -> Vec<AnyElement> {
    let Some((one, upstream)) = model
        .offering()
        .and_then(|one| Some((one.id.clone(), one.fork?.upstream)))
    else {
        return Vec::new();
    };
    let t = &words().kit.setup.upstream_offer;
    let answer = |answer: Answer| {
        let (model, id) = (model.clone(), one.clone());
        move |_: &gpui_kit::ClickEvent, _: &mut Window, _: &mut App| model.answer(&id, answer)
    };
    let note = SettingNote::new(
        El::new()
            .tag("span")
            .text(format!("{} ", t.what(&upstream)))
            .inline(SettingInfo::new("fork-offer-stays", t.stays))
            .into_any_element(),
    )
    .tone(SettingNoteTone::Yours)
    .action(
        El::new()
            .style("display", "flex")
            .style("align-items", "center")
            .style("gap", "8px")
            .element(
                Button::new("fork-not-now", t.not_now)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .on_click(answer(Answer::NotNow)),
            )
            .element(
                Button::new("fork-accept", t.accept)
                    .size(ButtonSize::Small)
                    .on_click(answer(Answer::Upstream)),
            ),
    );
    let mut said = vec![note.into_any_element()];
    said.extend(model.offer_failed().map(|error| {
        Problem::new("fork-offer-error", error)
            .size(ProblemSize::Small)
            .into_any_element()
    }));
    said
}

/// Goes to Althar's own settings.
pub type OnManage = Rc<dyn Fn(&mut Window, &mut App)>;

/// The trackers, and where its issues go.
pub struct Trackers<'a> {
    /// The one it is bound to first, then those its tasks' issues are on.
    pub trackers: &'a [Tracker],
    pub list: Option<&'a ConnectionList>,
    pub bound: &'a Rc<ProjectTrackerModel>,
    pub host: &'a Hosted,
    /// Connects a code host or tracker, over the page.
    pub on_connect: OnConnect,
    /// Althar's own settings, at its code hosts and trackers.
    pub on_manage: OnManage,
}

impl Trackers<'_> {
    fn item(&self, tracker: &Tracker) -> SettingItem {
        let t = &words().app.settings.code;
        let id = tracker_id_of(tracker);
        let standing = standing_of(self.list, tracker);
        let mark = BrandMark::new(service_mark(product_brand(tracker.product))).size(16.);
        let yours = |words: String| {
            ControlLine::new(Some(ControlTone::Yours))
                .words(words)
                .into_any_element()
        };
        let mut item = SettingItem::new(SharedString::from(id.clone()), issues(tracker)).mark(mark);
        item = match &standing {
            Standing::Connected { login } => item.detail(t.standing.connected(login)),
            Standing::NotConnected => item.detail(yours(t.standing.not_connected.to_owned())),
            Standing::SignedOut { login, .. } => item.detail(yours(t.standing.signed_out(login))),
        };
        // Its drafts go here, where its issues are on others too.
        if tracker.bound && self.trackers.len() > 1 {
            item = item.aside(t.drafts_here);
        }
        // Signed out, its page is still there to open.
        if let Some(url) = tracker
            .url
            .clone()
            .filter(|_| standing != Standing::NotConnected)
        {
            let host = self.host.clone();
            item = item.actions(
                IconButton::new(
                    SharedString::from(format!("open-{id}")),
                    IconName::External,
                    t.open_on(product_name(tracker.product)),
                )
                .size(IconButtonSize::Small)
                .on_click(move |_, _, _| host.open_page(&url)),
            );
        }
        // Signed out, the very connection its issues go through signs in again, whoever else is signed in there.
        let (opening, label) = match standing {
            Standing::Connected { .. } => return item,
            Standing::SignedOut { connection_id, .. } => (
                Opening::One(Connecting {
                    service: service_of_product(tracker.product),
                    again: Some(connection_id),
                    server: false,
                }),
                t.sign_in,
            ),
            Standing::NotConnected => (
                opening_for(self.list, tracker.product, tracker.at.as_deref()),
                t.connect,
            ),
        };
        let connect = self.on_connect.clone();
        item.control(
            Button::new(SharedString::from(format!("connect-{id}")), label)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Signal)
                .on_click(move |_, window, cx| connect(opening.clone(), window, cx)),
        )
    }

    fn connects(&self, id: &'static str, label: &'static str) -> Button {
        let connect = self.on_connect.clone();
        Button::new(id, label)
            .variant(ButtonVariant::Quiet)
            .size(ButtonSize::Small)
            .icon(IconName::Plug)
            .on_click(move |_, window, cx| connect(Opening::All, window, cx))
    }

    pub fn draw(&self) -> AnyElement {
        let t = &words().app.settings.code;
        let manage = self.on_manage.clone();
        let mut action = El::new()
            .style("display", "flex")
            .style("align-items", "center")
            .style("gap", "8px");
        if !self.trackers.is_empty() {
            action = action.element(self.connects("connect-another", t.connect_another));
        }
        action = action.element(
            Button::new("manage-connections", t.manage)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .on_click(move |_, window, cx| manage(window, cx)),
        );
        let mut group = SettingGroup::new("trackers", t.trackers)
            .note(t.trackers_note)
            .heading_level(HeadingLevel::H3)
            .action(action);
        let bound = self.bound.shown(self.list);
        if !bound.trackers.is_empty() {
            let container = |one: ContainerOption| ContainerChoice {
                id: one.id.into(),
                label: one.label.into(),
            };
            let (choosing, placing) = (self.bound.clone(), self.bound.clone());
            group = group.child(
                SettingList::new().rows(
                    TrackerBinding::new(
                        "tracker-binding",
                        bound
                            .trackers
                            .into_iter()
                            .map(|one| TrackerChoice {
                                id: one.id.into(),
                                label: one.label.into(),
                                brand: Some(service_mark(product_brand(one.product))),
                            })
                            .collect(),
                        bound.value.map(Into::into),
                        bound.container.map(container),
                        bound
                            .containers
                            .map(|all| all.into_iter().map(container).collect()),
                    )
                    .gone(bound.gone)
                    .on_change(move |id, _, _| choosing.choose(id.as_deref()))
                    .on_container(move |one, _, _| {
                        placing.choose_container(one.map(|one| ContainerOption {
                            id: one.id.to_string(),
                            label: one.label.to_string(),
                        }));
                    }),
                ),
            );
        }
        if let Some(error) = self.bound.failed() {
            group = group.child(Problem::new("tracker-failed", error).size(ProblemSize::Small));
        }
        group = if self.trackers.is_empty() {
            group.child(
                SettingNote::new(t.none)
                    .action(self.connects("connect-tracker", t.connect_tracker)),
            )
        } else {
            group.child(
                SettingItems::new("tracker-items")
                    .label(t.trackers)
                    .items(self.trackers.iter().map(|one| self.item(one))),
            )
        };
        group.into_any_element()
    }
}

/// Where the project's artifacts go in git, beside its repositories.
pub fn artifacts(
    model: &Rc<ArtifactsModel>,
    repositories: &Rc<Vec<ProjectRepository>>,
) -> AnyElement {
    let t = &words().app.settings.artifacts;
    let shown = model.shown(repositories);
    let option = |value: String, label: String| SelectOption {
        value: value.into(),
        label: label.into(),
        disabled: false,
    };
    let set = |change: Change| {
        let (model, repositories) = (model.clone(), repositories.clone());
        move || model.set(&change, &repositories)
    };
    let places: Vec<_> = shown
        .places
        .into_iter()
        .map(|one| option(one.value, one.label))
        .collect();
    let (placing, all) = (model.clone(), repositories.clone());
    let value = shown.value;
    let saved_in = SettingRow::new("artifacts-place", t.saved_in, move |_, _, _| {
        Select::new("artifacts-place-choice", places, value.map(Into::into))
            .label(t.saved_in)
            .placeholder(t.unset)
            .searchable(true)
            .width(240.)
            .on_change(move |value, _, _| placing.set(&Change::Place(value.to_string()), &all))
            .into_any_element()
    });
    let (how, known) = (shown.how, shown.known);
    let (by_pr, by_main) = (
        set(Change::How(ArtifactsHow::Pr)),
        set(Change::How(ArtifactsHow::Main)),
    );
    let goes_in = SettingRow::new("artifacts-how", t.how, move |_, _, _| {
        Select::new(
            "artifacts-how-choice",
            vec![
                option("pr".to_owned(), t.pr.to_owned()),
                option("main".to_owned(), t.main.to_owned()),
            ],
            Some(how.as_str().into()),
        )
        .label(t.how)
        .width(240.)
        .disabled(!known)
        .on_change(move |value, _, _| {
            if value.as_ref() == "main" {
                by_main();
            } else {
                by_pr();
            }
        })
        .into_any_element()
    })
    .note(if how == ArtifactsHow::Pr {
        t.pr_note
    } else {
        t.main_note
    });
    let (following, not) = (set(Change::Follow(true)), set(Change::Follow(false)));
    let on = move |follow: bool, _: &mut Window, _: &mut App| {
        if follow {
            following();
        } else {
            not();
        }
    };
    let follow = if known {
        SettingSwitch::new("artifacts-follow", t.follow, shown.follow, on)
    } else {
        SettingSwitch::disabled("artifacts-follow", t.follow, shown.follow)
    }
    .note(t.follow_note);
    SettingGroup::new("artifacts", t.title)
        .heading_level(HeadingLevel::H3)
        .note(t.note)
        .child(SettingList::new().rows(saved_in).rows(goes_in).rows(follow))
        .into_any_element()
}
