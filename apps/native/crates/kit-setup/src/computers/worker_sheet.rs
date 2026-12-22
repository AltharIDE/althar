//! `setup/Computers/Computers`' `WorkerSheet`: a worker opened out, where it stands and what it has free beside what it
//! is; its agents, each signed in or not, and an agent's sign-in under way; taking it out apart at the foot, asked in a
//! dialog first.

use crate::setup_walk::as_code_shows;
use std::rc::Rc;

use althar_kit::{
    css::{El, el},
    foundations::BrandMark,
    primitives::{
        Button, ButtonVariant, CheckItem, CheckList, Code, CopyButton, Dialog, Field, LinkButton,
        Problem, ProblemSize, Spinner, SpinnerSize, WorkerState,
    },
};
use althar_words::{types::ComputersText, words};
use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Window,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use super::{
    overview::{
        CHECK_NOW, ComputerAgent, ComputerCalls, ComputerWorker, ProjectPick, TILES, Then,
        UNINSTALL, detail, fact, free, standing, sub, updating,
    },
    worker_reach_strip::{STYLES, WorkerReachStrip, line_to_run},
    worker_update::fleet_update,
    worker_update_strip::WorkerUpdateStrip,
};
use crate::AgentsAtOnceProps;

/// The steps of an agent's sign-in on a worker.
#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SignInStep {
    Starting,
    /// Its own program, downloading to the worker before its sign-in starts.
    Getting {
        percent: f64,
    },
    /// Its sign-in is its own command: the line that runs it on the worker, for a terminal here, then Check.
    Terminal {
        command: String,
        #[serde(default)]
        checking: Option<bool>,
        #[serde(default)]
        not_yet: Option<bool>,
    },
    Code {
        code: String,
        page: String,
    },
    Browser {
        #[serde(default)]
        link: Option<String>,
        #[serde(default)]
        paste: bool,
        #[serde(default)]
        refused: Option<String>,
    },
    Failed {
        message: String,
    },
}

/// An agent's sign-in under way on a worker.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerSignInView {
    pub worker_id: String,
    pub agent: String,
    pub step: SignInStep,
}

/// An agent's name with its mark, where it has one.
fn inline(agent: &ComputerAgent) -> El {
    el(&STYLES, "inline")
        .tag("span")
        .when_some(agent.mark, |one, mark| {
            one.element(BrandMark::new(mark).size(13.))
        })
        .text(agent.name.clone())
}

/// Where this window can't run a worker's check: that it runs again by itself, and the line that runs it now, to copy.
pub(super) fn check_on_it(id: &ElementId, t: &ComputersText) -> El {
    el(&STYLES, "leftToDo")
        .tag("span")
        .child(el(&STYLES, "addressHint").tag("span").text(t.checks_itself))
        .child(line_to_run(&sub(id, "check-now"), CHECK_NOW))
}

fn problem(id: ElementId, words: impl Into<SharedString>) -> Problem {
    Problem::new(id, words.into()).size(ProblemSize::Small)
}

/// A worker opened out: where it stands and what it has free beside what it is; taking it out apart at the foot.
#[derive(IntoElement)]
pub struct WorkerSheet {
    id: ElementId,
    worker: ComputerWorker,
    workspace: String,
    newest: Option<String>,
    all_projects: Vec<ProjectPick>,
    signing_in: Option<WorkerSignInView>,
    can_remove: bool,
    calls: ComputerCalls,
    on_back: Then,
}

impl WorkerSheet {
    #[allow(clippy::too_many_arguments, reason = "the web's own props")]
    pub fn new(
        id: impl Into<ElementId>,
        worker: ComputerWorker,
        workspace: String,
        newest: Option<String>,
        all_projects: Vec<ProjectPick>,
        signing_in: Option<WorkerSignInView>,
        can_remove: bool,
        calls: ComputerCalls,
        on_back: Then,
    ) -> WorkerSheet {
        WorkerSheet {
            id: id.into(),
            worker,
            workspace,
            newest,
            all_projects,
            signing_in,
            can_remove,
            calls,
            on_back,
        }
    }
}

