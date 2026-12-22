//! The links that open Althar on a project with a task drafted, as the window follows them and says why it doesn't
//! (the renderer's `LinkDrafts.tsx`, its rules in `features/tabs/link_drafts.rs`).

use althar_client::HERE;
use althar_contract::{FindProjectsPayload, calls};
use althar_kit::foundations::ProjectInk;
use althar_kit_chrome::link_refused::{LinkProject, LinkRefusal, LinkRefused};
use gpui_kit::{App, Context, IntoElement};

use super::WindowView;
use crate::features::tabs::link_drafts::{Drafted, Following, Refusal, Unread, draft_in};
use crate::model::Scope;
use crate::navigation::place::ProjectSearch;
use crate::navigation::{At, Place};
use crate::shared::composer::drafts::Drafts;
use crate::shared::thread::kit as thread_kit;

impl WindowView {
    /// A link that couldn't be read, said over the window.
    pub fn link_unread(&mut self, why: Unread, cx: &mut Context<WindowView>) {
        self.links.refused(why);
        cx.notify();
    }

    /// Follows a link: its project is found by this computer's workspace, and its task drafted there.
    pub fn follow_link(&mut self, drafted: Drafted, cx: &mut Context<WindowView>) {
        if !self.lives.contains_key(HERE) {
            return self.links.wait(drafted);
        }
        let link = self.links.follow(drafted);
        self.look_for(link, cx);
    }

    fn look_for(&mut self, link: Following, cx: &mut Context<WindowView>) {
        let Some((live, _)) = self.lives.get(HERE) else {
            return;
        };
        let finding = live
            .read(cx)
            .workspace()
            .calls()
            .call::<calls::FindProjects>(FindProjectsPayload {
                named: link.drafted.project.clone(),
                extra: Default::default(),
            });
        cx.spawn(async move |this, cx| {
            let found = finding.await.map_err(|failed| failed.words());
            let _ = this.update(cx, |this, cx| {
                let text = link.drafted.text.clone();
                if let Some(project) = this.links.found(link, found) {
                    this.draft_link(&project, &text, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Its words under the project's composer's, the project open on its coordinator's own conversation, over any aside.
    fn draft_link(&mut self, project: &str, text: &str, cx: &mut Context<WindowView>) {
        let place = Place {
            workspace: HERE.to_owned(),
            at: At::Project {
                project_id: project.to_owned(),
                search: ProjectSearch {
                    room: Some("talk".into()),
                    ..ProjectSearch::default()
                },
            },
        };
        let Some((live, _)) = self.lives.get(HERE) else {
            return;
        };
        let live = live.clone();
        let scope = Scope::new(live.read(cx).workspace().runtime().clone(), || {});
        draft_in(&Drafts::of(&self.saved, &scope), project, text);
        self.coordinators_of(&place, &live, cx)
            .open_coordinator(project);
        self.go(place, cx);
    }

    /// Why the last link wasn't followed, over the window, with the way on where there is one.
    pub(super) fn link_refused(
        &self,
        cx: &Context<WindowView>,
    ) -> Option<impl IntoElement + use<>> {
        let shown = self.links.shown()?;
        let project = shown
            .link
            .as_ref()
            .map(|link| link.drafted.project.clone())
            .unwrap_or_default();
        let refusal = match &shown.refusal {
            Refusal::Unread(Unread::NoProject) => LinkRefusal::NoProject,
            Refusal::Unread(Unread::TooLong { most }) => {
                LinkRefusal::TooLong { most: *most as f64 }
            }
            Refusal::Unread(Unread::Command) => LinkRefusal::Command,
            Refusal::Unknown => LinkRefusal::Unknown {
                project: project.into(),
            },
            Refusal::Several(ids) => {
                let known = self.projects_of(HERE, cx).unwrap_or_default();
                let named = ids.iter().filter_map(|id| {
                    let one = known.iter().find(|one| one.id == *id)?;
                    Some(LinkProject {
                        id: id.clone().into(),
                        name: one.name.clone().into(),
                        seed: id.clone().into(),
                        ink: thread_kit::named(one.ink.as_str()).unwrap_or(ProjectInk::Clay),
                    })
                });
                LinkRefusal::Several {
                    project: project.into(),
                    projects: named.collect(),
                }
            }
            Refusal::Failed { why, looking } => LinkRefusal::Failed {
                why: why.clone().into(),
                looking: *looking,
            },
        };
        let me = cx.entity().downgrade();
        let does = |then: fn(&mut WindowView, &mut Context<WindowView>)| {
            let me = me.clone();
            move |cx: &mut App| {
                let _ = me.update(cx, |this, cx| {
                    then(this, cx);
                    cx.notify();
                });
            }
        };
        let close = does(|this, _| this.links.close());
        let new = does(|this, cx| {
            this.links.close();
            this.go(Place::on(HERE, At::New), cx);
        });
        let again = does(|this, cx| {
            if let Some(link) = this.links.try_again() {
                this.look_for(link, cx);
            }
        });
        Some(
            LinkRefused::new("link-refused", refusal)
                .on_close(move |_, cx| close(cx))
                .on_new_project(move |_, cx| new(cx))
                .on_try_again(move |_, cx| again(cx))
                .on_project(move |project, _, cx| {
                    let _ = me.update(cx, |this, cx| {
                        if let Some(drafted) = this.links.picked() {
                            this.draft_link(project, &drafted.text, cx);
                        }
                        cx.notify();
                    });
                }),
        )
    }
}
