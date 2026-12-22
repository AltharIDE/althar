//! What stands at the end of the window's bar, on every screen of a workspace (the renderer's `TabsBar`, in
//! `features/tabs/TabsFrame.tsx`): every update under one glyph, the plans' gauge, a sign-in that is ending, and Althar's settings' gear. The window
//! keeps one for each workspace, and draws its parts in the bar's own end.

use std::rc::Rc;

use althar_client::reads::cache::Watch;
use althar_client::reads::keys;
use althar_client::{HERE, Workspace};
use althar_contract::{Status, WorkspaceWorkers};
use gpui_kit::{AnyElement, Context, Entity, IntoElement, Task};
use jiff::Timestamp;

use crate::features::settings::choices::Choices;
use crate::features::settings::quick_view::{QuickSettings, quick_settings};
use crate::features::updates::model::UpdatesModel;
use crate::features::updates::view::bar_updates;
use crate::features::usage::model::PlanModel;
use crate::features::usage::view::{OnSignIn, plan_bar, sign_in_ending};
use crate::host::Hosted;
use crate::model::State;
use crate::shared::computers::places::PlacesModel;
use crate::shared::computers::polled::Polled;
use crate::shared::window::preferences::{PreferenceStore, PreferencesModel};
use crate::state::Saved;
use crate::views::live::{Live, scope};
use crate::views::{Goes, Going};

pub struct BarEnd {
    workspace: Rc<Workspace>,
    updates: Rc<UpdatesModel>,
    plan: Rc<PlanModel>,
    quick: QuickSettings,
    /// This computer's Althar, by its runtime; another workspace's says its own release, so the app's is the host's.
    status: Option<Watch<Status>>,
    /// The workspace's workers, read while the workspaces' menu is open, so Manage workers… is there where it has some.
    workers: Polled<WorkspaceWorkers>,
    signs_in: OnSignIn,
    /// The workspaces' menu: open, and what it says went wrong.
    menu: State<(bool, Option<String>)>,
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
        let signing = goes.clone();
        BarEnd {
            menu: State::new((false, None), &scope),
            workers: Polled::new(workspace.clone(), keys::workers, &scope),
            updates: Rc::new(UpdatesModel::new(
                workspace.clone(),
                host.clone(),
                saved,
                &scope,
            )),
            plan: Rc::new(PlanModel::new(workspace.clone(), &scope)),
            status: (workspace.id == HERE).then(|| {
                workspace
                    .reads()
                    .watch(&keys::status(), true, move || told.changed())
            }),
            quick: QuickSettings {
                open: State::new(false, &scope),
                preferences: PreferencesModel::new(preferences, &scope),
                choices: Rc::new(Choices::new(workspace.clone(), &scope)),
                places: Rc::new(PlacesModel::new(workspace.clone(), &scope)),
                host,
                goes,
            },
            signs_in: Rc::new(move |agent, account, _, cx| {
                signing.tell(
                    Going::SignIn {
                        agent: agent.to_owned(),
                        account: account.map(str::to_owned),
                    },
                    cx,
                );
            }),
            workspace,
            _telling,
        }
    }

    /// The window is on its workspace, or no longer is: what is open in it closes then, as the bar it hangs from goes.
    pub fn set_shown(&self, shown: bool) {
        self.plan.set_shown(shown);
        self.updates.set_shown(shown, &self.workspace);
        if let Some(status) = &self.status {
            status.set_shown(shown);
        }
        if !shown {
            self.plan.set_open(false, Timestamp::now());
            self.quick.open.update_if(std::mem::take);
            self.workers.set_shown(false);
            self.menu.update_if(|menu| std::mem::take(&mut menu.0));
        }
    }

    /// The plans' peek, opened, or closed where it is open.
    pub fn toggle_usage(&self) {
        let now = Timestamp::now();
        self.plan.set_open(!self.plan.open(now), now);
    }

    pub fn open_usage(&self) {
        self.plan.set_open(true, Timestamp::now());
    }

    /// The quick settings, opened, or closed where they are open.
    pub fn toggle_quick(&self) {
        self.quick.open.update(|open| *open = !*open);
    }

    pub fn close_quick(&self) {
        self.quick.open.update_if(std::mem::take);
    }

    /// The workspaces' menu opened, or closed.
    pub fn menu_opened(&self, open: bool) {
        self.workers.set_shown(open);
        self.menu.set((open, None));
    }

    /// Whether the menu is open, and why the window couldn't go to a workspace from it.
    pub fn menu(&self) -> (bool, Option<String>) {
        self.menu.cloned()
    }

    /// Hears why the window couldn't go to a workspace: said in the menu, opened again.
    pub fn on_menu_problem(&self) -> Rc<dyn Fn(String)> {
        let menu = self.menu.clone();
        Rc::new(move |why| menu.set((true, Some(why))))
    }

    /// Whether the workspace has workers to manage, while its menu is open.
    pub fn has_workers(&self) -> bool {
        (self.workers.data()).is_some_and(|workers| !workers.workers.is_empty())
    }

    /// Its parts, in the bar's order.
    pub fn parts(&self) -> Vec<AnyElement> {
        let now = Timestamp::now();
        // Read only while the panel shows them.
        self.quick.places.set_shown(*self.quick.open.get());
        let version = match &self.status {
            Some(status) => status.data().map(|status| status.app_version.clone()),
            None => self.quick.host.app_version(),
        };
        let mut parts = vec![bar_updates(&self.updates, &self.quick.goes).into_any_element()];
        parts.extend(plan_bar(&self.plan, now, &self.signs_in).map(IntoElement::into_any_element));
        parts.extend(
            sign_in_ending(&self.plan, now, &self.signs_in).map(IntoElement::into_any_element),
        );
        parts.push(quick_settings(&self.quick, version).into_any_element());
        parts
    }
}
