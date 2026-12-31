//! What stands at the end of the window's bar, on every screen of a workspace (the renderer's `TabsBar`, in
//! `features/tabs/TabsFrame.tsx`): every update under one glyph, how hard the computer works, the
//! plans' gauge, that the computer is offline, a sign-in that is ending, and Althar's settings' gear. The window keeps one for each workspace, and
//! draws its parts in the bar's own end.

use std::cell::Cell;
use std::rc::Rc;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_client::{HERE, Workspace};
use althar_contract::{ErrorCode, Status, WorkspaceWorkers};
use althar_kit_chrome::offline::Offline;
use gpui_kit::{AnyElement, Context, Entity, IntoElement, Subscription, Task};

use crate::features::settings::choices::Choices;
use crate::features::settings::quick_view::{QuickSettings, quick_settings};
use crate::features::tabs::load::LoadModel;
use crate::features::tabs::load_view::load_meter;
use crate::features::updates::model::UpdatesModel;
use crate::features::updates::view::bar_updates;
use crate::features::usage::model::PlanModel;
use crate::features::usage::view::{OnSignIn, plan_bar, sign_in_ending};
use crate::features::workspaces::behind_view::{Updating, updating_of};
use crate::host::Hosted;
use crate::model::State;
use crate::shared::account::signed_out::SignedOut;
use crate::shared::account::view::signed_out_line;
use crate::shared::computers::places::PlacesModel;
use crate::shared::computers::polled::Polled;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::state::Saved;
use crate::views::live::{Live, Redraws, scope};
use crate::views::{Goes, Going};

pub struct BarEnd {
    workspace: Rc<Workspace>,
    updates: Rc<UpdatesModel>,
    load: Rc<LoadModel>,
    preferences: Rc<PreferencesModel>,
    shown: Cell<bool>,
    plan: Rc<PlanModel>,
    quick: QuickSettings,
    /// This computer's Althar, by its runtime; another workspace's says its own release, so the app's is the host's.
    status: Option<Watch<Status>>,
    /// The workspace's workers, read while the workspaces' menu is open, so Manage workers… is there where it has some.
    workers: Polled<WorkspaceWorkers>,
    /// Has it drawn again now, as something hanging from it opens or shuts.
    redraws: Redraws,
    signs_in: OnSignIn,
    /// The person's Althar account, in this computer's own window.
    signed_out: Option<Rc<SignedOut>>,
    /// The update of the workspace, where it's another computer's, heard as it changes.
    behind: Option<(Entity<Updating>, Subscription)>,
    _connecting: Option<Subscription>,
    _telling: Task<()>,
}