impl RenderOnce for WorkerSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.setup.computers;
        let wu = words().kit.setup.worker_update;
        let id = self.id;
        let worker = self.worker;
        let workspace = self.workspace;
        let calls = self.calls;
        // Its projects are picked here where its workspace set it up and this connection may; else named, as its
        // operator gave them.
        let picking = worker.managed == Some(true)
            && calls.on_projects.is_some()
            && !self.all_projects.is_empty();
        let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| false);
        let is_asking = *asking.read(cx);
        // Online, the tasks at work there; offline, the one it went offline during, said in its line already.
        let tasks = if worker.state == WorkerState::Offline {
            Vec::new()
        } else {
            worker.tasks.clone()
        };
        // A worker at work keeps its tasks: taking it out under them would leave them without their checkouts. So
        // does one gone offline during a task, until it says that work stopped.
        let working = worker.state == WorkerState::Working || worker.in_use == Some(true);
        let stranded = !working && worker.stranded == Some(true);
        let why: Option<String> = if !self.can_remove {
            Some(
                calls
                    .kept
                    .clone()
                    .unwrap_or_else(|| t.remove_elsewhere(&workspace)),
            )
        } else if working {
            Some(t.remove_later.to_string())
        } else if stranded {
            Some(t.remove_stranded.to_string())
        } else {
            None
        };
        let update = fleet_update(&updating(std::slice::from_ref(&worker)));
        // Its check runs from here over the SSH address it was set up at; else, where its workspace set it up, it says
        // what runs it.
        let checks = calls.on_check_worker.is_some()
            && worker.reachable == Some(true)
            && worker.state != WorkerState::Offline;
        let check_worker: Option<Then> = calls.on_check_worker.clone().map(|on| {
            let worker_id = worker.id.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| on(&worker_id, window, cx)) as Then
        });
        let check: Option<Then> = check_worker.clone().filter(|_| checks);

        // The strips at its head.
        let mut body = el(&STYLES, "body");
        if let Some(fleet) = update {
            let mut strip = WorkerUpdateStrip::new(sub(&id, "update"), fleet);
            if let Some(on) = calls.on_update.clone() {
                strip = strip.on_update(move |ids, window, cx| on(ids, window, cx));
            }
            if let Some(on) = calls.on_cancel_update.clone() {
                strip = strip.on_cancel(move |one, window, cx| on(one, window, cx));
            }
            if let Some(on) = calls.on_update_anyway.clone() {
                strip = strip.on_anyway(move |ids, window, cx| on(ids, window, cx));
            }
            body = body.element(strip);
        }
        if worker.state == WorkerState::Offline
            && let Some(reach) = worker.away.as_ref().and_then(|away| away.reach.clone())
        {
            let mut strip = WorkerReachStrip::new(sub(&id, "reach"), reach);
            if let Some(on) = calls.on_reach.clone() {
                let worker_id = worker.id.clone();
                strip = strip.on_check(move |window, cx| on(&worker_id, window, cx));
            }
            body = body.element(strip);
        }

        // Its facts.
        let (standing_el, _) = standing(&worker, &t);
        let mut facts = el(&STYLES, "facts").child(fact(
            t.facts.computer,
            El::new().text(worker.kind.clone().unwrap_or_else(|| t.unknown.to_string())),
        ));
        if let Some(release) = &worker.release {
            let newer = self
                .newest
                .as_ref()
                .filter(|newest| *newest != release && worker.update.is_some());
            facts = facts.child(fact(
                wu.release,
                el(&STYLES, "releaseFact")
                    .tag("span")
                    .text(release.clone())
                    .when_some(newer, |one, newest| {
                        one.child(el(&STYLES, "factNote").tag("span").text(wu.out(newest)))
                    }),
            ));
        }
        if let Some(unready) = &worker.unready {
            let again: Option<El> =
                if checks {
                    let checking = unready.checking == Some(true);
                    let mut link = LinkButton::new(
                        sub(&id, "unready-check"),
                        if checking {
                            t.checking_again
                        } else {
                            t.check_again
                        },
                    )
                    .disabled(checking);
                    if let Some(on) = check.clone() {
                        link = link.on_click(move |_, window, cx| on(window, cx));
                    }
                    Some(el(&STYLES, "signInRow").tag("span").element(link).when(
                        !checking,
                        |row| {
                            row.when_some(unready.note.clone(), |row, note| {
                                row.child(el(&STYLES, "checkNote").tag("span").text(note))
                            })
                        },
                    ))
                } else if worker.managed == Some(true) {
                    Some(check_on_it(&sub(&id, "unready"), &t))
                } else {
                    None
                };
            facts = facts.child(fact(
                t.facts.ready,
                el(&STYLES, "stopped")
                    .tag("span")
                    .element(problem(sub(&id, "unready-title"), unready.title.clone()))
                    .when_some(unready.body.clone(), |one, body| {
                        one.child(el(&STYLES, "addressHint").tag("span").text(body))
                    })
                    .when_some(unready.command.as_deref(), |one, command| {
                        one.child(line_to_run(&sub(&id, "unready-line"), command))
                    })
                    .when_some(again, |one, again| one.child(again)),
            ));
        }
        if let Some(cant) = worker.cant_fetch.as_ref().filter(|cant| !cant.is_empty()) {
            let mut rows = el(&STYLES, "agentRows").tag("span");
            for (index, refused) in cant.iter().enumerate() {
                let row = sub(&id, format!("cant-{index}"));
                let signs = refused.sign_in.clone().unwrap_or_default();
                rows =
                    rows.child(
                        el(&STYLES, "stopped")
                            .tag("span")
                            .element(problem(
                                sub(&row, "title"),
                                t.cant_fetch(&refused.repository, refused.host.as_deref()),
                            ))
                            .child(
                                el(&STYLES, "addressHint")
                                    .tag("span")
                                    .text(refused.problem.clone()),
                            )
                            .child(el(&STYLES, "addressHint").tag("span").text(
                                if signs.is_empty() {
                                    t.sign_in_git_any_how
                                } else {
                                    t.sign_in_git
                                },
                            ))
                            .children(signs.iter().enumerate().map(|(at, command)| {
                                line_to_run(&sub(&row, format!("line-{at}")), command)
                            })),
                    );
            }
            rows = rows.child(
                el(&STYLES, "addressHint")
                    .tag("span")
                    .text(t.fetch_checks_itself),
            );
            facts = facts.child(fact(t.facts.code_host, rows));
        }
        if !tasks.is_empty() {
            let mut list = el(&STYLES, "tasks").tag("span");
            for task in &tasks {
                let said = format!("{} · {}", task.title, task.project);
                list = match calls.on_task.clone() {
                    None => list.child(El::new().tag("span").text(said)),
                    Some(on) => {
                        let task_id = task.id.clone();
                        list.child(
                            el(&STYLES, "taskLink").styling(
                                LinkButton::new(sub(&id, format!("task-{}", task.id)), said)
                                    .on_click(move |_, window, cx| on(&task_id, window, cx)),
                            ),
                        )
                    }
                };
            }
            facts = facts.child(fact(t.at_work, list));
        }
        facts = facts.child(fact(
            t.facts.agents,
            if worker.agents.is_empty() {
                El::new().text(t.no_agents)
            } else if worker.agents.iter().any(|agent| agent.signed_in.is_some()) {
                agents(
                    &sub(&id, "agents"),
                    &worker,
                    &calls,
                    self.signing_in.as_ref(),
                    check.clone(),
                    &t,
                    window,
                    cx,
                )
            } else {
                el(&STYLES, "marks")
                    .tag("span")
                    .children(worker.agents.iter().map(inline))
            },
        ));
        facts = facts.child(fact(t.facts.projects, {
            if picking {
                let items: Vec<CheckItem> = self
                    .all_projects
                    .iter()
                    .map(|project| CheckItem {
                        id: project.id.clone().into(),
                        label: project.name.clone().into(),
                    })
                    .collect();
                let value: Vec<SharedString> = worker
                    .project_ids
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .map(SharedString::from)
                    .collect();
                let mut list =
                    CheckList::new(sub(&id, "projects"), items, value).label(t.facts.projects);
                if let Some(on) = calls.on_projects.clone() {
                    let worker_id = worker.id.clone();
                    list = list.on_change(move |ids, window, cx| {
                        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
                        on(&worker_id, &ids, window, cx);
                    });
                }
                el(&STYLES, "agentRows")
                    .when(
                        worker.project_ids.as_ref().is_none_or(Vec::is_empty),
                        |rows| {
                            rows.child(el(&STYLES, "addressHint").tag("span").text(t.pick_projects))
                        },
                    )
                    .child(el(&STYLES, "projectsPick").element(list))
            } else if worker.projects.is_empty() {
                El::new().text(t.no_projects)
            } else {
                let names: Vec<&str> = worker.projects.iter().map(String::as_str).collect();
                El::new().text(t.project_names(&names))
            }
        }));
        facts = facts.child(fact(
            t.facts.id,
            el(&STYLES, "inline")
                .tag("span")
                .child(
                    el(&STYLES, "id")
                        .tag("code")
                        .styling(Code::new().child(worker.id.clone())),
                )
                .element(CopyButton::new(sub(&id, "copy-id"), worker.id.clone()).ghost(true))
                .child(El::new().tag("span")),
        ));
        let (free_el, _) =
            free(&worker, &t).map_or((None, String::new()), |(el, said)| (Some(el), said));
        let glance = el(&TILES, "sheet").class(&STYLES, "sheetGlance").child(
            el(&STYLES, "sheetReadings")
                .child(standing_el)
                .when_some(free_el, |readings, free| readings.child(free)),
        );
        body = body.child(glance.child(facts));

        // Its Agents at once, or the line on an older release.
        let settings = el(&TILES, "sheet").class(&STYLES, "settings");
        body = body.child(match worker.at_once {
            None => settings.child(el(&STYLES, "line").tag("span").text(t.one_at_a_time)),
            Some(at_once) => {
                let on_at_once = calls.on_at_once.clone();
                let worker_id = worker.id.clone();
                let mut row = super::worker_at_once::WorkerAtOnce::new(
                    sub(&id, "at-once"),
                    AgentsAtOnceProps {
                        count: at_once.count,
                        own: Some(at_once.own),
                        machine: at_once.machine,
                        most: 16,
                        fewer: None,
                        compact: false,
                        disabled: on_at_once.is_none(),
                    },
                    t.at_once(&worker.name),
                );
                if let Some(on) = on_at_once {
                    row = row.on_change(move |count, window, cx| on(&worker_id, count, window, cx));
                }
                settings.element(row)
            }
        });

        // Taking it out, at the foot.
        let ask = asking.clone();
        let mut remove = LinkButton::new(sub(&id, "remove"), t.remove(&worker.name))
            .disabled(why.is_some())
            .on_click(move |_, window, cx| {
                ask.update(cx, |asking, _| *asking = true);
                window.refresh();
            });
        if why.is_some() {
            remove = remove.disabled(true);
        }
        body = body.child(
            el(&TILES, "foot")
                .class(&STYLES, "foot")
                .when_some(why, |foot, why| {
                    foot.child(el(&STYLES, "line").tag("span").text(why))
                })
                .child(el(&TILES, "danger").styling(remove)),
        );

        let mut sheet = el(&TILES, "opened").child(detail(
            &id,
            &worker.name,
            t.computers,
            t.worker,
            Some(self.on_back),
            vec![body.into_any_element()],
        ));
        if is_asking {
            let close = {
                let asking = asking.clone();
                move |window: &mut Window, cx: &mut App| {
                    asking.update(cx, |asking, _| *asking = false);
                    window.refresh();
                }
            };
            let confirm = {
                let (asking, on_remove, worker_id) =
                    (asking.clone(), calls.on_remove.clone(), worker.id.clone());
                move |window: &mut Window, cx: &mut App| {
                    asking.update(cx, |asking, _| *asking = false);
                    if let Some(on_remove) = &on_remove {
                        on_remove(&worker_id, window, cx);
                    }
                    window.refresh();
                }
            };
            let dialog = Dialog::new(
                sub(&id, "remove-dialog"),
                t.remove_title(&worker.name),
                close.clone(),
            )
            .description(if worker.managed == Some(true) {
                t.remove_off(&workspace)
            } else {
                t.remove_note(&workspace)
            })
            .actions([
                Button::new(sub(&id, "remove-cancel"), t.cancel)
                    .on_click(move |_, window, cx| close(window, cx))
                    .into_any_element(),
                Button::new(sub(&id, "remove-confirm"), t.remove_confirm)
                    .variant(ButtonVariant::Danger)
                    .on_click(move |_, window, cx| confirm(window, cx))
                    .into_any_element(),
            ])
            .child(el(&STYLES, "leftToDo").when(
                worker.managed == Some(true) && worker.state == WorkerState::Offline,
                |left| {
                    left.child(
                        el(&STYLES, "addressHint")
                            .tag("span")
                            .text(t.remove_offline(&workspace)),
                    )
                    .child(line_to_run(&sub(&id, "uninstall"), UNINSTALL))
                },
            ));
            sheet = sheet.element(dialog);
        }
        sheet
    }
}

