//! A repository's own page (the renderer's `RepositoryPage.tsx`), opened from its module on the map in place of Code and
//! issues: where it is here, where its work goes and, for a fork, the repository it forks and where its pull requests
//! open; the branch its new tasks work toward; and, never for the last, leaving it out. One whose work stays here is put
//! on a code host from here, through the form a finished task's card uses. Each change is kept at once, and one that
//! didn't hold says why where it was made.

use std::rc::Rc;

use althar_contract::{
    ChangeTarget, ConnectionList, ProjectRepository, ProjectRepositoryFork, RepositoryHost,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{BrandMark, HostReach, IconName};
use althar_kit::primitives::{
    Align, BranchSelect, BranchSelectProps, BranchVariant, Button, ButtonSize, ButtonVariant,
    HeadingLevel, Menu, MenuItem, Problem, ProblemSize, Select, SelectOption, SelectVariant,
};
use althar_kit_setup::{SettingDrill, SettingList, SettingRow};
use althar_words::words;
use gpui_kit::{AnyElement, App, IntoElement as _, SharedString, Window};

use super::entries::{opening_of_host, reach_of};
use super::model::RepositoriesModel;
use super::view::OnConnect;
use crate::features::connections::dialog_view::Opening;
use crate::features::connections::view::Connecting;
use crate::features::connections::ways::service_named;
use crate::host::Hosted;
use crate::shared::cards::put_on_host::{PutOnHost, host_choices};
use crate::shared::cards::put_on_host_view::put_on_host;
use crate::shared::repositories::work_toward::WorkToward;
use crate::shared::words::{product_brand, short_folder};
use crate::views::brands::service_mark;

static STYLES: Module = Module::new("renderer/features/repositories/RepositoryPage.module.css");

/// A path as code, flat.
fn path(words: impl Into<SharedString>) -> El {
    el(&STYLES, "path").tag("code").text(words)
}

/// The page, and what its presses reach.
pub struct RepositoryPage<'a> {
    pub repository: &'a ProjectRepository,
    pub model: &'a RepositoriesModel,
    /// The branch new tasks work toward, as the person changes it.
    pub toward: &'a Rc<WorkToward>,
    pub list: Option<&'a ConnectionList>,
    pub host: &'a Hosted,
    /// Where its folder is, by name: this computer, or the other the window's workspace is on.
    pub place: &'a str,
    /// Whether this window may put it on a host.
    pub publishes: bool,
    /// The form that puts it on a host, once one is chosen.
    pub putting: Option<Rc<PutOnHost>>,
    /// Puts it on a connected host, by its connection.
    pub on_put: Rc<dyn Fn(&str)>,
    pub on_connect: OnConnect,
    pub on_back: Rc<dyn Fn()>,
}

/// A row that only says something.
fn fact(id: &'static str, title: impl Into<SharedString>) -> SettingRow {
    SettingRow::new(id, title, |_, _, _| El::new().into_any_element())
}

