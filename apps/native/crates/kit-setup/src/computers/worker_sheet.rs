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
use althar_words::{
    args::{Machine, WorkerAtOnce},
    types::ComputersText,
    words,
};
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
use crate::{AgentsAtOnce, AgentsAtOnceProps};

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
            one.glyph(BrandMark::new(mark).size(13.))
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
                // The web never cuts it: `text-overflow` acts on a line that can't break, and the chip's words break
                // anywhere. GPUI would cut them on their first line.
                .child(
                    Code::el(worker.id.clone())
                        .class(&STYLES, "id")
                        .style("text-overflow", "clip"),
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
                let said = t.at_once(&worker.name);
                let machine = Machine {
                    count: f64::from(at_once.machine.count),
                    memory: at_once.machine.memory,
                    cores: at_once.machine.cores,
                };
                let of = WorkerAtOnce {
                    count: machine.count,
                };
                let mut row = AgentsAtOnce::new(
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
                )
                .mark(said.mark(&of), {
                    let said = said.clone();
                    move |n| said.value(f64::from(n), &of)
                })
                .note(move |n| said.note(f64::from(n), &machine));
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
                // On the button itself: `.foot .danger` draws its line in the danger colour, which the button draws.
                .element(remove.class(&TILES, "danger")),
        );

        let mut sheet = el(&TILES, "opened").child(detail(
            &id,
            (&worker.name, t.worker),
            t.computers,
            Some(self.on_back),
            vec![body.into_any_element()],
            window,
            cx,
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
                            el(&STYLES, "address")
                                .style("flex", "1")
                                .style("min-width", "0")
                                .styling(
                                    Field::new(sub(id, "paste"))
                                        .aria_label(steps.paste)
                                        .placeholder(steps.paste_hint)
                                        .default_value(kept.clone())
                                        // Sent, the code goes from it.
                                        .given_again_on(kept.clone())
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

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui_kit::{Role, Styled as _, TestAppContext, VisualTestContext, div, px, size};
    use serde_json::json;

    use super::{
        super::overview::{ComputerWorkers, ComputerWorkspace, Computers, UNINSTALL},
        *,
    };
    use crate::harness::{app, click, frame, named, of_role, open, painted, press};

    /// The web tests' `ADDED`: a worker free, set up by its workspace, one agent signed in and one not.
    fn added() -> serde_json::Value {
        json!({
            "id": "wrk_box",
            "name": "build-box",
            "kind": "Linux · x64 · 8 cores",
            "state": "free",
            "tasks": [],
            "atOnce": { "count": 3, "own": false, "machine": { "count": 3, "memory": 16, "cores": 8 } },
            "memoryFree": "12.4 GB",
            "diskFree": "74 GB",
            "managed": true,
            "reachable": true,
            "projects": [],
            "projectIds": [],
            "agents": [
                { "id": "claude-code", "name": "Claude Code", "mark": "claude-code", "signedIn": true },
                { "id": "codex", "name": "Codex", "mark": "codex", "signedIn": false }
            ]
        })
    }

    /// `added`, with what the change gives.
    fn with(change: serde_json::Value) -> serde_json::Value {
        let mut worker = added();
        for (key, value) in change.as_object().expect("a change") {
            worker[key] = value.clone();
        }
        worker
    }

    fn unreached() -> serde_json::Value {
        json!({
            "title": "build-box can’t reach This Mac",
            "line": "It’s on another network, 10.0.4.x, without Tailscale.",
            "ways": [{
                "title": "Install Tailscale on build-box",
                "body": "Signed in to the same tailnet as This Mac.",
                "command": "curl -fsSL https://tailscale.com/install.sh | sh"
            }],
            "tried": []
        })
    }

    /// A worker and the projects picked for it.
    type Picks = (String, Vec<String>);

    /// What the web tests' `sheet` hears.
    #[derive(Clone, Default)]
    struct Heard {
        removed: Rc<RefCell<Vec<String>>>,
        reached: Rc<RefCell<Vec<String>>>,
        projects: Rc<RefCell<Vec<Picks>>>,
        signs: Rc<RefCell<Vec<(String, String)>>>,
        pasted: Rc<RefCell<Vec<String>>>,
        cancelled: Rc<RefCell<usize>>,
        opened: Rc<RefCell<Vec<String>>>,
    }

    /// What the sheet is given besides the worker.
    #[derive(Clone, Default)]
    struct Given {
        /// The list alone, rather than the worker opened out.
        closed: bool,
        projects: bool,
        sign_in: bool,
        signing: Option<Rc<RefCell<serde_json::Value>>>,
    }

    fn sheet<'a>(
        app: &'a mut TestAppContext,
        worker: serde_json::Value,
        given: Given,
        heard: &Heard,
    ) -> &'a mut VisualTestContext {
        let heard = heard.clone();
        let cx = open(app, move |_, _| {
            let h = heard.clone();
            let mut calls = ComputerCalls {
                on_open: Some(Rc::new(|_, _, _| {})),
                on_add: Some(Rc::new(|_, _| {})),
                on_remove: Some(Rc::new(move |id, _, _| {
                    h.removed.borrow_mut().push(id.to_string())
                })),
                ..ComputerCalls::default()
            };
            let h = heard.clone();
            calls.on_reach = Some(Rc::new(move |id, _, _| {
                h.reached.borrow_mut().push(id.to_string())
            }));
            if given.projects {
                let h = heard.clone();
                calls.on_projects = Some(Rc::new(move |id, projects, _, _| {
                    h.projects
                        .borrow_mut()
                        .push((id.to_string(), projects.to_vec()))
                }));
            }
            if given.sign_in {
                let h = heard.clone();
                calls.on_sign_in = Some(Rc::new(move |id, agent, _, _| {
                    h.signs
                        .borrow_mut()
                        .push((id.to_string(), agent.to_string()))
                }));
                let h = heard.clone();
                calls.on_paste = Some(Rc::new(move |code, _, _| {
                    h.pasted.borrow_mut().push(code.to_string())
                }));
                let h = heard.clone();
                calls.on_cancel_sign_in = Some(Rc::new(move |_, _| *h.cancelled.borrow_mut() += 1));
                let h = heard.clone();
                calls.on_open_link = Some(Rc::new(move |link, _, _| {
                    h.opened.borrow_mut().push(link.to_string())
                }));
            }
            let signing = given.signing.as_ref().map(|step| {
                serde_json::from_value::<WorkerSignInView>(json!({
                    "workerId": "wrk_box", "agent": "codex", "step": step.borrow().clone()
                }))
                .expect("a sign-in")
            });
            let computers = Computers::new(
                "computers",
                ComputerWorkspace {
                    name: "This Mac".into(),
                    ..ComputerWorkspace::default()
                },
                Some(ComputerWorkers {
                    enabled: true,
                    list: vec![serde_json::from_value(worker.clone()).expect("a worker")],
                }),
            )
            .opened((!given.closed).then(|| "wrk_box".to_string()))
            .all_projects(
                serde_json::from_value(json!([
                    { "id": "proj_m", "name": "kestrel" },
                    { "id": "proj_s", "name": "site" }
                ]))
                .expect("projects"),
            )
            .signing_in(signing)
            .calls(calls);
            div().w(px(760.)).child(computers).into_any_element()
        });
        cx.simulate_resize(size(px(900.), px(2400.)));
        frame(cx);
        frame(cx);
        cx
    }

    /// What is painted, its spaces aside, as a long line wraps anywhere.
    fn solid(words: &str) -> String {
        words.split_whitespace().collect()
    }

    fn reads(cx: &mut VisualTestContext, words: &str) {
        let said = painted(cx);
        assert!(
            solid(&said).contains(&solid(words)),
            "no {words:?} in {said:?}"
        );
    }

    fn unread(cx: &mut VisualTestContext, words: &str) {
        let said = painted(cx);
        assert!(
            !solid(&said).contains(&solid(words)),
            "{words:?} in {said:?}"
        );
    }

    #[test]
    fn says_one_that_never_connected_apart_from_one_gone_offline_with_check_again() {
        let never = with(json!({
            "state": "offline", "memoryFree": null, "diskFree": null,
            "away": { "never": true, "line": "Can’t reach This Mac", "reach": unreached() }
        }));
        let mut app_ = app();
        let closed = Given {
            closed: true,
            ..Given::default()
        };
        let cx = sheet(&mut app_, never.clone(), closed, &Heard::default());
        reads(cx, "Never connected");
        reads(cx, "Can’t reach This Mac");
        let heard = Heard::default();
        let mut app_ = app();
        let cx = sheet(&mut app_, never, Given::default(), &heard);
        assert!(named(cx, Role::Region, "build-box can’t reach This Mac").is_some());
        press("Check again", cx);
        assert_eq!(*heard.reached.borrow(), ["wrk_box"]);
    }

    #[test]
    fn says_offline_and_since_when_and_no_strip_once_it_is_back() {
        let gone = with(json!({ "state": "offline", "away": { "line": "Since 09:41" } }));
        let mut app_ = app();
        let closed = Given {
            closed: true,
            ..Given::default()
        };
        let cx = sheet(&mut app_, gone, closed, &Heard::default());
        reads(cx, "Offline");
        reads(cx, "Since 09:41");
        let back = with(json!({ "away": { "never": true, "reach": unreached() } }));
        let mut app_ = app();
        let cx = sheet(&mut app_, back, Given::default(), &Heard::default());
        assert!(named(cx, Role::Region, "build-box can’t reach This Mac").is_none());
    }

    #[test]
    fn says_how_many_of_its_agents_work_at_once_of_the_worker_by_its_name() {
        let worker = with(json!({
            "atOnce": { "count": 4, "own": false, "machine": { "count": 4, "memory": 16, "cores": 10 } }
        }));
        let mut app_ = app();
        let cx = sheet(&mut app_, worker, Given::default(), &Heard::default());
        let said = words().kit.setup.computers.at_once("build-box");
        let machine = Machine {
            count: 4.,
            memory: 16.,
            cores: 10.,
        };
        reads(cx, &said.note(4., &machine));
        let value = said.value(4., &WorkerAtOnce { count: 4. });
        assert!(
            (cx.update(|window, _| althar_kit::observe::dom(window))
                .iter())
            .flat_map(|one| &one.attrs)
            .any(|(name, said)| name == "aria-valuetext" && *said == value)
        );
    }

    #[test]
    fn picks_its_projects_and_signs_an_agent_in_that_isnt() {
        let heard = Heard::default();
        let mut app_ = app();
        let given = Given {
            projects: true,
            sign_in: true,
            ..Given::default()
        };
        let cx = sheet(&mut app_, added(), given, &heard);
        reads(
            cx,
            "Pick the projects it works on. It takes no tasks until one is picked.",
        );
        let site = named(cx, Role::CheckBox, "site").expect("site");
        click(site.bounds.center(), cx);
        assert_eq!(
            *heard.projects.borrow(),
            [("wrk_box".to_string(), vec!["proj_s".to_string()])]
        );
        reads(cx, "Signed in");
        press("Sign in on this worker", cx);
        assert_eq!(
            *heard.signs.borrow(),
            [("wrk_box".to_string(), "codex".to_string())]
        );
    }

    #[test]
    fn names_its_projects_where_this_connection_cant_pick_them() {
        let worker = with(json!({ "projects": ["kestrel"], "projectIds": ["proj_m"] }));
        let mut app_ = app();
        let cx = sheet(&mut app_, worker, Given::default(), &Heard::default());
        assert!(of_role(cx, Role::CheckBox).is_empty());
        reads(cx, "kestrel");
    }

    #[test]
    fn says_each_step_of_a_sign_in() {
        let step = Rc::new(RefCell::new(json!({ "kind": "starting" })));
        let heard = Heard::default();
        let mut app_ = app();
        let given = Given {
            sign_in: true,
            signing: Some(step.clone()),
            ..Given::default()
        };
        let cx = sheet(&mut app_, added(), given, &heard);
        reads(cx, "Starting its sign-in…");
        let at = |next: serde_json::Value, cx: &mut VisualTestContext| {
            *step.borrow_mut() = next;
            cx.update(|window, _| window.refresh());
            frame(cx);
            frame(cx);
        };
        let device = "https://auth.openai.com/codex/device";
        at(
            json!({ "kind": "code", "code": "K7QF-2MXD", "page": device }),
            cx,
        );
        reads(cx, "Enter this code at auth.openai.com/codex/device");
        press("Open the page", cx);
        assert_eq!(*heard.opened.borrow(), [device]);
        at(
            json!({
                "kind": "browser", "link": "https://claude.ai/oauth", "paste": true,
                "refused": "That code didn’t work."
            }),
            cx,
        );
        press("Open the page", cx);
        assert_eq!(
            heard.opened.borrow().last().map(String::as_str),
            Some("https://claude.ai/oauth")
        );
        reads(cx, "That code didn’t work.");
        let field = named(cx, Role::TextInput, "Code from the page").expect("the code's field");
        click(field.bounds.center(), cx);
        cx.simulate_input(" abc123 ");
        frame(cx);
        press("Continue", cx);
        assert_eq!(*heard.pasted.borrow(), ["abc123"]);
        // The code is let go of as it is sent, on the page as in what is kept.
        frame(cx);
        let field = named(cx, Role::TextInput, "Code from the page").expect("the code's field");
        assert_eq!(field.node.value().unwrap_or_default(), "");
        press("Cancel", cx);
        assert_eq!(*heard.cancelled.borrow(), 1);
        at(
            json!({ "kind": "failed", "message": "The worker couldn’t be reached over SSH." }),
            cx,
        );
        reads(cx, "The worker couldn’t be reached over SSH.");
        assert!(named(cx, Role::Button, "Cancel").is_none());
    }

    #[test]
    fn says_to_sign_in_on_the_worker_itself_where_this_window_cant_reach_it() {
        let mut app_ = app();
        let given = Given {
            sign_in: true,
            ..Given::default()
        };
        let worker = with(json!({ "reachable": false }));
        let cx = sheet(&mut app_, worker, given, &Heard::default());
        assert!(named(cx, Role::Button, "Sign in on this worker").is_none());
        reads(
            cx,
            "Sign in on the worker itself: this window can’t reach it over SSH.",
        );
    }

    /// The dialog that asks before it is taken out, opened.
    fn ask(cx: &mut VisualTestContext) {
        press("Remove build-box", cx);
        assert!(named(cx, Role::Dialog, "Remove build-box?").is_some());
    }

    #[test]
    fn says_at_remove_that_it_takes_itself_off_its_computer_and_offline_the_line_that_does_it_now()
    {
        let heard = Heard::default();
        let mut app_ = app();
        let cx = sheet(&mut app_, added(), Given::default(), &heard);
        ask(cx);
        reads(
            cx,
            "takes itself off its computer: its service, its checkouts and its releases",
        );
        unread(cx, UNINSTALL);
        press("Remove", cx);
        assert_eq!(*heard.removed.borrow(), ["wrk_box"]);

        let mut app_ = app();
        let worker = with(json!({ "state": "offline" }));
        let cx = sheet(&mut app_, worker, Given::default(), &Heard::default());
        ask(cx);
        reads(
            cx,
            "It’s offline, so it does that once it next reaches This Mac. To do it now, run this on it:",
        );
        reads(cx, UNINSTALL);
    }

    #[test]
    fn says_only_that_a_worker_set_up_by_hand_gets_no_more_tasks() {
        let mut app_ = app();
        let worker = with(json!({ "managed": false, "state": "offline" }));
        let cx = sheet(&mut app_, worker, Given::default(), &Heard::default());
        ask(cx);
        reads(cx, "its key isn’t accepted again");
        unread(cx, UNINSTALL);
    }
}