/// A worker's agents, each signed in or not, with Sign in; one signed in that couldn't start, with why in its own
/// words, Sign in again and Check again; the sign-in under way under its agent.
#[allow(clippy::too_many_arguments, reason = "the web's own props")]
fn agents(
    id: &ElementId,
    worker: &ComputerWorker,
    calls: &ComputerCalls,
    signing_in: Option<&WorkerSignInView>,
    on_check_worker: Option<Then>,
    t: &ComputersText,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let pasted = window.use_keyed_state((id.clone(), "pasted"), cx, |_, _| String::new());
    let can_sign_in = calls.on_sign_in.is_some()
        && worker.reachable == Some(true)
        && worker.state != WorkerState::Offline;
    let sign_in = |agent: String| -> Option<Then> {
        let on = calls.on_sign_in.clone()?;
        let worker_id = worker.id.clone();
        Some(Rc::new(move |window, cx| {
            on(&worker_id, &agent, window, cx)
        }))
    };
    let mut rows = el(&STYLES, "agentRows");
    for agent in &worker.agents {
        let signing = signing_in.filter(|signing| {
            agent
                .id
                .as_ref()
                .is_some_and(|agent_id| *agent_id == signing.agent)
        });
        let row_id = sub(id, format!("agent-{}", agent.name));
        let started_false = agent.started == Some(false);
        let state: El = if agent.unsupported == Some(true) {
            el(&STYLES, "agentState")
                .tag("span")
                .text(t.agent_unavailable)
        } else if agent.signed_in == Some(true) && started_false {
            el(&STYLES, "agentFails")
                .element(problem(sub(&row_id, "fails"), t.agent_could_not_start))
        } else if agent.signed_in == Some(true) {
            el(&STYLES, "agentState").tag("span").text(t.signed_in)
        } else if can_sign_in && agent.id.is_some() && signing.is_none() {
            let on = sign_in(agent.id.clone().unwrap_or_default());
            let mut link = LinkButton::new(sub(&row_id, "sign-in"), t.sign_in_on_worker);
            if let Some(on) = on {
                link = link.on_click(move |_, window, cx| on(window, cx));
            }
            El::new().tag("span").element(link)
        } else {
            el(&STYLES, "agentState").tag("span").text(t.not_signed_in)
        };
        let mut one = el(&STYLES, "agentRows")
            .child(
                el(&STYLES, "agentRow")
                    .tag("span")
                    .child(inline(agent))
                    .child(state),
            )
            .when(
                agent.unsupported != Some(true) && signing.is_none(),
                |one| {
                    one.when_some(agent.provider_names.as_ref(), |one, names| {
                        let names: Vec<&str> = names.iter().map(String::as_str).collect();
                        one.child(
                            el(&STYLES, "addressHint")
                                .tag("span")
                                .text(t.provider_sign_in(&names)),
                        )
                    })
                },
            );
        // Signed in, yet it couldn't start: why, then its sign-in again, or its check again once put right there.
        if agent.unsupported != Some(true)
            && agent.signed_in == Some(true)
            && started_false
            && signing.is_none()
        {
            let mut problem_el = el(&STYLES, "agentProblem")
                .when_some(agent.problem.clone(), |one, why| {
                    one.child(el(&STYLES, "agentWhy").tag("span").text(why))
                });
            let again = can_sign_in && agent.id.is_some();
            if again || on_check_worker.is_some() {
                let mut line = el(&STYLES, "signInRow").tag("span");
                if again && let Some(on) = sign_in(agent.id.clone().unwrap_or_default()) {
                    line = line.element(
                        LinkButton::new(sub(&row_id, "sign-in-again"), t.sign_in_again)
                            .on_click(move |_, window, cx| on(window, cx)),
                    );
                } else if again {
                    line = line.element(LinkButton::new(
                        sub(&row_id, "sign-in-again"),
                        t.sign_in_again,
                    ));
                }
                if let Some(on) = on_check_worker.clone() {
                    let checking = agent.checking == Some(true);
                    line = line.element(
                        LinkButton::new(
                            sub(&row_id, "check-again"),
                            if checking {
                                t.checking_again
                            } else {
                                t.check_again
                            },
                        )
                        .disabled(checking)
                        .on_click(move |_, window, cx| on(window, cx)),
                    );
                    if !checking && let Some(note) = agent.note.clone() {
                        line = line.child(el(&STYLES, "checkNote").tag("span").text(note));
                    }
                }
                problem_el = problem_el.child(line);
            }
            if on_check_worker.is_none() && worker.managed == Some(true) {
                problem_el = problem_el.child(check_on_it(&row_id, t));
            }
            one = one.child(problem_el);
        }
        if let Some(signing) = signing {
            one = one.child(sign_in_step(
                &row_id, signing, calls, &pasted, t, window, cx,
            ));
        }
        rows = rows.child(one);
    }
    // Out of this window's reach: an agent signed out there, or one that couldn't start, is signed in there.
    if calls.on_sign_in.is_some()
        && worker.reachable != Some(true)
        && worker.agents.iter().any(|agent| {
            agent.signed_in == Some(false)
                || (agent.signed_in == Some(true) && agent.started == Some(false))
        })
    {
        rows = rows.child(el(&STYLES, "addressHint").tag("span").text(t.sign_in_here));
    }
    rows
}

