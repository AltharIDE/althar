//! Settings' Agents (`features/settings/agents/AgentsSection.tsx`, `AgentsToInstall.tsx`, `ModelsView.tsx` and
//! `features/accounts/AgentAccounts.tsx`): every agent on the home, a module each: how its accounts stand, how many of its
//! models are on, and whether Althar uses it at all, as a switch at its end. Pressed, it opens in place of the page: its
//! accounts, where it is signed in, and its models. Those Althar runs that aren't there are under More agents, to install,
//! and open to their download, with the catalog of those the person connects themselves (`AgentCatalogSection.tsx`).

use std::rc::Rc;

use althar_contract::{
    AccountStatus, AccountStatusPaidBy, AccountStatusProviderPays, AgentStatus, AgentTools, SignIn,
    calls,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{BrandMark, Icon, IconName};
use althar_kit::primitives::{Button, ButtonSize, ButtonVariant, Problem, Switch};
use althar_kit_setup::{
    AccountEnds, AccountEntry, AccountPlace, AccountProvider, AccountState, Accounts,
    AccountsSignIn, AgentCatalog, AgentCatalogProps, AgentInstall, AgentInstallProps,
    AgentInstallState, ModelSwitches, OwnSetup, OwnSetupPart, Paid, PinnedDownload, Removed, Said,
    SettingDrill, SettingGroup, SettingItem, SettingItems, SettingNote, SwitchedModel,
};
use althar_words::words;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement, SharedString, Window};
use jiff::Timestamp;

use super::agent_catalog::AgentCatalogModel;
use super::agent_tools::AgentToolsModel;
use super::choices::alike;
use super::tools_view::synced_as;
use crate::data::models::Models;
use crate::features::accounts::removal::{AccountRemoval, Removing};
use crate::features::accounts::sign_in::AccountSignIn;
use crate::features::accounts::view::agent_sign_in;
use crate::features::start::model::{MoveTo, StartModel};
use crate::host::Hosted;
use crate::model::State;
use crate::shared::models::agents::{agent_line_of, brand_of, pinned_of};
use crate::shared::models::named::{is_agent_default, known_model_name};
use crate::shared::words::{clock, short_folder};
use crate::views::brands::model_mark;

static STYLES: Module = Module::new("renderer/features/settings/agents/AgentsSection.module.css");
static START: Module = Module::new("renderer/features/start/Start.module.css");

/// What the agents' section is drawn from.
pub struct Agents<'a> {
    pub start: &'a Rc<StartModel>,
    pub accounts: &'a Rc<AccountSignIn>,
    pub removal: &'a Rc<AccountRemoval>,
    pub models: &'a Models,
    /// The switch of a whole agent the runtime didn't take: whose, and whether it was being turned off.
    pub not_turned: &'a State<Option<(String, bool)>>,
    pub host: &'a Hosted,
    /// Where they are: this computer, or the workspace, by name.
    pub place: String,
    /// What of the person's own setup an agent didn't load, where the workspace reads their agents' tools.
    pub setup: Option<Rc<AgentToolsModel>>,
    /// The agents the person connects themselves, where the workspace shows them to this window.
    pub catalog: Option<&'a Rc<AgentCatalogModel>>,
    /// The agent open in place of the page.
    pub opened: Option<String>,
    pub on_open: Rc<dyn Fn(Option<String>)>,
}

/// It is on the home, or needs nothing there: Copilot reached directly is signed in from here alone.
fn present(agent: &AgentStatus) -> bool {
    agent.installed || agent.id == "copilot-direct"
}

fn mark_of(agent: &AgentStatus) -> AnyElement {
    match brand_of(&agent.id) {
        Some(brand) => BrandMark::new(model_mark(brand))
            .size(16.)
            .into_any_element(),
        None => Icon::new(IconName::Plug).size(15.).into_any_element(),
    }
}

fn signed_out(agent: &AgentStatus) -> Vec<&AccountStatus> {
    agent
        .accounts
        .iter()
        .filter(|account| account.sign_in == SignIn::SignedOut)
        .collect()
}

