//! What a slash at the start of a composer offers, by screen (the renderer's `shared/composer/composerCommands.ts`):
//! each command is something the screen can already do with a press, said where it stands now and done as it does it. A
//! task's screen and the project's conversation pick from these what they can do at the moment (a task held for Ship has
//! `/ship`, a lead at work `/interrupt`); none of them is said to the agent.

use std::collections::HashMap;
use std::rc::Rc;

use althar_contract::{
    AgentModels, AgentStatus, Runnable, SessionSummary, ThreadGoal, ThreadGoalStatus,
};
use althar_words::words;

use crate::shared::models::Choice;
use crate::shared::models::catalog::{
    Keeping, catalog_of, default_effort_of, effort_name, info_of, offers_effort,
};
use crate::shared::models::choice::choice_of;

/// A goal lasts this many rounds (the contract's `GOAL_ROUNDS`).
pub const GOAL_ROUNDS: f64 = 12.0;

/// What `/goal` says of a body (the contract's `goalCommand`): a command is the entire composer message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoalCommand {
    Show,
    Pause,
    Resume,
    Clear,
    Set(String),
    Edit(String),
}

fn command_argument<'a>(text: &'a str, command: &str) -> Option<&'a str> {
    let head = text.get(..command.len())?;
    if !head.eq_ignore_ascii_case(command) {
        return None;
    }
    let rest = &text[command.len()..];
    if rest
        .chars()
        .next()
        .is_some_and(|separator| !separator.is_whitespace())
    {
        return None;
    }
    Some(rest.trim())
}

/// A command is the entire composer message. A slash inside ordinary text has no special meaning.
pub fn goal_command(body: &str) -> Option<GoalCommand> {
    let argument = command_argument(body.trim(), "/goal")?;
    match argument.to_lowercase().as_str() {
        "" => return Some(GoalCommand::Show),
        "pause" => return Some(GoalCommand::Pause),
        "resume" => return Some(GoalCommand::Resume),
        "clear" => return Some(GoalCommand::Clear),
        _ => {}
    }
    Some(match command_argument(argument, "edit") {
        Some(edit) if !edit.is_empty() => GoalCommand::Edit(edit.to_owned()),
        _ => GoalCommand::Set(argument.to_owned()),
    })
}

/// What an option of a command does.
// kit: composer/CommandOption once ported.
#[derive(Clone)]
pub struct CommandOption {
    pub name: String,
    pub label: Option<String>,
    pub does: String,
    pub icon: Option<&'static str>,
    pub now: Option<String>,
    /// Done as it is picked.
    pub run: Option<Rc<dyn Fn()>>,
    /// Put in the field instead, for the person to finish.
    pub fill: Option<String>,
}

/// A command's card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandDetail {
    pub title: String,
    pub now: String,
    pub body: Option<String>,
    pub note: Option<String>,
}

/// What Enter does with the words typed: its name, none where it does nothing.
pub type Action = Rc<dyn Fn(&str) -> Option<String>>;

/// Runs the project, by the way picked (none: as it runs by default).
pub type RunWith = Rc<dyn Fn(Option<&str>)>;

/// A command a slash offers.
// kit: composer/ComposerCommand once ported.
#[derive(Clone)]
pub struct ComposerCommand {
    pub name: String,
    pub does: String,
    pub icon: &'static str,
    pub now: Option<String>,
    pub takes: Option<String>,
    pub options: Option<Vec<CommandOption>>,
    pub detail: Option<CommandDetail>,
    /// What Enter does with the words typed; none where it does nothing.
    pub action: Option<Action>,
    pub run: Rc<dyn Fn(&str)>,
}

impl ComposerCommand {
    fn new(name: &str, does: String, icon: &'static str, run: Rc<dyn Fn(&str)>) -> ComposerCommand {
        ComposerCommand {
            name: name.to_owned(),
            does,
            icon,
            now: None,
            takes: None,
            options: None,
            detail: None,
            action: None,
            run,
        }
    }
}

