//! A thread's goal, held to the TypeScript's (packages/runtime/tests/sessions/goalVectors.test.ts): the same moves over the
//! same store, and what is said of one.

mod common;

use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_sessions::goals::command::{GoalCommand, goal_command};
use althar_rt_sessions::goals::rounds::{
    AskingTurn, Reporter, block_goal_after_disconnect, end_goal_round, goal_asked_in,
    goal_report_of, pause_goal, pause_task_goal, report_goal, start_goal_round,
};
use althar_rt_sessions::goals::words::{goal_brief, goal_line};
use althar_rt_sessions::goals::{
    Controlled, GoalLead, GoalSetter, control_goal, goal_launch_choice, read_goal, runnable_goal,
};
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::{GoalControl, ThreadGoal, ThreadGoalStatus};

use common::place::{json, part, read_as, same};
use common::support::home::{Home, SESSION, THREAD, list, text};
use common::support::{Vector, vectors};

fn setter(of: &Json) -> GoalSetter {
    match text(of) {
        "window" => GoalSetter::Window,
        "paired_device" => GoalSetter::PairedDevice,
        "socket" => GoalSetter::Socket,
        other => panic!("{other}"),
    }
}

fn lead_of(of: &Json) -> GoalLead {
    let field = |name: &str| of.text_of(name).map(str::to_owned);
    GoalLead {
        agent_id: field("agentId").unwrap(),
        model: field("model"),
        effort: field("effort"),
    }
}

fn number(of: &Json) -> i64 {
    of.text().parse().unwrap()
}

fn controlled(done: Controlled) -> Json {
    fields! {
        "goal" => json(&done.goal),
        "before" => json(&done.before),
        "changed" => done.changed,
        "taskId" => done.task_id,
        "projectId" => done.project_id,
        "stopping" if done.stopping,
    }
}

fn made(writing: &Writing<'_>, of: &Json) -> Result<Json, ActError> {
    if let Some(control) = of.get("control") {
        let (control, by) = (read_as(control), setter(of.get("by").unwrap()));
        let lead = of.get("lead").map(lead_of);
        let on = of.text_of("on").unwrap_or(THREAD);
        return control_goal(writing, on, &control, by, lead.as_ref()).map(controlled);
    }
    if let Some(why) = of.get("pause") {
        let why = (*why != Json::Null).then(|| text(why));
        return pause_goal(writing, THREAD, why).map(|()| Json::Null);
    }
    if let Some(task) = of.get("pauseTask") {
        return pause_task_goal(writing, text(task)).map(|()| Json::Null);
    }
    if let Some(revision) = of.get("start") {
        let goal = ThreadGoal {
            detail: None,
            objective: String::new(),
            progress: None,
            revision: number(revision),
            round_limit: 1,
            rounds: 0,
            set_by: None,
            status: ThreadGoalStatus::Active,
            waiting: false,
            extra: Default::default(),
        };
        let automatic = of.get("automatic") == Some(&Json::from(true));
        return start_goal_round(writing, THREAD, &goal, automatic).map(Json::from);
    }
    if let Some(revision) = of.get("end") {
        let failure = of.text_of("failure");
        return end_goal_round(writing, THREAD, number(revision), failure).map(|()| Json::Null);
    }
    if let Some(session) = of.get("gone") {
        return block_goal_after_disconnect(writing, THREAD, text(session)).map(|()| Json::Null);
    }
    let by = Reporter {
        thread_id: THREAD.to_owned(),
        session_id: of.text_of("session").unwrap_or(SESSION).to_owned(),
        turn_id: of.text_of("turn").map(str::to_owned),
    };
    let report = goal_report_of(of.get("report").unwrap())?;
    report_goal(writing, &by, &report).map(Json::from)
}

fn failed(error: ActError) -> Json {
    match error {
        ActError::Called { reason, code } => {
            fields! { "failed" => "ApiError", "reason" => reason, "code" => json(&code) }
        }
        ActError::Read(ReadError::Refused { by, words }) => {
            fields! { "failed" => by, "message" => words }
        }
        other => panic!("{other}"),
    }
}

