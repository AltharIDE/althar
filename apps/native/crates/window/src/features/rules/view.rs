//! A project's rules (the renderer's `RulesSection.tsx`): what its agents do on their own. Every rule is a row with the
//! same control, never a sentence: what an agent wants to do, on the left; Ask me, Go ahead or Never, on the right, in
//! the order a request meets them, and what happens to anything else. While everything is allowed, the rows give way to
//! what still asks, what can't be undone. Commands with a rule of their own are a list under them, added through a
//! composer that opens in place of the page. The sandbox is named for what it means (what runs with full access, the
//! sites reached without asking), each a count that opens in place to its list. The last 14 days are a line of figures at
//! the foot. Above them, what agents may do that isn't a request the rules sort: reaching the web.
//!
//! How a task ends and is named, and what a usage limit does, are the rules too, but the project's Tasks say them.

use std::rc::Rc;

use althar_contract::{
    CommandRule, CommandRuleDecision, KindTally, ProjectRulesView, ProjectRulesViewPermissions,
    RuleKind,
};
use althar_kit::css::{El, Module, el};
use althar_kit::foundations::{IconName, device::device};
use althar_kit::primitives::{
    Button, ButtonSize, ButtonVariant, HeadingLevel, IconButton, IconButtonSize, Problem, Select,
    SelectOption, SelectVariant,
};
use althar_kit_setup::{
    SettingDrill, SettingFigure, SettingFigures, SettingGroup, SettingItem, SettingItems,
    SettingList, SettingRow, SettingSwitch,
};
use althar_store::screens::locale_compare;
use althar_words::types::{KindWords, ProjectRulesText};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, FocusHandle, IntoElement as _, ParentElement as _, SharedString, Window,
};
use serde_json::json;

use super::command_composer::{CommandAdded, CommandComposer};
use super::lists::{
    Added, AskKind, KINDS, Place, command_id, is_exact, lists_with, lists_with_ask, never_asks,
    place_of, sandbox_edited, with_command, with_decision,
};
use super::model::{Change, RulesModel, one};
use super::sandbox_groups::SandboxKind;
use super::sandbox_list::{Adding, SandboxList, count_of};
use crate::model::State;
use crate::shared::window::pending_view::part_pending;

static STYLES: Module = Module::new("renderer/features/rules/Rules.module.css");

/// One width for every rule's select, so their values stand in one column.
const SELECT: f32 = 168.;

/// What is opened in place of the page: a sandbox list, or a command being added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Sandbox(SandboxKind),
    Add,
}

/// What of the section is the person's look at it.
#[derive(Clone, Debug, Default)]
pub struct RulesLook {
    open: Option<Opened>,
    /// The command just added, lit a moment where it landed.
    fresh: Option<String>,
    /// A command added that wasn't kept: adding one again starts from it.
    unkept: Option<CommandAdded>,
    /// What is being added to the sandbox's commands, and to its hosts, with what wasn't kept: there however long the
    /// runtime took to say so.
    adding_command: Adding,
    adding_host: Adding,
    /// What was opened last, and its button, which has the focus again once it closes.
    opener: Option<(Opened, FocusHandle)>,
}

impl RulesLook {
    fn adding(&mut self, list: SandboxKind) -> &mut Adding {
        match list {
            SandboxKind::Commands => &mut self.adding_command,
            SandboxKind::Hosts => &mut self.adding_host,
        }
    }

    /// Back on the page, the focus goes to what opened what was open.
    fn closed(&mut self, window: &mut Window, cx: &mut App) {
        self.open = None;
        if let Some((_, button)) = &self.opener {
            window.focus(button, cx);
        }
    }
}

/// `button`, or what opened `what` last, which takes the focus back.
fn opens(button: Button, what: Opened, look: &State<RulesLook>) -> Button {
    let opener = look.read(|look| look.opener.clone());
    match opener.filter(|(opened, _)| *opened == what) {
        Some((_, focus)) => button.track_focus(&focus.tab_stop(true)),
        None => button,
    }
}