fn status_of(goal: &ThreadGoal) -> String {
    let status = &words().app.conversation.composer_commands.goal.status;
    if goal.waiting {
        return status.waiting.to_owned();
    }
    match goal.status {
        ThreadGoalStatus::Active => status.active,
        ThreadGoalStatus::Paused => status.paused,
        ThreadGoalStatus::Blocked => status.blocked,
        ThreadGoalStatus::Complete => status.complete,
        ThreadGoalStatus::Limited => status.limited,
    }
    .to_owned()
}

/// `/goal`: the goal itself as it stands, what can be done to it, or what a new objective does. What Enter does is the
/// words the task's screen reads (`/goal …`), so a goal set by the command and one typed whole land the same way.
pub fn goal_command_of(goal: Option<&ThreadGoal>, on_goal: Rc<dyn Fn(&str)>) -> ComposerCommand {
    let t = &words().app.conversation.composer_commands.goal;
    let body = |words: &str| format!("/goal {words}").trim().to_owned();
    let option = |name: &str, does: &str, icon: &'static str, say: &str| {
        let (on_goal, said) = (on_goal.clone(), body(say));
        CommandOption {
            name: name.to_owned(),
            label: None,
            does: does.to_owned(),
            icon: Some(icon),
            now: None,
            run: Some(Rc::new(move || on_goal(&said))),
            fill: None,
        }
    };
    let options = match goal {
        None => Vec::new(),
        Some(goal) => {
            let mut options = Vec::new();
            match goal.status {
                ThreadGoalStatus::Active => {
                    options.push(option("pause", t.pause, "pause", "pause"))
                }
                ThreadGoalStatus::Complete => {}
                _ => options.push(option("resume", t.resume, "play", "resume")),
            }
            options.push(CommandOption {
                name: "edit".to_owned(),
                label: None,
                does: t.edit.to_owned(),
                icon: Some("pencil"),
                now: None,
                run: None,
                fill: Some(format!("edit {}", goal.objective)),
            });
            options.push(option("clear", t.clear, "close", "clear"));
            options
        }
    };
    let mut command = ComposerCommand::new("goal", t.does.to_owned(), "goal", {
        let on_goal = on_goal.clone();
        Rc::new(move |words: &str| on_goal(&body(words)))
    });
    command.now = goal.map(status_of);
    command.takes = Some(t.takes(goal.is_some()));
    command.options = Some(options);
    command.detail = Some(match goal {
        None => CommandDetail {
            title: t.title.to_owned(),
            now: t.not_set.to_owned(),
            body: None,
            note: Some(t.what(GOAL_ROUNDS)),
        },
        Some(goal) => CommandDetail {
            title: t.title.to_owned(),
            now: t.turns(
                &status_of(goal),
                goal.rounds as f64,
                goal.round_limit as f64,
            ),
            body: Some(goal.objective.clone()),
            note: goal.detail.clone().or_else(|| goal.progress.clone()),
        },
    });
    // A new objective or an edit says what Enter does; the rest are done as they are picked.
    let replacing = goal.is_some();
    command.action = Some(Rc::new(move |said: &str| {
        let t = &words().app.conversation.composer_commands.goal;
        match goal_command(format!("/goal {said}").trim()) {
            Some(GoalCommand::Set(_)) => Some(if replacing { t.replace } else { t.set }.to_owned()),
            Some(GoalCommand::Edit(_)) => Some(t.save.to_owned()),
            _ => None,
        }
    }));
    command
}