fn now(home: &Home) -> Json {
    let goal = read_goal(&home.beside, THREAD).unwrap();
    let runnable = runnable_goal(&home.beside, THREAD).unwrap();
    let lead = goal_launch_choice(&home.beside, THREAD).unwrap();
    let lead = lead.map(|lead| {
        fields! {
            "agentId" => lead.agent_id,
            "model" if lead.model,
            "effort" if lead.effort,
        }
    });
    fields! { "goal" => json(&goal), "runnable" => runnable.is_some(), "lead" => lead }
}

#[tokio::test]
async fn a_goal_moves_as_the_typescript_moves_it() {
    let moved = vectors("goals.json").into_iter();
    for Vector {
        name,
        input,
        output,
    } in moved.filter(|vector| vector.input.get("moves").is_some())
    {
        let home = Home::of(&input);
        let theirs = list(output.get("answers"));
        let input = home.placed(&input);
        for (at, (step, theirs)) in list(input.get("moves")).iter().zip(theirs).enumerate() {
            let gave = if let Some(statement) = step.text_of("write") {
                home.beside.execute_batch(statement).unwrap();
                Json::Null
            } else {
                let step = step.clone();
                let written = home.ledger.write(None, move |writing| made(writing, &step));
                written.await.unwrap_or_else(failed)
            };
            let mine = fields! { "gave" => gave, "now" => now(&home) };
            same(&format!("{name}, {at}"), &mine, theirs);
        }
        let rows = Json::Fields(home.rows(input.get("reads").unwrap()));
        same(&name, &rows, output.get("rows").unwrap());
    }
}

fn vector(name: &str) -> Vector {
    let mut all = vectors("goals.json").into_iter();
    all.find(|vector| vector.name == name).unwrap()
}

#[test]
fn a_goal_is_said_as_the_typescript_says_it() {
    let Vector { output, .. } = vector("what is said of one");
    for one in list(output.get("lines")) {
        let control: GoalControl = read_as(one.get("control").unwrap());
        let (before, after): (Option<ThreadGoal>, Option<ThreadGoal>) =
            (part(one, "before").flatten(), part(one, "after").flatten());
        let by = setter(one.get("by").unwrap());
        let mine = goal_line(&control, before.as_ref(), after.as_ref(), by);
        assert_eq!(Some(mine.as_str()), one.text_of("line"));
    }
    for one in list(output.get("briefs")) {
        let is = |name: &str| one.get(name) == Some(&Json::from(true));
        let turn = "turn_00000000000000000000000000000001";
        let goal = read_as(one.get("goal").unwrap());
        let mine = goal_brief(&goal, is("automatic"), turn, is("persons"));
        assert_eq!(Some(mine.as_str()), one.text_of("brief"));
    }
}

#[test]
fn a_message_asks_of_a_goal_what_the_typescript_reads_in_it() {
    let Vector { output, .. } = vector("what a message asks of one");
    for one in list(Some(&output)) {
        let body = one.text_of("body").unwrap();
        let theirs = one.get("command").unwrap();
        let theirs = match theirs.text_of("action") {
            None => None,
            Some("show") => Some(GoalCommand::Show),
            Some(_) => Some(GoalCommand::Control(read_as(theirs))),
        };
        assert_eq!(goal_command(body), theirs, "{body:?}");
    }
}

#[test]
fn whose_word_a_goal_is_asked_on_is_read_from_the_turns_messages() {
    let Vector { input, output, .. } = vector("who asks for one");
    let home = Home::of(&input);
    let asked = input.get("asked").and_then(Json::fields).unwrap();
    for ((name, turn), theirs) in asked.iter().zip(list(Some(&output))) {
        let ids = |name: &str| list(turn.get(name)).iter().map(text).map(str::to_owned);
        let turn = AskingTurn {
            reviewer: turn.text_of("role") == Some("reviewer"),
            turn_id: turn.text_of("turnId").map(str::to_owned),
            by_person: turn.get("byPerson") == Some(&Json::from(true)),
            messages: ids("messages").collect(),
            socket_messages: ids("socketMessages").collect(),
        };
        let by = [1, 2, 3, 4, 5, 6, 9].map(|n| {
            let message = format!("input_{n:032x}");
            let by = goal_asked_in(&home.beside, &turn, &message).unwrap();
            Json::from(by.map(GoalSetter::as_str))
        });
        same(name, &Json::List(by.to_vec()), theirs.get("by").unwrap());
    }
}