impl RepositoryPage<'_> {
    pub fn draw(&self) -> AnyElement {
        let t = words().app.connections.repository_page;
        let place = self.place;
        let one = self.repository;
        let here = match &one.path {
            None => fact("here", t.not_here(place)),
            Some(at) => fact("here", t.here(place)).note(path(short_folder(at))),
        };
        let mut rows = SettingList::new().rows(here).rows(self.goes_to());
        if let (Some(host), Some(fork)) = (&one.host, &one.fork) {
            rows = rows.rows(self.forks(fork)).rows(self.target(host, fork));
        }
        rows = rows.rows(self.works_toward());
        let mut body = El::new().style("display", "grid").style("gap", "14px");
        if let Some(error) = self.model.error() {
            body = body.element(Problem::new("repository-error", error));
        }
        body = body.element(rows);
        let last = self.model.repositories().is_none_or(|all| all.len() <= 1);
        if !last {
            body = body.child(self.leave());
        }
        let back = self.on_back.clone();
        SettingDrill::new(
            "repository-page",
            one.name.clone(),
            words().app.settings.project_sections.code,
            body,
        )
        .heading_level(HeadingLevel::H3)
        .takes_focus()
        .on_back(move |_, _| back())
        .into_any_element()
    }

    /// Where its work goes, with the ways to its host, or to put it on one.
    fn goes_to(&self) -> SettingRow {
        let t = words().app.connections.repository_page;
        let one = self.repository;
        let reach = one.host.as_ref().map(reach_of);
        // A fork's branches go to the repository it forks where the person said so and its host hasn't since said they
        // can't.
        let upstream = one
            .fork
            .as_ref()
            .filter(|fork| {
                fork.target == ChangeTarget::UpstreamBranch && fork.can_push != Some(false)
            })
            .map(|fork| fork.upstream.clone());
        let ways = match &one.host {
            Some(host) => self.host_ways(host),
            None if self.publishes => self.put_on().into_any_element(),
            None => El::new().into_any_element(),
        };
        let mut row = SettingRow::new("goes-to", t.goes_to, move |_, _, _| ways);
        row = match &one.host {
            None => row.note(t.stays(self.place)),
            Some(host) => {
                let mut remote = el(&STYLES, "remote").tag("span");
                if let Some(product) = host.product {
                    remote = remote
                        .glyph(BrandMark::new(service_mark(product_brand(product))).size(13.));
                }
                row.note(
                    remote
                        .child(path(upstream.unwrap_or_else(|| host.path.clone())))
                        .into_any_element(),
                )
            }
        };
        row = match reach {
            Some(HostReach::NotConnected) => row.more(t.what.not_connected),
            Some(HostReach::SignInAgain) => row.more(t.what.sign_in_again),
            Some(HostReach::Unknown) => row.more(t.what.unknown),
            _ => row,
        };
        match &self.putting {
            Some(putting) if one.host.is_none() => row.under(put_on_host("put-on-host", putting)),
            _ => row,
        }
    }

    /// The ways to its host: connected, or signed in to again; and its page there.
    fn host_ways(&self, host: &RepositoryHost) -> AnyElement {
        let t = words().app.connections.repository_page;
        let mut ways = El::new()
            .style("display", "flex")
            .style("align-items", "center")
            .style("gap", "8px");
        let again = match reach_of(host) {
            HostReach::NotConnected => Some(false),
            HostReach::SignInAgain => Some(true),
            _ => None,
        };
        if let Some(again) = again {
            let opening = opening_of_host(self.list, Some(host));
            let connect = self.on_connect.clone();
            ways = ways.element(
                Button::new(
                    "repository-connect",
                    if again {
                        t.sign_in_again(&host.name)
                    } else {
                        t.connect(&host.name)
                    },
                )
                .size(ButtonSize::Small)
                .variant(if again {
                    ButtonVariant::Signal
                } else {
                    ButtonVariant::Default
                })
                .on_click(move |_, window, cx| connect(opening.clone(), window, cx)),
            );
        }
        if let Some(url) = host.url.clone() {
            let system = self.host.clone();
            ways = ways.element(
                Button::new("repository-open", t.open(&host.name))
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::External)
                    .on_click(move |_, _, _| system.open_page(&url)),
            );
        }
        ways.into_any_element()
    }

    /// The hosts it can be put on: one not connected yet connects first, over the page; then it's offered as the others.
    fn put_on(&self) -> Menu {
        let t = words().app.connections.repository_page;
        let mut menu = Menu::new(
            "push-to",
            Button::new("push-to-open", t.push_to)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .trailing_icon(IconName::ChevronD),
            t.put_on(&self.repository.name),
        )
        .align(Align::End);
        for one in host_choices(self.list).hosts {
            let words = if one.connected {
                t.new_on(one.thing, &one.name)
            } else {
                t.connect_for(&one.name)
            };
            let (put, connect) = (self.on_put.clone(), self.on_connect.clone());
            menu = gpui_kit::ParentElement::child(
                menu,
                MenuItem::new(words)
                    .lead(BrandMark::new(service_mark(one.brand)).size(14.))
                    .on_select(move |_, window: &mut Window, cx: &mut App| {
                        if one.connected {
                            put(&one.id);
                        } else if let Some(service) = service_named(&one.id) {
                            connect(
                                Opening::One(Connecting {
                                    service,
                                    again: None,
                                    server: false,
                                }),
                                window,
                                cx,
                            );
                        }
                    }),
            );
        }
        menu
    }

    /// The repository it forks, by the remote its clone has for it, or the way to add one.
    fn forks(&self, fork: &ProjectRepositoryFork) -> SettingRow {
        let t = words().app.connections.repository_page;
        let Some(remote) = &fork.remote else {
            let (model, id) = (self.model.clone(), self.repository.id.clone());
            return SettingRow::new("forks", t.forks, move |_, _, _| {
                Button::new("add-remote", t.add_remote)
                    .size(ButtonSize::Small)
                    .on_click(move |_, _, _| model.add_parent_remote(&id))
                    .into_any_element()
            })
            .note(t.no_remote);
        };
        let mut said = El::new().tag("span").child(path(fork.upstream.clone()));
        if remote != "upstream" {
            said = said.text(format!(" · {}", t.called_as(remote)));
        }
        fact("forks", t.forks).note(said)
    }

    /// Where its pull requests open.
    fn target(&self, host: &RepositoryHost, fork: &ProjectRepositoryFork) -> SettingRow {
        let t = words().app.connections.repository_page;
        let option = |target: ChangeTarget, label: String| SelectOption {
            value: target.as_str().into(),
            label: label.into(),
            disabled: false,
        };
        let mut options = vec![
            option(ChangeTarget::Upstream, fork.upstream.clone()),
            option(ChangeTarget::Fork, host.path.clone()),
        ];
        // Offered where its host says the person can push there; chosen before and no longer so, it shows what was chosen.
        if fork.can_push == Some(true) || fork.target == ChangeTarget::UpstreamBranch {
            options.push(option(
                ChangeTarget::UpstreamBranch,
                t.upstream_branches(&fork.upstream),
            ));
        }
        let (model, id) = (self.model.clone(), self.repository.id.clone());
        let (label, value) = (t.target_label(&self.repository.name), fork.target);
        let row = SettingRow::new("target", t.target, move |_, _, _| {
            Select::new("target-choice", options, Some(value.as_str().into()))
                .label(label)
                .variant(SelectVariant::Quiet)
                .on_change(move |value, _, _| {
                    let target = ChangeTarget::ALL
                        .iter()
                        .find(|one| one.as_str() == value.as_ref());
                    if let Some(target) = target {
                        model.set_target(&id, *target);
                    }
                })
                .into_any_element()
        });
        if fork.can_push == Some(false) {
            row.note(t.no_push(&fork.upstream))
        } else {
            row
        }
    }

    /// The branch its new tasks start from, and open their pull requests into.
    fn works_toward(&self) -> SettingRow {
        let t = words().app.connections.repository_page;
        let one = self.repository;
        let default = one
            .default_branch
            .clone()
            .unwrap_or_else(|| "main".to_owned());
        let value = self
            .toward
            .shown(&one.id, one.work_toward.as_deref())
            .unwrap_or_else(|| default.clone());
        let branches = one
            .branches
            .clone()
            .unwrap_or_else(|| vec![default.clone()]);
        let (changing, creating) = (self.toward.clone(), self.toward.clone());
        let (id, made) = (one.id.clone(), one.id.clone());
        let label = t.toward_label(&one.name);
        let select = BranchSelect::new(
            "toward-choice",
            BranchSelectProps {
                label: label.into(),
                value: value.into(),
                branches: branches.into_iter().map(Into::into).collect(),
                default_branch: Some(default.clone().into()),
                variant: BranchVariant::Quiet,
                note: Some(t.toward_note.into()),
                ..BranchSelectProps::default()
            },
        )
        .on_change(move |next, _, _| {
            changing.change(&id, Some(next.as_ref()).filter(|next| *next != default));
        })
        .on_create(move |name, _, _| creating.create(&made, name.as_ref()));
        let row = SettingRow::new("toward", t.toward, move |_, _, _| select.into_any_element())
            .more(t.toward_note);
        match self
            .toward
            .failed()
            .filter(|failed| failed.repository_id == one.id)
        {
            Some(failed) => {
                row.under(Problem::new("toward-failed", failed.message).size(ProblemSize::Small))
            }
            None => row,
        }
    }

    /// Leaving it out of the project, a quiet word in red under its rows.
    fn leave(&self) -> El {
        let t = words().app.connections.repository_page;
        let one = self.repository;
        let (model, id, back) = (self.model.clone(), one.id.clone(), self.on_back.clone());
        let leave = el(&STYLES, "leave").element(
            Button::new("leave-out", t.leave_out(&one.name))
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .class(&STYLES, "leaveButton")
                .on_click(move |_, _, _| {
                    model.leave_out(&id);
                    back();
                }),
        );
        if one.tasks.0 > 0. {
            leave.child(el(&STYLES, "keeps").tag("span").text(t.keeps(one.tasks.0)))
        } else {
            leave
        }
    }
}