/// `/goal` in the coordinator's conversation: a goal is a task's, so the objective is said to the coordinator, which
/// plans a task toward it with the goal on it, as it plans any task (its countdown and Hold included).
pub fn coordinator_goal_of(on_goal: Rc<dyn Fn(&str)>) -> ComposerCommand {
    let t = &words().app.conversation.composer_commands.goal;
    let mut command = ComposerCommand::new(
        "goal",
        t.task.to_owned(),
        "goal",
        Rc::new(move |words: &str| {
            if !words.trim().is_empty() {
                on_goal(&format!("/goal {}", words.trim()));
            }
        }),
    );
    command.takes = Some(t.takes(false));
    command.detail = Some(CommandDetail {
        title: t.title.to_owned(),
        now: t.new_task.to_owned(),
        body: None,
        note: Some(t.task_what(GOAL_ROUNDS)),
    });
    command.action = Some(Rc::new(|said: &str| {
        (!said.trim().is_empty()).then(|| {
            words()
                .app
                .conversation
                .composer_commands
                .goal
                .start
                .to_owned()
        })
    }));
    command
}

/// `/compact`, where the conversation has a context to compact, said as full as it is.
pub fn compact_command_of(
    session: Option<&SessionSummary>,
    on_compact: Rc<dyn Fn()>,
) -> Option<ComposerCommand> {
    let context = session?.context.as_ref()?;
    let (used, size): (f64, f64) = (context.used.into(), context.size.into());
    if size <= 0.0 {
        return None;
    }
    let t = &words().app.conversation.composer_commands.compact;
    let mut command = ComposerCommand::new(
        "compact",
        t.does.to_owned(),
        "compress",
        Rc::new(move |_| on_compact()),
    );
    command.now = Some(t.full((used / size * 100.0).round()));
    Some(command)
}

/// `/interrupt`, while the agent is at work.
pub fn interrupt_command_of(
    busy: bool,
    owner: &str,
    on_interrupt: Rc<dyn Fn()>,
) -> Option<ComposerCommand> {
    busy.then(|| {
        ComposerCommand::new(
            "interrupt",
            words()
                .app
                .conversation
                .composer_commands
                .interrupt
                .does(owner),
            "square",
            Rc::new(move |_| on_interrupt()),
        )
    })
}

/// A command that takes nothing: done as it is picked.
pub fn press_of(
    name: &str,
    does: &str,
    icon: &'static str,
    run: Rc<dyn Fn()>,
    now: Option<&str>,
) -> ComposerCommand {
    let mut command = ComposerCommand::new(name, does.to_owned(), icon, Rc::new(move |_| run()));
    command.now = now.map(str::to_owned);
    command
}

/// `/rename`, with the new title after it.
pub fn rename_command_of(on_rename: Rc<dyn Fn(&str)>) -> ComposerCommand {
    let t = &words().app.conversation.composer_commands.rename;
    let mut command = ComposerCommand::new(
        "rename",
        t.does.to_owned(),
        "pencil",
        Rc::new(move |words: &str| {
            if !words.is_empty() {
                on_rename(words);
            }
        }),
    );
    command.takes = Some(t.takes.to_owned());
    command.action = Some(Rc::new(|said: &str| {
        (!said.is_empty()).then(|| words_rename().to_owned())
    }));
    command
}

fn words_rename() -> &'static str {
    words().app.conversation.composer_commands.rename.does
}

/// A word for a name to type: lower case, spaces as dashes.
fn typed(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
}

/// Hears the choice picked.
pub type OnModel = Rc<dyn Fn(Choice)>;