/// An agent's sign-in under way, as its step comes.
fn sign_in_step(
    id: &ElementId,
    signing: &WorkerSignInView,
    calls: &ComputerCalls,
    pasted: &gpui_kit::Entity<String>,
    t: &ComputersText,
    _window: &mut Window,
    cx: &mut App,
) -> El {
    let steps = &t.sign_in_steps;
    let making = |part: &'static str, words: &'static str| {
        el(&STYLES, "making")
            .tag("span")
            .element(Spinner::new(sub(id, part)).size(SpinnerSize::Small))
            .text(words)
    };
    let copy_ghost = |part: &'static str, value: &str| {
        CopyButton::new(sub(id, part), value.to_string()).ghost(true)
    };
    let mut step = el(&STYLES, "signInStep");
    match &signing.step {
        SignInStep::Starting => step = step.child(making("starting", steps.starting)),
        SignInStep::Getting { percent } => {
            step = step.child(
                making("getting", steps.getting).child(
                    el(&STYLES, "percent")
                        .tag("span")
                        .text(steps.percent(*percent)),
                ),
            );
        }
        SignInStep::Terminal {
            command,
            checking,
            not_yet,
        } => {
            let checking = *checking == Some(true);
            step = step
                .child(el(&STYLES, "addressHint").tag("span").text(steps.terminal))
                .child(
                    el(&STYLES, "commandRow")
                        .tag("span")
                        .child(
                            el(&STYLES, "signInCommand")
                                .tag("code")
                                .text(as_code_shows(command)),
                        )
                        .element(copy_ghost("copy-command", command))
                        .child(El::new().tag("span")),
                )
                .child(
                    el(&STYLES, "signInRow")
                        .tag("span")
                        .when_some(calls.on_check_sign_in.clone(), |row, on| {
                            row.element(
                                LinkButton::new(
                                    sub(id, "check-sign-in"),
                                    if checking {
                                        steps.checking
                                    } else {
                                        steps.check
                                    },
                                )
                                .disabled(checking)
                                .on_click(move |_, window, cx| on(window, cx)),
                            )
                        })
                        .when(*not_yet == Some(true), |row| {
                            row.child(el(&STYLES, "agentState").tag("span").text(steps.not_yet))
                        }),
                );
        }
        SignInStep::Code { code, page } => {
            let shown = page.strip_prefix("https://").unwrap_or(page);
            let open = calls.on_open_link.clone();
            let page = page.clone();
            step = step
                .child(
                    el(&STYLES, "addressHint")
                        .tag("span")
                        .text(steps.code(shown)),
                )
                .child(
                    el(&STYLES, "signInRow")
                        .tag("span")
                        .child(el(&STYLES, "signInCode").tag("span").text(code.clone()))
                        .element(copy_ghost("copy-code", code))
                        .child(El::new().tag("span"))
                        .element({
                            let mut link = LinkButton::new(sub(id, "open-page"), steps.open_page);
                            if let Some(open) = open {
                                link = link.on_click(move |_, window, cx| open(&page, window, cx));
                            }
                            link
                        }),
                );
        }
        SignInStep::Browser {
            link,
            paste,
            refused,
        } => {
            step = step.child(el(&STYLES, "addressHint").tag("span").text(steps.browser));
            if let Some(url) = link.clone() {
                let open = calls.on_open_link.clone();
                step = step.child(el(&STYLES, "signInRow").tag("span").element({
                    let mut link = LinkButton::new(sub(id, "open-page"), steps.open_page);
                    if let Some(open) = open {
                        link = link.on_click(move |_, window, cx| open(&url, window, cx));
                    }
                    link
                }));
            }
            if *paste && let Some(on_paste) = calls.on_paste.clone() {
                let kept = pasted.read(cx).clone();
                let typed = pasted.clone();
                let send = {
                    let (pasted, on_paste) = (pasted.clone(), on_paste.clone());
                    move |window: &mut Window, cx: &mut App| {
                        let value = pasted.read(cx).trim().to_string();
                        if value.is_empty() {
                            return;
                        }
                        on_paste(&value, window, cx);
                        pasted.update(cx, |pasted, _| pasted.clear());
                        window.refresh();
                    }
                };
                step = step.child(
                    el(&STYLES, "pasteRow")
                        .child(
                            el(&STYLES, "address").styling(
                                Field::new(sub(id, "paste"))
                                    .aria_label(steps.paste)
                                    .placeholder(steps.paste_hint)
                                    .default_value(kept.clone())
                                    .on_change(move |value, window, cx| {
                                        typed.update(cx, |typed, _| *typed = value.to_string());
                                        window.refresh();
                                    }),
                            ),
                        )
                        .element(
                            Button::new(sub(id, "send"), steps.send)
                                .submit(true)
                                .disabled(kept.trim().is_empty())
                                .on_click(move |_, window, cx| send(window, cx)),
                        ),
                );
            }
            if let Some(refused) = refused.clone() {
                step = step.child(
                    El::new()
                        .tag("span")
                        .element(problem(sub(id, "refused"), refused)),
                );
            }
        }
        SignInStep::Failed { message } => {
            step = step.child(
                El::new()
                    .tag("span")
                    .element(problem(sub(id, "failed"), message.clone())),
            );
        }
    }
    if !matches!(signing.step, SignInStep::Failed { .. })
        && let Some(on) = calls.on_cancel_sign_in.clone()
    {
        step = step.child(
            el(&STYLES, "signInRow").tag("span").element(
                LinkButton::new(sub(id, "cancel-sign-in"), steps.cancel)
                    .on_click(move |_, window, cx| on(window, cx)),
            ),
        );
    }
    step
}