/// An account, as a line of the kit's list of an agent's accounts.
fn account_entry(account: &AccountStatus, signed_out: bool, now: Timestamp) -> AccountEntry {
    let paid = match account.paid_by {
        AccountStatusPaidBy::Plan => Some(Paid::Plan),
        AccountStatusPaidBy::Key => Some(Paid::Key),
        _ => None,
    };
    // Those paid a way Althar knows, and any that refused work lately, as the button that signs it in.
    let providers: Vec<AccountProvider> = account
        .providers
        .iter()
        .flatten()
        .filter(|one| one.refused_at.is_some() || one.pays.is_some())
        .map(|one| AccountProvider {
            name: one.name.clone().into(),
            paid: one.pays.as_ref().map(|pays| match pays {
                AccountStatusProviderPays::Plan => Paid::Plan,
                _ => Paid::Key,
            }),
            refused: one.refused_at.is_some(),
        })
        .collect();
    // When its sign-in ends, only once it ends soon: none once it has, as its row then says it is signed out.
    let ends = account
        .ends_at
        .as_ref()
        .filter(|_| account.ends_soon == Some(true))
        .filter(|at| at.parse::<Timestamp>().is_ok_and(|at| at > now))
        .map(|at| AccountEnds {
            at: clock(at, now).into(),
        });
    AccountEntry {
        id: account.id.clone().into(),
        name: account.name.clone().into(),
        unsent: None,
        place: match (&account.home, &account.adopted_from) {
            (None, _) => AccountPlace::Usual,
            (Some(_), None) => AccountPlace::Own,
            (Some(home), Some(from)) => AccountPlace::Adopted {
                folder: short_folder(home).into(),
                from: Some(from.clone().into()),
            },
        },
        state: match &account.out_until {
            Some(until) => AccountState::Out {
                back: clock(until, now).into(),
            },
            None if signed_out => AccountState::SignedOut,
            None => AccountState::Ready { paid },
        },
        who: None,
        plan: None,
        ends,
        providers: (!providers.is_empty()).then_some(providers),
    }
}

