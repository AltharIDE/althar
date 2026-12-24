//! A new project's setup, beside its name (the renderer's `features/newProject/SetupSide.tsx`): where its code comes from,
//! three ways side by side, and under them the one chosen; where its code lives; and where its issues go. A host or
//! tracker not connected yet connects in place, where it was asked for, its walk where the list or the choices were, and
//! back to them once it ends.
//!
//! While it is being made, the web's `<fieldset disabled>` greys each part; here the model takes no change then, and the
//! parts keep their look.

use std::rc::Rc;

use althar_contract::Service;
use althar_kit::control::fieldset;
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{BrandMark, Icon, IconName};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, LinkButton, Menu, MenuItem, Select, SelectOption,
    SelectVariant,
};
use althar_kit_setup::ConnectCardAlign;
use althar_kit_setup::project_setup::{
    HostedRepository, LimitedBy, NewRepositoryFields, RepositoryOwner, RepositoryVisibility,
    SetupConnectRow, SetupDrop, SetupFixed, SetupHost, SetupLimited, SetupLineTone, SetupPick,
    SetupPicks, SetupRepositories, SetupSection, SetupSource, SetupStatus, SetupWay, SetupWays,
    SetupZone, project_setup_text,
};
use althar_kit_setup::repository_pick::{
    RepositoryChoice, RepositoryPick, RepositoryPickProps, RepositoryPickSaid,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Window};

use super::draft::{DraftFolder, DraftIssues, FolderGit, Named, StepState, Way, clone_folders};
use super::model::{NewProjectModel, Shown};
use super::setup::{Away, Home, HomePicks, at_owner};
use crate::features::connections::flow_view::connect_flow;
use crate::features::connections::walk::Connect;
use crate::features::connections::ways::{hosts_code, service_id, service_named};
use crate::features::workspaces::folder_offer_view::folder_offer;
use crate::shared::repositories::found::facts_of;
use crate::shared::repositories::host_repositories as hosted;
use crate::shared::words::{Brand, under};
use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/features/newProject/NewProject.module.css");

/// The room what a way holds has, whichever it is.
pub const HEIGHT: f32 = 196.;

/// Opens a project, by its id.
pub type OnProject = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The side: what is read of the draft as it is drawn, and what its presses change.
pub struct Side<'a> {
    pub model: &'a Rc<NewProjectModel>,
    pub shown: &'a Shown,
    /// Folders are held over the page.
    pub over: bool,
    pub on_open: OnProject,
    /// The first run's step: only where its code comes from, as where it lives and its issues are steps of their own;
    /// and in place of the folders chosen, the list of what this computer has.
    pub first: Option<AnyElement>,
    pub height: f32,
}

fn mark(brand: Brand, size: f32) -> BrandMark {
    BrandMark::new(service_mark(brand)).size(size)
}

fn way_shown(way: Way) -> SetupWay {
    match way {
        Way::Clone => SetupWay::Clone,
        Way::Folder => SetupWay::Folder,
        Way::New => SetupWay::New,
    }
}

fn status(state: StepState) -> SetupStatus {
    match state {
        StepState::Idle => SetupStatus::Idle,
        StepState::Waiting => SetupStatus::Waiting,
        StepState::Doing => SetupStatus::Doing,
        StepState::Done => SetupStatus::Done,
    }
}

/// A host as the kit has it.
pub fn host_shown(host: &hosted::SetupHost) -> SetupHost {
    SetupHost {
        id: host.id.clone().into(),
        name: host.name.clone().into(),
        brand: service_mark(host.brand),
        thing: host.thing.clone().into(),
        connected: host.connected,
        how: host.how.clone().into(),
    }
}

/// A repository on a host as the kit has it.
pub fn row(one: &hosted::HostedRepository) -> HostedRepository {
    HostedRepository {
        id: one.id.clone().into(),
        host: one.host.clone().into(),
        owner: one.owner.clone().into(),
        name: one.name.clone().into(),
        description: one.description.clone().map(Into::into),
        private: one.private,
        pushed: one.pushed.clone().map(Into::into),
        like: one.like,
        archived: one.archived,
        here: one.here.clone().map(Into::into),
        from: one.from.clone().map(Into::into),
        brand: one.brand.map(service_mark),
    }
}