impl BarEnd {
    pub fn new(
        live: &Entity<Live>,
        host: Hosted,
        goes: Goes,
        preferences: &Rc<PreferenceStore>,
        saved: Saved,
        cx: &mut Context<BarEnd>,
    ) -> BarEnd {
        let workspace = live.read(cx).workspace().clone();
        let (scope, _telling) = scope(&workspace, cx);
        let told = scope.clone();
        // What hangs open from the bar is the bar's end's alone to draw: opened or shut, the rest of the window stands.
        let alone = scope.clone().apart();
        let me = cx.weak_entity();
        let redraws: Redraws = Rc::new(move |cx| {
            let _ = me.update(cx, |_, cx| cx.notify());
        });
        let signing = goes.clone();
        let signed_out =
            (workspace.id == HERE).then(|| Rc::new(SignedOut::new(workspace.clone(), &scope)));
        // Another computer's workspace says its release as it connects, and another one once it is updated.
        let _connecting = (workspace.id != HERE).then(|| {
            // It may have connected before its bar was drawn.
            let me = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = me.update(cx, |this, cx| this.look_behind(cx));
            });
            cx.observe(live, |this: &mut BarEnd, _, cx| this.look_behind(cx))
        });
        BarEnd {
            workers: Polled::new(workspace.clone(), keys::workers, &scope),
            updates: Rc::new(UpdatesModel::new(
                workspace.clone(),
                host.clone(),
                saved,
                &scope,
            )),
            load: Rc::new(LoadModel::new(workspace.clone(), &scope)),
            preferences: Rc::new(PreferencesModel::new(preferences, &scope)),
            shown: Cell::new(false),
            plan: Rc::new(PlanModel::new(workspace.clone(), &scope)),
            status: (workspace.id == HERE).then(|| {
                workspace
                    .reads()
                    .watch(&keys::status(), true, move || told.changed())
            }),
            quick: QuickSettings {
                left: Default::default(),
                open: State::new(false, &alone),
                redraws: redraws.clone(),
                preferences: PreferencesModel::new(preferences, &scope),
                choices: Rc::new(Choices::new(workspace.clone(), &scope)),
                places: Rc::new(PlacesModel::new(workspace.clone(), &alone)),
                host,
                goes,
            },
            redraws,
            signs_in: Rc::new(move |agent, account, _, cx| {
                signing.tell(
                    Going::SignIn {
                        agent: agent.to_owned(),
                        account: account.map(str::to_owned),
                    },
                    cx,
                );
            }),
            signed_out,
            behind: None,
            _connecting,
            workspace,
            _telling,
        }
    }

    /// The workspace's connection moved: back, another computer's says the release it runs now.
    pub fn connected_again(&mut self, cx: &mut Context<BarEnd>) {
        if self.workspace.id != HERE {
            self.look_behind(cx);
            cx.notify();
        }
    }

    /// Whether the workspace, another computer's, is behind the newest release: its update is offered in the bar.
    fn look_behind(&mut self, cx: &mut Context<BarEnd>) {
        let Some(updating) = updating_of(&self.workspace, cx) else {
            return;
        };
        if (self.behind.as_ref()).is_none_or(|(known, _)| *known != updating) {
            let hearing = cx.observe(&updating, |this, _, cx| {
                this.look_behind(cx);
                cx.notify();
            });
            self.behind = Some((updating.clone(), hearing));
        }
        let now = updating.read(cx);
        if let Some(release) = &now.release {
            self.updates.look_home(&now.model, release);
        }
    }

    /// The window is on its workspace, or no longer is: what is open in it closes then, as the bar it hangs from goes.
    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.plan.set_shown(shown);
        self.updates.set_shown(shown, &self.workspace);
        if let Some(status) = &self.status {
            status.set_shown(shown);
        }
        if !shown {
            self.load.set_shown(false);
            self.plan.set_open(false, althar_words::clock::now());
            self.quick.open.update_if(std::mem::take);
            self.workers.set_shown(false);
        }
    }

    /// The versions of the API apart, where this computer's runtime refused the window for speaking another: the window's,
    /// where it was told one, and the runtime's.
    pub fn versions_apart(&self) -> Option<(Option<i64>, i64)> {
        let failed = self.status.as_ref()?.failed()?;
        match failed.error().code.as_ref()? {
            ErrorCode::ApiVersionMismatch(code) => {
                Some((code.client_version, code.runtime_version))
            }
            _ => None,
        }
    }

    /// The plans' peek, opened, or closed where it is open.
    pub fn toggle_usage(&self, cx: &mut Context<BarEnd>) {
        let now = althar_words::clock::now();
        self.plan.set_open(!self.plan.open(now), now);
        cx.notify();
    }

    pub fn open_usage(&self, cx: &mut Context<BarEnd>) {
        self.plan.set_open(true, althar_words::clock::now());
        cx.notify();
    }

    /// The load meter's peek, opened from what else says how this computer's agents stand.
    pub fn open_load(&self, cx: &mut Context<BarEnd>) {
        self.load.open.update(|open| *open = true);
        cx.notify();
    }

    /// The quick settings, opened, or closed where they are open.
    pub fn toggle_quick(&self, cx: &mut Context<BarEnd>) {
        self.quick.left.set(false);
        self.quick.open.update(|open| *open = !*open);
        cx.notify();
    }

    pub fn close_quick(&self, cx: &mut Context<BarEnd>) {
        self.quick.open.update_if(std::mem::take);
        cx.notify();
    }

    /// The workspaces' menu opened, or closed: its workers are read while it is open.
    pub fn menu_opened(&self, open: bool) {
        self.workers.set_shown(open);
    }

    /// Whether the workspace has workers to manage, while its menu is open.
    pub fn has_workers(&self) -> bool {
        (self.workers.data()).is_some_and(|workers| !workers.workers.is_empty())
    }

    /// Its parts, in the bar's order; `projects`, whether the workspace has any, or one being made in its tab: how its
    /// computer stands is read and said only once it has.
    pub fn parts(&self, projects: bool) -> Vec<AnyElement> {
        let now = althar_words::clock::now();
        // Read only while the panel shows them.
        self.quick.places.set_shown(*self.quick.open.get());
        let version = match &self.status {
            Some(status) => status.data().map(|status| status.app_version.clone()),
            None => self.quick.host.app_version(),
        };
        let updates = bar_updates(&self.updates, &self.quick.goes);
        let mut parts: Vec<_> = (updates.into_iter())
            .map(IntoElement::into_any_element)
            .collect();
        // Turned off, nothing is read for it.
        let on = projects && self.shown.get() && self.preferences.now().show_load;
        self.load.set_shown(on);
        let meter = load_meter(
            &self.load,
            &self.preferences,
            &self.workspace,
            &self.quick.goes,
            now,
            &self.redraws,
        );
        // What was read stays kept for when there is one again.
        parts.extend(
            meter
                .filter(|_| projects)
                .map(IntoElement::into_any_element),
        );
        parts.extend(
            plan_bar(&self.plan, now, &self.signs_in, &self.redraws)
                .map(IntoElement::into_any_element),
        );
        // Heard with the update's changes, which the window's updates listen for.
        let offline = !self.quick.host.online();
        parts.extend(offline.then(|| Offline::new("offline").into_any_element()));
        parts.extend(
            sign_in_ending(&self.plan, now, &self.signs_in).map(IntoElement::into_any_element),
        );
        if let Some(signed_out) = &self.signed_out {
            // Read only while accounts are on and the window is here.
            signed_out.set_shown(self.shown.get() && self.quick.host.accounts());
            let line = signed_out_line(signed_out, &self.quick.goes);
            parts.extend(line.map(IntoElement::into_any_element));
        }
        parts.push(quick_settings(&self.quick, version).into_any_element());
        parts
    }
}