impl Agents<'_> {
    fn offers<C: althar_contract::Call>(&self) -> bool {
        self.start.workspace().calls().can_call(C::RULES.tag)
    }

    fn is_off(&self, agent: &AgentStatus) -> bool {
        self.models.agents_off().contains(&agent.id)
    }

    /// Turns an agent on or off; a switch the runtime doesn't take goes back, and says so.
    fn turning(&self, agent: &AgentStatus) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let (models, id) = (self.models.clone(), agent.id.clone());
        let not_turned = self.not_turned.clone();
        move |on, _, _| {
            not_turned.set(None);
            let (failing, whose) = (not_turned.clone(), id.clone());
            models.set_agent_off(&id, !on, move || {
                failing.set(Some((whose.clone(), !on)));
            });
        }
    }

    /// Whether Althar uses it, where this window may turn it: on the home, or needing nothing there.
    fn switch_of(&self, agent: &AgentStatus) -> Option<Switch> {
        (self.offers::<calls::SetAgentOff>() && present(agent)).then(|| {
            Switch::new(
                (ElementId::from("use"), agent.id.clone()),
                !self.is_off(agent),
            )
            .label(words().app.settings.agents_section.r#use(&agent.name))
            .on_change(self.turning(agent))
        })
    }

    fn failed(&self, agent: &AgentStatus) -> Option<AnyElement> {
        let (whose, off) = self.not_turned.cloned()?;
        (whose == agent.id).then(|| {
            Problem::new(
                (ElementId::from("not-turned"), agent.id.clone()),
                words().app.settings.setting.not_turned(&agent.name, off),
            )
            .into_any_element()
        })
    }

    /// What went wrong, with a way past an account whose sign-out didn't work.
    fn error(&self) -> Option<AnyElement> {
        let error = self.start.error()?;
        let mut said = el(&START, "failure").element(Problem::new("agents-error", error));
        if self.start.unremoved().is_some() {
            let start = self.start.clone();
            said = said.element(
                Button::new(
                    "remove-anyway",
                    words().app.projects.start_view.remove_anyway,
                )
                .size(ButtonSize::Small)
                .on_click(move |_, _, _| start.remove_anyway()),
            );
        }
        Some(said.into_any_element())
    }

    /// The one line under its name: what it waits on, else how its accounts stand.
    fn detail(&self, agent: &AgentStatus, off: bool) -> String {
        let t = &words().app.settings.agents_section;
        if off {
            return t.off.to_owned();
        }
        if agent.problem.is_some() {
            return t.unchecked.to_owned();
        }
        let signing = self
            .accounts
            .signing_in()
            .is_some_and(|flow| flow.agent_id == agent.id);
        if signing {
            return t.signing_in.to_owned();
        }
        let out = signed_out(agent);
        match (out.as_slice(), agent.accounts.as_slice()) {
            ([], []) => t.no_accounts.to_owned(),
            ([], [only]) => t.account(&only.name, only.paid_by.as_str()),
            ([], all) => t.accounts(all.len() as f64),
            ([one], all) => t.signed_out(&one.name, all.len() == 1),
            (many, _) => t.signed_out_many(many.len() as f64),
        }
    }

    /// An agent's models and which are off, but for what it calls its own default.
    fn models_of(&self, agent: &AgentStatus) -> (Vec<SwitchedModel>, Vec<SharedString>) {
        let known = self.models.known();
        let Some(offered) = known
            .iter()
            .flat_map(|known| known.iter())
            .find(|one| one.agent_id == agent.id)
        else {
            return (Vec::new(), Vec::new());
        };
        let models: Vec<SwitchedModel> = offered
            .models
            .iter()
            .filter(|model| !is_agent_default(&model.name))
            .map(|model| SwitchedModel {
                id: model.id.clone().into(),
                name: known_model_name(&agent.id, &agent.name, &model.id, &model.name).into(),
            })
            .collect();
        let off = models
            .iter()
            .filter(|model| offered.blocked.iter().any(|id| *id == model.id.as_ref()))
            .map(|model| model.id.clone())
            .collect();
        (models, off)
    }

    /// The section: every agent, or the one open.
    pub fn draw(&self) -> Vec<AnyElement> {
        let t = &words().app.settings.agents_section;
        let all = self.start.agents().unwrap_or_default();
        let mut parts: Vec<AnyElement> = self.error().into_iter().collect();
        if all.is_empty() {
            if self.start.error().is_none() {
                let connecting = words().app.settings.setting.connecting(&self.place);
                parts.push(
                    el(&STYLES, "aside")
                        .tag("p")
                        .text(connecting)
                        .into_any_element(),
                );
            }
            return parts;
        }
        if let Some(open) = all
            .iter()
            .find(|agent| Some(&agent.id) == self.opened.as_ref())
        {
            return vec![self.open(open)];
        }
        // Those on the home, in the registry's order, with any that couldn't be checked; the rest are under More agents.
        let here: Vec<&AgentStatus> = all
            .iter()
            .filter(|agent| present(agent) || agent.problem.is_some())
            .collect();
        parts.extend(here.iter().filter_map(|agent| self.failed(agent)));
        if here.is_empty() {
            parts.push(SettingNote::new(t.none(&self.place)).into_any_element());
        } else {
            parts.push(
                SettingItems::new("agents")
                    .label(words().app.settings.setting.agents)
                    .items(here.into_iter().map(|agent| self.item(agent)))
                    .into_any_element(),
            );
        }
        let list = self.to_install(&all);
        // More agents: those Althar runs to install, then the catalog's. Where the workspace doesn't show its catalog to
        // this window, only those to install there.
        match self.catalog {
            Some(catalog) => parts.push(self.catalog(catalog, list)),
            None => parts.extend(list.map(|list| {
                SettingGroup::new("more-agents", t.more)
                    .child(list)
                    .into_any_element()
            })),
        }
        parts
    }

    fn opening(&self, agent: &AgentStatus) -> impl Fn(&mut Window, &mut App) + 'static {
        let (on_open, id) = (self.on_open.clone(), agent.id.clone());
        move |_, _| on_open(Some(id.clone()))
    }

    fn item(&self, agent: &AgentStatus) -> SettingItem {
        let t = &words().app.settings.agents_section;
        let off = self.is_off(agent);
        let yours = !off && !signed_out(agent).is_empty();
        let mut item = SettingItem::new(
            (ElementId::from("agent"), agent.id.clone()),
            agent.name.clone(),
        )
        .mark(mark_of(agent))
        .on_open(self.opening(agent));
        let detail = self.detail(agent, off);
        let count = (present(agent) && agent.problem.is_none())
            .then(|| {
                let (models, off) = self.models_of(agent);
                t.models((models.len() - off.len()) as f64, models.len() as f64)
            })
            .flatten();
        let heard = [agent.name.as_str(), detail.as_ref()].into_iter();
        let heard: Vec<&str> = heard.chain(count.as_deref()).collect();
        item = item.heard(heard.join(" "));
        item = if yours {
            item.detail(Said::element(el(&STYLES, "yours").tag("span").text(detail)))
        } else {
            item.detail(detail)
        };
        if off {
            item = item.class(&STYLES, "quieter");
        }
        if count.is_some() || yours {
            let mut aside = el(&STYLES, "aside").tag("span");
            if let Some(count) = count {
                aside = aside.child(El::new().tag("span").text(count));
            }
            if yours {
                aside = aside.child(el(&STYLES, "dot").tag("span"));
            }
            item = item.aside(Said::element(aside));
        }
        match self.switch_of(agent) {
            Some(switch) => item.control(switch),
            None => item,
        }
    }

    /// An agent open in place of the page: its accounts and models, or its download.
    fn open(&self, agent: &AgentStatus) -> AnyElement {
        let t = &words().app.settings.agents_section;
        let mut body: Vec<AnyElement> = self.error().into_iter().collect();
        body.extend(self.failed(agent));
        if self.is_off(agent) {
            let mut note = SettingNote::new(t.off_line(&agent.name));
            if self.offers::<calls::SetAgentOff>() && present(agent) {
                let turn = self.turning(agent);
                note = note.action(
                    Button::new("turn-on", t.turn_on)
                        .size(ButtonSize::Small)
                        .on_click(move |_, window, cx| turn(true, window, cx)),
                );
            }
            body.push(note.into_any_element());
        }
        let downloading = agent
            .download
            .as_ref()
            .is_some_and(|download| download.installing);
        if let Some(why) = &agent.problem {
            let start = self.start.clone();
            body.push(
                el(&START, "failure")
                    .element(Problem::new("agent-problem", why.clone()))
                    .element(
                        Button::new("agent-check", words().app.projects.start_view.check_again)
                            .size(ButtonSize::Small)
                            .on_click(move |_, _, _| start.recheck()),
                    )
                    .into_any_element(),
            );
        } else if present(agent) && !downloading {
            body.push(self.agent_accounts(agent));
            if agent.installed {
                let (models, off) = self.models_of(agent);
                let (setting, id) = (self.models.clone(), agent.id.clone());
                body.push(
                    ModelSwitches::new("models", agent.name.clone(), models, off)
                        .on_change(move |model: SharedString, on, _, _| {
                            setting.set_model_blocked(&id, &model, !on, || {});
                        })
                        .into_any_element(),
                );
            }
            // What of the person's own setup it doesn't load.
            if let Some(setup) = &self.setup {
                setup.look();
                let parts = own_setup_of(setup.tools().as_deref(), &agent.id);
                if !parts.is_empty() {
                    body.push(OwnSetup::new("own-setup", parts).into_any_element());
                }
            }
        } else {
            body.push(self.install(agent, downloading));
        }
        let body = body.into_iter().fold(
            // `.drillBody`'s gap, between the parts of a page opened out: less than between a page's own sections.
            El::new().style("display", "grid").style("gap", "24px"),
            El::element,
        );
        let on_open = self.on_open.clone();
        let mut drill = SettingDrill::new("agent-open", agent.name.clone(), t.back, body)
            .on_back(move |_, _| on_open(None))
            .takes_focus();
        let line = agent_line_of(&agent.id, agent.version.as_deref());
        let switch = self.switch_of(agent);
        if line.is_some() || switch.is_some() {
            let mut aside = el(&STYLES, "drillAside").tag("span");
            if let Some(line) = line {
                aside = aside.child(El::new().tag("span").text(line));
            }
            if let Some(switch) = switch {
                aside = aside.element(switch);
            }
            drill = drill.aside(Said::element(aside));
        }
        drill.into_any_element()
    }

    /// An agent's accounts, in the order work tries them, and the sign-in under way in the line it is for.
    fn agent_accounts(&self, agent: &AgentStatus) -> AnyElement {
        let now = althar_words::clock::now();
        let flow = self
            .accounts
            .signing_in()
            .filter(|flow| flow.agent_id == agent.id);
        let removing = self
            .removal
            .removing()
            .filter(|removing| removing.agent_id == agent.id);
        // The account made for a sign-in under way is that sign-in's line until it is named; one being removed is gone
        // already.
        let shown: Vec<&AccountStatus> = agent
            .accounts
            .iter()
            .filter(|one| {
                flow.as_ref().and_then(|flow| flow.made.as_ref()) != Some(&one.id)
                    && removing.as_ref().map(|removing| &removing.account_id) != Some(&one.id)
            })
            .collect();
        // Copilot reached directly, never asked yet, is signed out as far as the person can tell.
        let direct = agent.id == "copilot-direct";
        let entries = shown
            .iter()
            .map(|one| {
                let out = one.sign_in == SignIn::SignedOut
                    || (direct && (!agent.installed || one.sign_in == SignIn::Unknown));
                AccountEntry {
                    unsent: self.start.name_unsent(&one.id).map(Into::into),
                    ..account_entry(one, out, now)
                }
            })
            .collect();
        let mut accounts = Accounts::new("accounts", agent.name.clone(), entries);
        if self.offers::<calls::StartAccountSignIn>() {
            let id = || agent.id.clone();
            // An agent whose sign-in every folder shares has its one account: added only where the person removed it.
            if agent.adds_accounts || agent.accounts.is_empty() {
                let (adding, id) = (self.accounts.clone(), id());
                accounts = accounts.on_add(move |_, _| adding.add(&id));
            }
            let (again, again_id) = (self.accounts.clone(), id());
            let renaming = self.start.clone();
            let (moving, moving_id) = (self.start.clone(), id());
            let (removal, removing_id) = (self.removal.clone(), id());
            let names: Vec<(String, String)> = shown
                .iter()
                .map(|one| (one.id.clone(), one.name.clone()))
                .collect();
            accounts = accounts
                .on_sign_in(move |account, _, _| again.again(&again_id, account))
                .on_rename(move |account, name, _, _| renaming.rename_account(account, &name))
                .on_move(move |account, up, _, _| {
                    let to = if up { MoveTo::Up } else { MoveTo::Down };
                    moving.move_account(&moving_id, account, to);
                })
                .on_remove(move |account, _, _| {
                    let found = names
                        .iter()
                        .enumerate()
                        .find(|(_, (id, _))| id == account.as_ref());
                    if let Some((at, (id, name))) = found {
                        removal.remove(Removing {
                            account_id: id.clone(),
                            agent_id: removing_id.clone(),
                            name: name.clone(),
                            at,
                        });
                    }
                });
            // The usual folder's account, signed out with the agent's own command, where it has one that does.
            if agent.signs_out == Some(true) {
                let start = self.start.clone();
                accounts = accounts.on_sign_out(move |account, _, _| {
                    start.sign_out_account(account);
                });
            }
            if let Some(flow) = &flow {
                let again = shown
                    .iter()
                    .position(|one| Some(&one.id) == flow.again.as_ref());
                let sheet = agent_sign_in(
                    "account-sign-in",
                    agent,
                    self.accounts,
                    again.unwrap_or(shown.len()) + 1,
                    again.map(|at| shown[at].name.clone()),
                    &self.place,
                );
                if let Some(sheet) = sheet {
                    accounts = accounts.sign_in(AccountsSignIn {
                        account: flow.again.clone().map(Into::into),
                        at: Some(shown.len()),
                        node: sheet.into_any_element(),
                    });
                }
            }
        }
        if let Some(removing) = removing {
            let removal = self.removal.clone();
            accounts = accounts.removed(Removed {
                name: removing.name.into(),
                at: removing.at,
                on_undo: Rc::new(move |_, _| removal.undo()),
            });
        }
        accounts.into_any_element()
    }

    /// An agent that isn't on the home: what is missing and the way to have it.
    fn install(&self, agent: &AgentStatus, downloading: bool) -> AnyElement {
        let failed = self.start.install_failed(&agent.id);
        let mut install = AgentInstall::new(
            "agent-install",
            AgentInstallProps {
                name: agent.name.clone().into(),
                brand: brand_of(&agent.id).map(model_mark),
                size: agent.download.as_ref().map(|one| one.size.clone().into()),
                pinned: pinned_of(agent).map(|pinned| PinnedDownload {
                    from: pinned.from.into(),
                    version: pinned.version.into(),
                }),
                state: match failed {
                    _ if downloading => AgentInstallState::Installing,
                    Some(why) => AgentInstallState::Failed { why: why.into() },
                    None => AgentInstallState::Idle,
                },
                checking: self.start.checking(),
                no_build: agent.no_build == Some(true),
            },
        );
        install = install.missing(
            words()
                .app
                .settings
                .setting
                .agent_here(&agent.name, &self.place),
        );
        // Downloaded where the workspace lets this window: another computer's workspace is told its guide instead.
        if self.offers::<calls::InstallAgent>() {
            let (start, id) = (self.start.clone(), agent.id.clone());
            install = install.on_install(move |_, _| start.install(&id));
        }
        if let Some(guide) = agent.guide.clone() {
            let host = self.host.clone();
            install = install.on_help(move |_, _| host.open_page(&guide));
        }
        let start = self.start.clone();
        install
            .on_check(move |_, _| start.check_again())
            .into_any_element()
    }

    /// Those Althar runs that aren't on the home, the easiest first.
    fn to_install(&self, all: &[AgentStatus]) -> Option<SettingItems> {
        let t = &words().app.settings.agents_to_install;
        let installs = self.offers::<calls::InstallAgent>();
        let mut agents: Vec<&AgentStatus> = all
            .iter()
            .filter(|agent| !present(agent) && agent.problem.is_none())
            .collect();
        if agents.is_empty() {
            return None;
        }
        agents.sort_by_key(|agent| match agent {
            _ if agent.no_build == Some(true) => 3,
            _ if installs && agent.download.is_some() => 0,
            _ if agent.guide.is_some() => 1,
            _ => 2,
        });
        let rows = agents.into_iter().map(|agent| {
            let no_build = agent.no_build == Some(true);
            let downloading = agent.download.as_ref().is_some_and(|one| one.installing);
            let failed = !downloading && self.start.install_failed(&agent.id).is_some();
            let fetches = agent.download.as_ref().filter(|_| installs && !no_build);
            // Who makes it, then about how big Althar's download is, or that it downloads now.
            let how = match fetches {
                _ if no_build => Some(t.no_build(&self.place)),
                _ if downloading => Some(t.downloading.to_owned()),
                Some(download) => Some(t.size(&download.size)),
                None => None,
            };
            let line = match (agent_line_of(&agent.id, None), how) {
                (Some(maker), Some(how)) => Some(format!("{maker} · {how}")),
                (None, Some(how)) => Some(sentence(&how)),
                (maker, None) => maker,
            };
            let mut item = SettingItem::new(
                (ElementId::from("to-install"), agent.id.clone()),
                agent.name.clone(),
            )
            .mark(mark_of(agent))
            .on_open(self.opening(agent));
            if no_build {
                item = item.class(&STYLES, "quieter");
            }
            if failed {
                let line = el(&STYLES, "failedLine").tag("span").text(t.failed);
                item = item.detail_saying(t.failed, Said::element(line));
            } else if let Some(line) = line {
                item = item.detail(line);
            }
            let mut get = el(&STYLES, "get").tag("span");
            if fetches.is_some() {
                let (start, id) = (self.start.clone(), agent.id.clone());
                get = get.element(
                    Button::new(
                        (ElementId::from("download"), agent.id.clone()),
                        if failed { t.try_again } else { t.download },
                    )
                    .size(ButtonSize::Small)
                    .icon(IconName::Download)
                    .busy(downloading)
                    .aria_label(t.download_of(&agent.name))
                    .on_click(move |_, _, _| start.install(&id)),
                );
            } else if let Some(guide) = agent.guide.clone().filter(|_| !no_build) {
                let host = self.host.clone();
                get = get.element(
                    Button::new((ElementId::from("guide"), agent.id.clone()), t.guide)
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Quiet)
                        .trailing_icon(IconName::External)
                        .aria_label(t.guide_of(&agent.name))
                        .on_click(move |_, _, _| host.open_page(&guide)),
                );
            }
            item.control(get)
        });
        Some(
            SettingItems::new("to-install")
                .label(t.label)
                .items(rows.collect::<Vec<_>>()),
        )
    }

    /// More agents: `list`, those to install, first; then the commands the person saved and the registry's agents.
    fn catalog(&self, model: &Rc<AgentCatalogModel>, list: Option<SettingItems>) -> AnyElement {
        model.look();
        let catalog = model.catalog();
        let props = AgentCatalogProps {
            active: true,
            items: (catalog.iter())
                .flat_map(|catalog| catalog.items.iter())
                .filter_map(alike)
                .collect(),
            connections: model.connections().iter().filter_map(alike).collect(),
            refreshing: model.refreshing(),
            problem: catalog.as_ref().and_then(|catalog| catalog.problem.clone()),
            error: model.error(),
            saving: model.saving(),
        };
        let (saves, checks, removes) = (model.clone(), model.clone(), model.clone());
        let (refreshes, host) = (model.clone(), self.host.clone());
        AgentCatalog::new("agent-catalog", props)
            .on_save(move |draft, saved, _, cx| {
                let Some(connection) = alike(draft) else {
                    return;
                };
                let cx = cx.to_async();
                saves.save(connection, move || {
                    cx.update(|cx| saved(cx));
                });
            })
            .on_check(move |id, _, _| checks.check(id))
            .on_remove(move |id, _, _| removes.remove(id))
            .on_refresh(move |_, _| refreshes.refresh())
            .on_guide(move |url, _, _| {
                host.open_page(url);
            })
            .children(list)
            .into_any_element()
    }
}

/// What of the person's setup an agent doesn't load, by its id.
fn own_setup_of(tools: Option<&AgentTools>, agent_id: &str) -> Vec<OwnSetupPart> {
    let Some(agent) = synced_as(agent_id) else {
        return Vec::new();
    };
    (tools.iter())
        .flat_map(|tools| tools.setup.iter().flatten())
        .filter(|part| alike::<_, String>(&part.agent).as_deref() == Some(agent))
        .map(|part| OwnSetupPart {
            id: format!("{}:{}:{}", part.kind.as_str(), part.r#where, part.name).into(),
            name: part.name.clone().into(),
            place: part.r#where.clone().into(),
            why: part.why.clone().into(),
        })
        .collect()
}

/// A line that starts a sentence.
fn sentence(line: &str) -> String {
    let mut letters = line.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}