fn option(value: &'static str, label: &'static str) -> SelectOption {
    SelectOption {
        value: value.into(),
        label: label.into(),
        disabled: false,
    }
}

/// A rule's own row: what an agent wants to do, and the one of a few it is.
fn rule(
    id: SharedString,
    title: &'static str,
    more: String,
    options: Vec<SelectOption>,
    value: &'static str,
    on: impl Fn(&str) + 'static,
) -> SettingRow {
    let choice = SharedString::from(format!("{id}-choice"));
    SettingRow::new(id, title, move |_, _, _| {
        Select::new(choice, options, Some(value.into()))
            .label(title)
            .variant(SelectVariant::Quiet)
            .width(SELECT)
            .on_change(move |value, _, _| on(value.as_ref()))
            .into_any_element()
    })
    .more(more)
}

fn kind_words(kit: &ProjectRulesText, kind: RuleKind) -> &KindWords {
    let kinds = &kit.kinds;
    match kind {
        RuleKind::DefaultBranch => &kinds.default_branch,
        RuleKind::ForcePush => &kinds.force_push,
        RuleKind::ManyBranches => &kinds.many_branches,
        RuleKind::DeleteBranch => &kinds.delete_branch,
        RuleKind::Deploy => &kinds.deploy,
        RuleKind::Outside => &kinds.outside,
        RuleKind::Speak => &kinds.speak,
    }
}

/// What an agent may want to do, named as a person would.
fn kind_title(kind: RuleKind) -> &'static str {
    let t = &words().app.settings.rules.kinds;
    match kind {
        RuleKind::DefaultBranch => t.default_branch,
        RuleKind::ForcePush => t.force_push,
        RuleKind::ManyBranches => t.many_branches,
        RuleKind::DeleteBranch => t.delete_branch,
        RuleKind::Deploy => t.deploy,
        RuleKind::Outside => t.outside,
        RuleKind::Speak => t.speak,
    }
}

/// What a tally counts, by its name.
fn tally_name(kit: &ProjectRulesText, kind: &str) -> String {
    if let Some(kind) = KINDS.into_iter().find(|one| one.as_str() == kind) {
        return kind_words(kit, kind).name.clone();
    }
    let names = &kit.tally.names;
    match kind {
        "other" => names.other.clone(),
        "command" => names.command.clone(),
        "unclear" => names.unclear.clone(),
        "credentials" => names.credentials.clone(),
        "code-host" => names.code_host.clone(),
        "reader" => names.reader.clone(),
        own => own.to_owned(),
    }
}