/// A service's walk in, in place, with a way back to what was there before it (`ConnectInPlace`).
pub fn walk_in_place(walk: &Rc<Connect>, place: &str, on_done: impl Fn() + 'static) -> El {
    let stepping = walk.clone();
    el(&STYLES, "inPlace")
        // In a box of its own, which `.inPlace > :first-child` makes as wide as the place.
        .child(El::new().element(connect_flow(
            "connect-here",
            walk,
            place,
            true,
            ConnectCardAlign::Start,
        )))
        .element(
            LinkButton::new("connect-back", words().app.projects.setup_side.back)
                .class(&STYLES, "inPlaceBack")
                .on_click(move |_, _, _| {
                    if !stepping.back() {
                        on_done();
                    }
                }),
        )
}

impl Side<'_> {
    /// What a press does to the model.
    fn press(
        &self,
        does: impl Fn(&Rc<NewProjectModel>) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let model = self.model.clone();
        move |_, _| does(&model)
    }

    /// The walk in to a service, where one of `services` was asked for here.
    fn walking(&self, wanted: impl Fn(Service) -> bool) -> Option<El> {
        let walk = self.model.connecting().filter(|one| wanted(one.service))?;
        let model = self.model.clone();
        Some(walk_in_place(&walk, &self.model.place().name, move || {
            model.end_connect()
        }))
    }

    /// The setup, whole.
    pub fn draw(mut self) -> El {
        let first = self.first.take();
        let only_source = first.is_some();
        let setup = &self.shown.setup;
        let model = self.model.clone();
        let hosts = self.shown.hosts.hosts.iter().map(host_shown).collect();
        let mut text = project_setup_text();
        let place = self.model.place();
        if place.remote {
            text.folder_note = words().app.projects.setup_side.folder_note(&place.name);
        }
        let mut stack = el(&STYLES, "stack").element(
            SetupWays::new("ways", way_shown(setup.way), hosts, self.height + 40.)
                .text(text)
                .focus_when(self.model.refocus.clone())
                .on_way(move |way, _, _| {
                    model.on_way(match way {
                        SetupWay::Clone => Way::Clone,
                        SetupWay::Folder => Way::Folder,
                        SetupWay::New => Way::New,
                    });
                })
                .child(match setup.way {
                    Way::Clone => self.clones(),
                    Way::Folder => match first {
                        // The body is a grid, whose child fills its room, so what is in it takes the room it is given: the
                        // web's is the grid's child itself, and this wrapper passes the room on.
                        Some(own) => El::new().style("display", "grid").element(own),
                        None if self.model.place().remote => self.there(),
                        None => match self.model.offer() {
                            Some(offer) => folder_offer(
                                &offer,
                                {
                                    let model = self.model.clone();
                                    Rc::new(move |url, _| model.open_page(url))
                                },
                                Rc::new(self.press(|model| model.choose_again())),
                                Rc::new(self.press(|model| model.keep_here())),
                            ),
                            None => self.folders(),
                        },
                    },
                    Way::New => self.fresh(),
                }),
        );
        // Where its code lives and its issues: not for a project removed from Althar, which comes back as it was.
        if setup.back.is_none() && !only_source {
            if let Some(home) = self.home() {
                stack = stack.element(home);
            }
            if let Some(issues) = self.issues() {
                stack = stack.element(issues);
            }
        }
        // `<fieldset disabled={creating}>`: while it is being made, nothing of its setup moves.
        el(&STYLES, "fieldset").element(fieldset(self.shown.draft.creating, stack))
    }

    /// The repositories to clone; once some are being cloned, or are, each filling as Create works through them.
    fn clones(&self) -> El {
        let t = &words().app.projects.setup_side;
        let Shown {
            draft,
            hosts,
            usual,
            ..
        } = self.shown;
        // Where a clone goes, said of each: the usual place, or the one chosen.
        let into = draft
            .clone_into
            .as_ref()
            .or(usual.as_ref())
            .map(|place| place.place.as_str());
        let begun = draft
            .clones
            .iter()
            .any(|clone| draft.cloned(&clone.id).is_some());
        if !draft.clones.is_empty() && (draft.creating || begun) {
            let folders = clone_folders(&draft.clones, &draft.folders);
            let each = draft.clones.iter().map(|clone| {
                let (owner, name) = clone.remote.rsplit_once('/').unwrap_or(("", &clone.remote));
                let cloned = draft.cloned(&clone.id);
                let folder = folders
                    .iter()
                    .find(|(id, _)| *id == clone.id)
                    .map_or(name, |(_, folder)| folder);
                let place = match (cloned, &clone.here, into) {
                    (Some(cloned), _, _) => cloned.place.clone(),
                    (None, Some(here), _) => here.r#where.clone(),
                    (None, None, Some(into)) => under(into, folder),
                    (None, None, None) => clone.host_name.clone(),
                };
                let mark = match clone.product {
                    Some(product) => {
                        mark(crate::shared::words::product_brand(product), 22.).into_any_element()
                    }
                    None => Icon::new(IconName::Download).size(18.).into_any_element(),
                };
                El::new().element(
                    SetupSource::new(
                        ElementId::from(SharedString::from(format!("clone-{}", clone.id))),
                        mark,
                        name.to_owned(),
                        place,
                    )
                    .owner(owner.to_owned())
                    .filling(
                        draft.creating
                            && draft.steps.source == StepState::Doing
                            && cloned.is_none(),
                    ),
                )
            });
            return El::new()
                .element(SetupZone::new().child(el(&STYLES, "folders").children(each)));
        }
        let (query, choosing, connecting, retrying, widening) = (
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
            self.model.clone(),
        );
        let limits = hosts.limited.clone();
        let list = SetupRepositories::new(
            "repositories",
            hosts.hosts.iter().map(host_shown).collect(),
            hosts
                .repositories
                .as_ref()
                .map(|all| all.iter().map(row).collect()),
            self.height,
        )
        .failed(
            hosts
                .failed
                .iter()
                .map(|service| service_id(*service).into())
                .collect(),
        )
        .limited(
            limits
                .iter()
                .map(|one| SetupLimited {
                    host: one.host.clone().into(),
                    by: match one.by.as_str() {
                        "app" => LimitedBy::App,
                        _ => LimitedBy::Token,
                    },
                    url: one.url.clone().map(Into::into),
                    owner: one.owner.clone().map(Into::into),
                })
                .collect(),
        )
        .on_widen(move |asked, _, _| {
            if let Some(one) = limits.iter().find(|one| one.host == asked.host.as_ref()) {
                widening.lists().widen(one);
            }
        })
        .query(draft.query.clone())
        .pasted(hosts.pasted.as_ref().map(row))
        .chosen(
            draft
                .clones
                .iter()
                .map(|clone| clone.id.clone().into())
                .collect(),
        )
        .connecting(self.walking(hosts_code).map(IntoElement::into_any_element))
        .on_retry(move |_, _| retrying.lists().retry())
        .on_query(move |typed, _, _| query.on_query(typed))
        .on_choose(move |id, _, _| choosing.choose_clone(id))
        .on_connect(move |host, _, _| {
            if let Some(service) = service_named(host) {
                connecting.connect(service);
            }
        });
        let drawn = El::new().element(list);
        // Where those cloned go, said once under the list; not for one here already.
        if !draft.clones.iter().any(|clone| clone.here.is_none()) {
            return drawn;
        }
        let place = el(&STYLES, "cloneWhere").tag("p");
        // Another computer's workspace says the one place: there is no picker there.
        if self.model.place().remote {
            return drawn.children(
                into.map(|into| place.child(El::new().tag("span").text((*t).into(into)))),
            );
        }
        let choose = self.press(|model| model.choose_clone_into());
        drawn.child(match into {
            None => place.element(
                LinkButton::new("choose-where", t.choose_where)
                    .on_click(move |_, window, cx| choose(window, cx)),
            ),
            Some(into) => place
                .child(El::new().tag("span").text((*t).into(into)))
                .element(
                    LinkButton::new("change-where", t.change)
                        .aria_label(t.change_clone_where)
                        .on_click(move |_, window, cx| choose(window, cx)),
                ),
        })
    }

    /// The new repository, placed; or the way to say where it goes.
    fn fresh(&self) -> El {
        let t = &words().app.projects.setup_side;
        let draft = &self.shown.draft;
        let made = draft.brought(Way::New).next();
        let shown = match (made, &draft.fresh) {
            (Some(made), _) => Some((&made.name, &made.place)),
            (None, Some(fresh)) => Some((&fresh.name, &fresh.place)),
            (None, None) => None,
        };
        let create = Icon::new(IconName::Create).size(18.);
        let Some((name, place)) = shown else {
            let unnamed = draft.name.trim().is_empty();
            let there = self.model.place();
            let starts = match there.remote {
                true => t.fresh_on(&there.name),
                false => t.choose_fresh.to_owned(),
            };
            let start = self.press(|model| model.start_fresh());
            return El::new().element(
                SetupZone::new().empty(true).child(create).child(
                    Button::new(
                        "start-fresh",
                        if unnamed {
                            t.name_first.to_owned()
                        } else {
                            starts
                        },
                    )
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .disabled(unnamed)
                    .on_click(move |_, window, cx| start(window, cx)),
                ),
            );
        };
        let mut source =
            SetupSource::new("fresh", create, name.clone(), place.clone()).facts(t.fresh);
        if made.is_none() && !draft.creating && !self.model.place().remote {
            source = source.on_change(self.press(|model| model.start_fresh()));
        }
        El::new().element(SetupZone::new().child(source))
    }

    /// The repositories another computer's workspace found on its disk, to pick from: there is no picker there.
    fn there(&self) -> El {
        let t = &words().app.projects.new_project_view;
        let (there, name) = (self.model.there(), &self.model.place().name);
        let now = jiff::Timestamp::now();
        let said = t.on_home(name);
        let none = match there.failed {
            true => t.look_failed(name),
            false => said.none.clone(),
        };
        let picking = self.model.clone();
        let list = RepositoryPick::new("there")
            .props(RepositoryPickProps {
                repositories: there.repositories.map(|all| {
                    all.into_iter()
                        .map(|one| RepositoryChoice {
                            facts: Some(facts_of(one.branch.as_deref(), one.worked, now).into()),
                            id: one.id.into(),
                            name: one.name.into(),
                            place: one.place.into(),
                        })
                        .collect()
                }),
                picked: there.picked.into_iter().map(Into::into).collect(),
                text: RepositoryPickSaid {
                    label: Some(said.label.clone().into()),
                    find: Some(said.find.clone().into()),
                    none: Some(none.into()),
                    searching: None,
                },
            })
            .on_pick(move |id, _, _| picking.pick(id));
        let drawn = El::new().element(list);
        match there.failed {
            true => {
                let again = self.press(|model| model.look_again());
                drawn.element(
                    LinkButton::new("look-again", t.look_again)
                        .on_click(move |_, window, cx| again(window, cx)),
                )
            }
            false => drawn,
        }
    }

    /// The folders chosen, and those being read; or where to choose one.
    fn folders(&self) -> El {
        let t = &words().app.projects.setup_side;
        let draft = &self.shown.draft;
        let choose = self.press(|model| model.choose_folders());
        let folders: Vec<_> = draft.brought(Way::Folder).collect();
        if folders.is_empty() && draft.reading.is_empty() {
            return El::new().element(SetupDrop::new("drop").over(self.over).on_choose(choose));
        }
        let several = folders.len() > 1;
        let each = folders
            .iter()
            .map(|folder| El::new().element(self.folder(folder, several)));
        let reading = draft.reading.iter().map(|reading| {
            El::new().element(
                SetupSource::new(
                    ElementId::from(SharedString::from(format!("reading-{}", reading.key))),
                    Icon::new(IconName::Folder).size(18.),
                    reading.name.clone().unwrap_or_else(|| "…".into()),
                    reading.place.clone().unwrap_or_default(),
                )
                .filling(true),
            )
        });
        let mut list = el(&STYLES, "folders").children(each.chain(reading));
        if !folders.is_empty() {
            list = list.element(
                Button::new("add-folder", t.add)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Plus)
                    .class(&STYLES, "addFolder")
                    .on_click(move |_, window, cx| choose(window, cx)),
            );
        }
        El::new().element(SetupZone::new().child(list))
    }

    /// A folder chosen, with what git it has, or what stops it, and what puts that right.
    fn folder(&self, folder: &DraftFolder, several: bool) -> SetupSource {
        let side = &words().app.projects.setup_side;
        let t = &side.folder;
        let fine = |icon: IconName, said: String| {
            Some((SetupLineTone::Fine, icon, El::new().tag("span").text(said)))
        };
        let line = if let Some(back) = &self.shown.setup.back {
            fine(IconName::Reload, t.back(&back.name))
        } else if let Some(project) = &folder.project {
            let (open, id) = (self.on_open.clone(), project.id.clone());
            Some((
                SetupLineTone::Bad,
                IconName::Folder,
                El::new()
                    .tag("span")
                    .text(format!("{} ", t.project(&project.name)))
                    .inline(
                        LinkButton::new(
                            ElementId::from(SharedString::from(format!("open-{}", folder.path))),
                            t.open(&project.name),
                        )
                        .on_click(move |_, window, cx| open(&id, window, cx)),
                    ),
            ))
        } else {
            match folder.git {
                FolderGit::None if folder.empty => fine(IconName::Branch, t.empty.to_owned()),
                FolderGit::None => fine(IconName::Branch, t.none.to_owned()),
                FolderGit::Unborn => fine(IconName::Branch, t.unborn.to_owned()),
                FolderGit::Ready if !several && folder.remote.is_none() => {
                    t.ready(None).and_then(|said| fine(IconName::Branch, said))
                }
                FolderGit::Ready => None,
            }
        };
        let mut text = project_setup_text();
        text.change = if several { side.leave_out } else { side.change }.to_owned();
        let path = folder.path.clone();
        let source = SetupSource::new(
            ElementId::from(SharedString::from(format!("folder-{}", folder.path))),
            Icon::new(IconName::Folder).size(18.),
            folder.name.clone(),
            folder.place.clone(),
        )
        .text(text)
        .on_change(self.press(move |model| {
            if several {
                model.leave_out(&path);
            } else {
                model.replace(&path);
            }
        }));
        match line {
            Some((tone, icon, said)) => source.line(tone, icon, said),
            None => source,
        }
    }

    /// Where its code lives; none for several folders, and while there is nothing to say.
    fn home(&self) -> Option<SetupSection> {
        let t = &words().app.projects.setup_side;
        let section = SetupSection::new("home", t.code).status(status(self.shown.draft.steps.home));
        match &self.shown.setup.home {
            Home::None => None,
            Home::Fixed { brand, said } => {
                let mark = match brand {
                    Some(brand) => mark(*brand, 14.).into_any_element(),
                    None => Icon::new(IconName::Download).size(14.).into_any_element(),
                };
                Some(
                    section.child(
                        SetupFixed::new(mark).child(El::new().tag("span").text(said.clone())),
                    ),
                )
            }
            Home::Picks(home) => {
                if home.connected.is_empty() && home.away.is_empty() {
                    return None;
                }
                let away = |service: Service| home.away.iter().any(|one| one.service == service);
                Some(match self.walking(away) {
                    Some(walk) => section.child(walk),
                    None => section.child(self.home_picks(home)),
                })
            }
        }
    }

    fn home_picks(&self, home: &HomePicks) -> SetupPicks {
        let t = &words().app.projects.setup_side;
        let mut picks = SetupPicks::new("home-picks", t.code);
        for host in &home.connected {
            let checked = home.chosen.as_ref() == Some(&host.id);
            let id = host.id.clone();
            let pick = SetupPick::new(
                ElementId::from(SharedString::from(format!("home-{}", host.id))),
                checked,
                mark(host.brand, 16.),
                t.new_on(&host.thing, &host.name),
            )
            .on_choose(self.press(move |model| model.on_home(Some(&id))));
            picks = picks.child(if checked {
                pick.child(self.repository_fields(home, &host.name))
            } else {
                pick.note(at_owner(home.owner.as_ref(), &home.name))
            });
        }
        for host in &home.away {
            let service = host.service;
            picks = picks.child(
                SetupConnectRow::new(
                    ElementId::from(SharedString::from(format!(
                        "home-away-{}",
                        service_id(service)
                    ))),
                    service_mark(host.brand),
                    host.name.clone(),
                    t.then_new(&host.thing),
                )
                .on_connect(self.press(move |model| model.connect(service))),
            );
        }
        picks.child(
            SetupPick::new(
                "home-here",
                home.chosen.is_none(),
                Icon::new(IconName::Folder).size(15.),
                t.here(&self.model.place().name),
            )
            .note(t.here_note)
            .on_choose(self.press(|model| model.on_home(None))),
        )
    }

    /// The new repository on the host chosen: its owner, its name and who can see it.
    fn repository_fields(&self, home: &HomePicks, host: &str) -> NewRepositoryFields {
        let t = &words().app.projects.setup_side;
        let (owning, naming, hiding) = (self.model.clone(), self.model.clone(), self.model.clone());
        let fields = NewRepositoryFields::new(
            "home-fields",
            home.owners.as_ref().map(|owners| {
                owners
                    .iter()
                    .map(|one| RepositoryOwner {
                        id: one.id.clone().into(),
                        name: one.name.clone().into(),
                    })
                    .collect()
            }),
            home.owner.as_ref().map(|owner| owner.id.clone().into()),
            home.name.clone(),
            if home.private {
                RepositoryVisibility::Private
            } else {
                RepositoryVisibility::Public
            },
        )
        .on_owner(move |id, _, _| owning.on_owner(id))
        .on_name(move |name, _, _| naming.on_repository_name(name))
        .on_visibility(move |to, _, _| hiding.on_private(to == RepositoryVisibility::Private));
        match &self.shown.draft.home_error {
            Some(error) => fields.error(Some(error.clone().into())),
            None if home.owners_failed => fields
                .error(Some(t.owners_failed(host).into()))
                .fix(t.try_again, self.press(|model| model.retry_owners())),
            None => fields,
        }
    }

    /// Where its issues go.
    fn issues(&self) -> Option<SetupSection> {
        let t = &words().app.projects.setup_side;
        let issues = &self.shown.setup.issues;
        if issues.host.is_none() && issues.trackers.is_empty() && issues.away.is_empty() {
            return None;
        }
        let section =
            SetupSection::new("issues", t.issues).status(status(self.shown.draft.steps.issues));
        let away = |service: Service| issues.away.iter().any(|one| one.service == service);
        if let Some(walk) = self.walking(away) {
            return Some(section.child(walk));
        }
        let mut picks = SetupPicks::new("issues-picks", t.issues);
        if let Some(host) = &issues.host {
            picks = picks.child(
                SetupPick::new(
                    "issues-host",
                    issues.chosen == DraftIssues::Host,
                    mark(host.brand, 16.),
                    host.name,
                )
                .note(t.issues_on(&host.at))
                .on_choose(self.press(|model| model.on_issues(DraftIssues::Host))),
            );
        }
        for tracker in &issues.trackers {
            let checked = matches!(
                &issues.chosen,
                DraftIssues::Tracker { connection_id, .. } if *connection_id == tracker.id
            );
            let id = tracker.id.clone();
            let pick = SetupPick::new(
                ElementId::from(SharedString::from(format!("issues-{}", tracker.id))),
                checked,
                mark(tracker.brand, 16.),
                tracker.name.clone(),
            )
            .on_choose(self.press(move |model| {
                model.on_issues(DraftIssues::Tracker {
                    connection_id: id.clone(),
                    container: None,
                });
            }));
            picks = picks.child(if checked {
                pick.child(self.containers(issues.containers.as_deref(), issues.container.as_ref()))
            } else {
                pick
            });
        }
        if let Some((first, others)) = issues.away.split_first() {
            picks = picks.child(self.connect_tracker(first, others));
        }
        Some(
            section.child(
                picks.child(
                    SetupPick::new(
                        "issues-none",
                        issues.chosen == DraftIssues::None,
                        Icon::new(IconName::Close).size(14.),
                        t.none,
                    )
                    .note(t.none_note)
                    .on_choose(self.press(|model| model.on_issues(DraftIssues::None))),
                ),
            ),
        )
    }

    /// Where on the tracker chosen.
    fn containers(&self, all: Option<&[Named]>, chosen: Option<&Named>) -> Select {
        let t = &words().app.projects.setup_side;
        let option = |value: &str, label: &str| SelectOption {
            value: value.to_owned().into(),
            label: label.to_owned().into(),
            disabled: false,
        };
        let options = match all {
            None => vec![option("", t.reading_teams)],
            Some(all) => all.iter().map(|one| option(&one.id, &one.name)).collect(),
        };
        let model = self.model.clone();
        Select::new(
            "issues-where",
            options,
            Some(chosen.map_or("", |one| &one.id).to_owned().into()),
        )
        .variant(SelectVariant::Filled)
        .label(t.team)
        .width(260.)
        .disabled(all.is_none())
        .on_change(move |id, _, _| model.on_container(&id))
    }

    /// No tracker connected: the first to connect, with a menu of them all.
    fn connect_tracker(&self, first: &Away, others: &[Away]) -> SetupConnectRow {
        let t = &words().app.projects.setup_side;
        let names: Vec<&str> = others.iter().map(|one| one.name.as_str()).collect();
        let mut menu = Menu::new(
            "connect-tracker",
            Button::new("connect-tracker-open", t.connect)
                .size(ButtonSize::Small)
                .trailing_icon(IconName::ChevronD),
            t.connect_tracker,
        );
        for one in std::iter::once(first).chain(others) {
            let (model, service) = (self.model.clone(), one.service);
            menu = menu.child(
                MenuItem::new(one.name.clone())
                    .lead(mark(one.brand, 14.))
                    .on_select(move |_, _, _| model.connect(service)),
            );
        }
        SetupConnectRow::new(
            "issues-away",
            service_mark(first.brand),
            first.name.clone(),
            t.or_others(&names),
        )
        .action(menu)
    }
}