/// `/model`: who leads, among every model the agents offer, each to pick; none where they offer none.
pub fn model_command_of(
    known: &[AgentModels],
    owner: &str,
    agents: &[AgentStatus],
    value: Option<&Choice>,
    on_change: OnModel,
) -> Option<ComposerCommand> {
    let t = &words().app.conversation.composer_commands.model;
    let value = value.filter(|_| !agents.is_empty())?;
    let catalog = Rc::new(catalog_of(known, agents, Keeping::default()));
    if catalog.models.is_empty() {
        return None;
    }
    let current = info_of(&catalog, &value.agent_id, value.model.as_deref());
    let effort = effort_name(&catalog, &current.id, value.effort.as_deref())
        .or_else(|| default_effort_of(&catalog, &current));
    let mut counts: HashMap<String, usize> = HashMap::new();
    for info in &catalog.models {
        *counts.entry(typed(&info.name)).or_default() += 1;
    }
    let options = catalog
        .models
        .iter()
        .map(|info| {
            let name = typed(&info.name);
            // The same model from two places is told apart by where it runs.
            let twice = counts.get(&name).is_some_and(|count| *count > 1);
            let name = match &info.route {
                Some(route) if twice => typed(&format!("{} {route}", info.name)),
                _ => name,
            };
            let (catalog, value, on_change) = (catalog.clone(), value.clone(), on_change.clone());
            let key = info.id.clone();
            CommandOption {
                name,
                label: Some(info.name.clone()),
                does: info
                    .route
                    .clone()
                    .or_else(|| info.via.clone())
                    .unwrap_or_default(),
                icon: None,
                now: (info.id == current.id).then(|| t.current.to_owned()),
                run: Some(Rc::new(move || {
                    let (agent_id, model) = choice_of(&key);
                    let kept = value.effort.clone().filter(|effort| {
                        agent_id == value.agent_id && offers_effort(&catalog, &key, Some(effort))
                    });
                    on_change(Choice {
                        effort: catalog.defaults.get(&key).cloned().or(kept),
                        agent_id,
                        model,
                    })
                })),
                fill: None,
            }
        })
        .collect();
    let mut command = ComposerCommand::new("model", t.does(owner), "agents", Rc::new(|_| {}));
    command.now = Some(match effort {
        None => current.name.clone(),
        Some(effort) => format!("{} · {effort}", current.name),
    });
    command.takes = Some(t.takes.to_owned());
    command.options = Some(options);
    Some(command)
}

/// `/run`: the project as it runs by default, or with several ways to run it, each to pick.
pub fn run_command_of(runnables: &[Runnable], on_run: RunWith) -> ComposerCommand {
    let t = &words().app.conversation.composer_commands.run;
    let named = runnables.iter().any(|one| !one.own);
    if !named {
        let run = Rc::new(move |_: &str| on_run(None));
        let mut command = ComposerCommand::new("run", t.does.to_owned(), "play", run);
        command.now = runnables.first().map(|one| one.command.clone());
        return command;
    }
    let options = runnables
        .iter()
        .map(|one| {
            let name = one.name.clone().unwrap_or_else(|| {
                if one.own {
                    one.repository.clone()
                } else {
                    one.command.clone()
                }
            });
            let (on_run, id) = (on_run.clone(), one.id.clone());
            CommandOption {
                name: typed(&name),
                label: one.name.clone(),
                does: if one.own {
                    t.own(&one.repository)
                } else {
                    one.command.clone()
                },
                icon: Some("play"),
                now: None,
                run: Some(Rc::new(move || on_run(Some(&id)))),
                fill: None,
            }
        })
        .collect();
    let mut command = ComposerCommand::new("run", t.does.to_owned(), "play", Rc::new(|_| {}));
    command.takes = Some(t.takes.to_owned());
    command.options = Some(options);
    command
}

/// `/aside`, with what to ask on the side.
pub fn aside_command_of(on_ask: Rc<dyn Fn(&str)>) -> ComposerCommand {
    let t = &words().app.conversation.composer_commands.aside;
    let mut command = ComposerCommand::new(
        "aside",
        t.does.to_owned(),
        "comment",
        Rc::new(move |words: &str| {
            if !words.is_empty() {
                on_ask(words);
            }
        }),
    );
    command.takes = Some(t.takes.to_owned());
    command.action = Some(Rc::new(|said: &str| {
        (!said.is_empty()).then(|| {
            words()
                .app
                .conversation
                .composer_commands
                .aside
                .start
                .to_owned()
        })
    }));
    command
}

/// The commands there are, without those that can't be done now.
pub fn commands_of(commands: Vec<Option<ComposerCommand>>) -> Vec<ComposerCommand> {
    commands.into_iter().flatten().collect()
}