/// How each kind went, in words, for under the figures' ⓘ.
fn tally_words(kit: &ProjectRulesText, tally: &[KindTally]) -> String {
    if tally.is_empty() {
        return kit.tally.none.clone();
    }
    let line = &words().app.settings.rules.tally;
    tally
        .iter()
        .filter_map(|one| {
            let mut said = Vec::new();
            if one.asked.0 > 0. {
                said.push(kit.tally.asked(one.asked.0, one.allowed.0));
            }
            if one.refused.0 > 0. {
                said.push(kit.tally.refused(one.refused.0, one.worked_around.0));
            }
            let said: Vec<&str> = said.iter().map(String::as_str).collect();
            (!said.is_empty()).then(|| line.line(&tally_name(kit, one.kind.as_str()), &said))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Commands in the order they're checked: Never, then Ask me, then Go ahead; each by its words.
fn in_order(commands: &[CommandRule]) -> Vec<CommandRule> {
    let rank = |decision: CommandRuleDecision| match decision {
        CommandRuleDecision::Never => 0,
        CommandRuleDecision::Ask => 1,
        CommandRuleDecision::Allow => 2,
    };
    let mut commands = commands.to_vec();
    commands.sort_by(|a, b| {
        rank(a.decision)
            .cmp(&rank(b.decision))
            .then_with(|| locale_compare(&a.pattern, &b.pattern))
    });
    commands
}

pub struct Rules<'a> {
    pub model: &'a RulesModel,
    pub look: &'a State<RulesLook>,
}

impl Rules<'_> {
    pub fn draw(&self) -> Vec<AnyElement> {
        let mut drawn: Vec<AnyElement> = self
            .model
            .error()
            .map(|error| Problem::new("rules-error", error).into_any_element())
            .into_iter()
            .collect();
        let Some(rules) = self.model.rules() else {
            if drawn.is_empty() {
                let reading = words().app.shared.pending.page;
                drawn.push(part_pending("rules-reading", reading).into_any_element());
            }
            return drawn;
        };
        match self.look.read(|look| look.open) {
            Some(Opened::Add) => drawn.push(self.adding(&rules)),
            Some(Opened::Sandbox(list)) => drawn.push(self.sandbox(&rules, list)),
            None => {
                let kit = words().kit.screens.project_rules(device().this);
                drawn.push(self.may(&rules, &kit).into_any_element());
                drawn.push(self.wants(&rules, &kit).into_any_element());
                drawn.push(self.commands(&rules).into_any_element());
                drawn.push(self.sandboxes(&rules).into_any_element());
                drawn.push(figures(&rules, &kit).into_any_element());
            }
        }
        drawn
    }

    fn close(&self) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
        let look = self.look.clone();
        move |window, cx| look.update(|look| look.closed(window, cx))
    }

    /// Opens something in place of the page. What was lit has been seen: back on the page, it stays as it is.
    fn opening(
        &self,
        what: Opened,
    ) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
        let look = self.look.clone();
        move |_, _, cx| {
            let opener = Some((what, cx.focus_handle()));
            look.update(|look| {
                (look.open, look.fresh, look.opener) = (Some(what), None, opener);
            });
        }
    }

    /* ---- opened in place of the page ---- */

    fn adding(&self, rules: &Rc<ProjectRulesView>) -> AnyElement {
        let t = &words().app.settings.rules;
        let (model, look, shown) = (self.model.clone(), self.look.clone(), rules.clone());
        let composer = CommandComposer::new(
            rules.clone(),
            move |command: CommandAdded, window, cx| {
                look.update(|look| look.unkept = None);
                let (unkept, again) = (look.clone(), command.clone());
                let CommandAdded {
                    decision,
                    typed,
                    exact,
                } = command;
                // Said at once against the rules shown; kept against the rules as they are when it is saved.
                let Added::Commands(commands) = with_command(&shown, decision, &typed, exact)
                else {
                    look.update(|look| look.closed(window, cx));
                    return;
                };
                model.change_or(
                    move |now| match with_command(now, decision, &typed, exact) {
                        Added::Commands(commands) => Some(one("commands", commands)),
                        _ => None,
                    },
                    move || unkept.update(|look| look.unkept = Some(again)),
                );
                look.update(|look| {
                    look.fresh = commands.last().map(command_id);
                    look.closed(window, cx);
                });
            },
            self.close(),
        )
        .starts(self.look.read(|look| look.unkept.clone()));
        SettingDrill::new("rules-add", t.commands.composer, t.back, composer)
            .heading_level(HeadingLevel::H3)
            .on_back(self.close())
            .into_any_element()
    }

    fn sandbox(&self, rules: &ProjectRulesView, list: SandboxKind) -> AnyElement {
        let t = &words().app.settings.rules;
        let (title, values, key) = match list {
            SandboxKind::Commands => (t.sandbox.commands.name, &rules.sandbox.commands, "commands"),
            SandboxKind::Hosts => (t.sandbox.hosts.name, &rules.sandbox.hosts, "hosts"),
        };
        let edits = |add: bool| {
            let (model, look) = (self.model.clone(), self.look.clone());
            move |value: &str, _: &mut Window, _: &mut App| {
                let value = value.to_owned();
                let (look, again) = (look.clone(), value.clone());
                let unkept = move || {
                    if add {
                        look.update(|look| look.adding(list).not_kept(&again));
                    }
                };
                let edit = move |now: &ProjectRulesView| {
                    let edits = match list {
                        SandboxKind::Commands => &now.sandbox.edits.commands,
                        SandboxKind::Hosts => &now.sandbox.edits.hosts,
                    };
                    Some(json!({ "sandbox": { key: sandbox_edited(edits, &value, add) } }))
                };
                model.change_or(edit, unkept);
            }
        };
        let look = self.look.clone();
        let adding = look.read(|look| match list {
            SandboxKind::Commands => look.adding_command.clone(),
            SandboxKind::Hosts => look.adding_host.clone(),
        });
        SettingDrill::new(
            SharedString::from(format!("rules-{key}")),
            title,
            t.back,
            el(&STYLES, "drilled").element(SandboxList::new(
                list,
                values.clone(),
                adding,
                move |change| look.update(|look| change(look.adding(list))),
                edits(true),
                edits(false),
            )),
        )
        .aside(count_of(list, values))
        .heading_level(HeadingLevel::H3)
        .on_back(self.close())
        .into_any_element()
    }

    /* ---- the page ---- */

    fn sets(&self, rule: &'static str) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let model = self.model.clone();
        move |on, _, _| model.set(one(rule, on))
    }

    fn may(&self, rules: &ProjectRulesView, kit: &ProjectRulesText) -> SettingGroup {
        let t = &words().app.settings.rules;
        let project = self
            .model
            .project()
            .unwrap_or_else(|| t.this_project.to_owned());
        let web = SettingSwitch::new(
            "reach-web",
            t.reach_web.title,
            rules.leads_reach_web,
            self.sets("leadsReachWeb"),
        )
        .note(t.reach_web.line)
        .more(t.reach_web.more);
        let mut all = SettingSwitch::new(
            "allow-everything",
            t.allow_all.title,
            rules.allow_everything,
            self.sets("allowEverything"),
        )
        .more(t.allow_all.more(&kit.allow_all.note(&project)));
        if rules.allow_everything {
            all = all.note(t.allow_all.line);
        }
        SettingGroup::new("rules-may", t.may_title)
            .heading_level(HeadingLevel::H3)
            .child(SettingList::new().rows(web).rows(all))
    }

    fn wants(&self, rules: &ProjectRulesView, kit: &ProjectRulesText) -> SettingGroup {
        let t = &words().app.settings.rules;
        let mut list = SettingList::new();
        if rules.allow_everything {
            for kind in AskKind::ALL {
                let (id, title, more) = match kind {
                    AskKind::History => (
                        "asks-history",
                        t.asks.history.name,
                        t.asks.history.more.to_owned(),
                    ),
                    AskKind::Publish => (
                        "asks-publish",
                        t.asks.publish.name,
                        t.asks.publish.more(&strs(&kit.kinds.deploy.catches)),
                    ),
                    AskKind::Speak => (
                        "asks-speak",
                        t.asks.speak.name,
                        t.asks.speak.more(&strs(&kit.kinds.speak.catches)),
                    ),
                };
                let model = self.model.clone();
                list = list.rows(rule(
                    id.into(),
                    title,
                    more,
                    vec![option("asks", t.place.ask), option("never", t.place.never)],
                    if never_asks(rules, kind) {
                        "never"
                    } else {
                        "asks"
                    },
                    move |place| {
                        let never = place == "never";
                        model.change(move |now| {
                            Some(Change::from(lists_with_ask(now, kind, never)))
                        });
                    },
                ));
            }
        } else {
            let goes = rules.permissions == ProjectRulesViewPermissions::Rules;
            for kind in KINDS {
                let said = kind_words(kit, kind);
                let model = self.model.clone();
                let mut options = vec![
                    option("ask", t.place.ask),
                    option("allow", t.place.allow),
                    option("never", t.place.never),
                ];
                if !goes {
                    options.push(option("rest", t.place.rest));
                }
                // Left to the rest, it goes ahead while the rest does, so it reads Go ahead; while the rest asks or is the
                // coordinator's, it reads as the rest, and can go back there.
                let place = match place_of(rules, kind) {
                    Place::Rest if goes => Place::Allow,
                    place => place,
                };
                list = list.rows(rule(
                    SharedString::from(format!("wants-{kind}")),
                    kind_title(kind),
                    t.catches(&kit.catches, &strs(&said.catches), said.except.as_deref()),
                    options,
                    place.as_str(),
                    move |place| {
                        let place = Place::from(place);
                        model.change(move |now| Some(Change::from(lists_with(now, kind, place))));
                    },
                ));
            }
            let after = match rules.permissions {
                ProjectRulesViewPermissions::Rules => &kit.rest.mode.rules.after,
                ProjectRulesViewPermissions::Coordinator => &kit.rest.mode.coordinator.after,
                ProjectRulesViewPermissions::Ask => &kit.rest.mode.ask.after,
            };
            let model = self.model.clone();
            list = list.rows(rule(
                "wants-rest".into(),
                t.rest.name,
                after.clone(),
                vec![
                    option("rules", t.rest.mode.rules),
                    option("coordinator", t.rest.mode.coordinator),
                    option("ask", t.rest.mode.ask),
                ],
                rules.permissions.as_str(),
                move |mode| model.set(one("permissions", mode)),
            ));
        }
        SettingGroup::new(
            "rules-wants",
            if rules.allow_everything {
                t.asks_title
            } else {
                t.wants_title
            },
        )
        .note(t.checked(&kit.fixed))
        .heading_level(HeadingLevel::H3)
        .child(list)
    }

    fn commands(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.rules;
        let group = SettingGroup::new("rules-commands", t.commands.title)
            .note(t.commands.more)
            .heading_level(HeadingLevel::H3)
            .action(opens(
                Button::new("command-open", t.commands.add)
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .icon(IconName::Plus)
                    .on_click(self.opening(Opened::Add)),
                Opened::Add,
                self.look,
            ));
        if rules.commands.is_empty() {
            return group.child(
                SettingList::new().child(el(&STYLES, "none").tag("p").text(t.commands.none)),
            );
        }
        let fresh = self.look.read(|look| look.fresh.clone());
        // A key for each command by its words, so changing its decision keeps its row (and the focus on its select).
        let mut seen: Vec<String> = Vec::new();
        let items = in_order(&rules.commands).into_iter().map(|rule| {
            let id = command_id(&rule);
            let words_of = format!("{}:{}", is_exact(&rule), rule.pattern);
            let times = seen.iter().filter(|one| **one == words_of).count();
            seen.push(words_of.clone());
            let key = |part: &str| SharedString::from(format!("command-{part}-{words_of}#{times}"));
            let (removing, deciding) = (self.model.clone(), self.model.clone());
            let (gone, decided) = (id.clone(), id.clone());
            let mut item = SettingItem::new(
                key("row"),
                el(&STYLES, "pattern")
                    .tag("code")
                    .text(rule.pattern.clone())
                    .into_any_element(),
            )
            .icon(IconName::Terminal)
            .fresh(fresh.as_ref() == Some(&id))
            .heard(rule.pattern.clone())
            .actions(
                IconButton::new(
                    key("remove"),
                    IconName::Close,
                    t.commands.remove(&rule.pattern),
                )
                .size(IconButtonSize::Small)
                .on_click(move |_, _, _| {
                    let gone = gone.clone();
                    removing.change(move |now| {
                        let left: Vec<_> = now
                            .commands
                            .iter()
                            .filter(|each| command_id(each) != gone)
                            .cloned()
                            .collect();
                        Some(one("commands", left))
                    });
                }),
            )
            .control(
                Select::new(
                    key("decision"),
                    vec![
                        option("ask", t.place.ask),
                        option("allow", t.place.allow),
                        option("never", t.place.never),
                    ],
                    Some(rule.decision.as_str().into()),
                )
                .label(rule.pattern.clone())
                .variant(SelectVariant::Quiet)
                .width(SELECT)
                .on_change(move |value, _, _| {
                    let decision = CommandRuleDecision::ALL
                        .iter()
                        .copied()
                        .find(|one| one.as_str() == value.as_ref());
                    let (Some(decision), id) = (decision, decided.clone()) else {
                        return;
                    };
                    deciding.change(move |now| {
                        Some(one("commands", with_decision(now, &id, decision)))
                    });
                }),
            );
            if is_exact(&rule) {
                item = item.detail(t.commands.exact);
            }
            item
        });
        let items: Vec<SettingItem> = items.collect();
        group.child(
            SettingItems::new("command-items")
                .label(t.commands.title)
                .items(items),
        )
    }

    fn sandboxes(&self, rules: &ProjectRulesView) -> SettingGroup {
        let t = &words().app.settings.rules.sandbox;
        // Sites go in only while the rules let the rest through: with everything allowed, or allowed as the rest.
        let held =
            !rules.allow_everything && rules.permissions != ProjectRulesViewPermissions::Rules;
        let row = |id: &'static str, list, name: &'static str, more: &'static str, note: String| {
            let show = Button::new((gpui_kit::ElementId::from(id), "show"), t.show)
                .variant(ButtonVariant::Quiet)
                .size(ButtonSize::Small)
                .aria_label(t.show_named(name))
                .on_click(self.opening(Opened::Sandbox(list)));
            let mut show = opens(show, Opened::Sandbox(list), self.look);
            SettingRow::new(id, name, move |ids, _, _| {
                if let Some(described_by) = ids.described_by {
                    show = show.description(described_by);
                }
                show.into_any_element()
            })
            .more(more)
            .note(note)
        };
        let commands = count_of(SandboxKind::Commands, &rules.sandbox.commands);
        let hosts = count_of(SandboxKind::Hosts, &rules.sandbox.hosts);
        SettingGroup::new("rules-sandbox", t.title)
            .note(t.more)
            .heading_level(HeadingLevel::H3)
            .child(
                SettingList::new()
                    .rows(row(
                        "sandbox-commands",
                        SandboxKind::Commands,
                        t.commands.name,
                        t.commands.more,
                        commands,
                    ))
                    .rows(row(
                        "sandbox-hosts",
                        SandboxKind::Hosts,
                        t.hosts.name,
                        t.hosts.more,
                        if held { t.held(&hosts) } else { hosts },
                    )),
            )
    }
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

/// How the last 14 days went, in a line of figures.
fn figures(rules: &ProjectRulesView, kit: &ProjectRulesText) -> SettingGroup {
    let t = &words().app.settings.rules.tally;
    let tally = &rules.tally;
    let sum = |of: fn(&KindTally) -> f64| tally.iter().map(of).sum::<f64>();
    let body: El = if tally.is_empty() {
        el(&STYLES, "figures").child(el(&STYLES, "none").tag("span").text(kit.tally.none.clone()))
    } else {
        let mut drawn = SettingFigures::new(vec![
            SettingFigure {
                figure: sum(|one| one.asked.0).to_string().into(),
                name: t.asked(sum(|one| one.allowed.0)).into(),
            },
            SettingFigure {
                figure: sum(|one| one.refused.0).to_string().into(),
                name: t.refused(sum(|one| one.worked_around.0)).into(),
            },
        ]);
        // The first of those refused the most.
        let most = tally
            .iter()
            .fold(None::<&KindTally>, |most, one| match most {
                Some(most) if most.refused.0 >= one.refused.0 => Some(most),
                _ => Some(one),
            });
        if let Some(most) = most.filter(|most| most.refused.0 > 0.) {
            drawn = drawn.foot(t.most(&tally_name(kit, most.kind.as_str()), most.refused.0));
        }
        el(&STYLES, "figures").element(drawn)
    };
    SettingGroup::new("rules-tally", t.title)
        .note(tally_words(kit, tally))
        .heading_level(HeadingLevel::H3)
        .child(SettingList::new().child(body))
}
