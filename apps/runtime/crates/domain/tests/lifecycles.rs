//! The lifecycles, held to what the TypeScript answers (vectors/lifecycles.json, written by
//! packages/domain/tests/states/lifecycles.test.ts) and to what its tests say of them.

use std::collections::{BTreeSet, HashSet, VecDeque};

use althar_domain::moves::{refusal_of_make, refusal_of_move};
use althar_domain::*;
use serde_json::Value;

const VECTORS: &str = include_str!("vectors/lifecycles.json");

/// Whose move the vectors' refusals name, and the row they move.
const BY: &str = "Runs.started";
const ID: &str = "task_0192f0b3c4d57e8f9a0b1c2d3e4f5a6b";

/// Runs `$check` with each lifecycle the crate has, by its name.
macro_rules! each_lifecycle {
    ($check:ident($($argument:expr),*)) => {{
        $check(&NODE_ATTEMPT_LIFECYCLE $(, $argument)*);
        $check(&PROVIDER_SESSION_LIFECYCLE $(, $argument)*);
        $check(&TASK_LIFECYCLE $(, $argument)*);
        $check(&RUN_LIFECYCLE $(, $argument)*);
        $check(&ATTENTION_REQUEST_LIFECYCLE $(, $argument)*);
        $check(&ISSUE_CHANGE_LIFECYCLE $(, $argument)*);
        $check(&PLAN_LIFECYCLE $(, $argument)*);
        $check(&ISSUE_DRAFT_LIFECYCLE $(, $argument)*);
        $check(&REVIEW_DRAFT_LIFECYCLE $(, $argument)*);
    }};
}

fn cases() -> Vec<Value> {
    serde_json::from_str(VECTORS).expect("the vectors are JSON")
}

fn words<S: Vocabulary>(states: impl IntoIterator<Item = S>) -> Vec<&'static str> {
    states.into_iter().map(Vocabulary::as_str).collect()
}

fn word(value: &Value) -> &str {
    value.as_str().expect("a word")
}

/// Every case the vectors keep of `lifecycle`, checked; how many there were.
fn answers_as_the_typescript<S: Vocabulary>(lifecycle: &Lifecycle<S>, seen: &mut usize) {
    for case in cases() {
        let (input, output) = (&case["input"], &case["output"]);
        if input["lifecycle"] != lifecycle.name {
            continue;
        }
        *seen += 1;
        let name = case["name"].as_str().unwrap_or_default();
        if let Some(state) = input.get("state") {
            answers_of_a_state(lifecycle, word(state), output, name);
        } else if let (Some(from), Some(to)) = (input.get("from"), input.get("to")) {
            answers_of_a_move(lifecycle, word(from), word(to), output, name);
        } else {
            let starts: Vec<&str> = output["starts"]
                .as_array()
                .unwrap()
                .iter()
                .map(word)
                .collect();
            assert_eq!(words(lifecycle.starts.iter().copied()), starts, "{name}");
            let edges: Vec<(&str, Vec<&str>)> = output["edges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|edge| {
                    let to = edge[1].as_array().unwrap().iter().map(word).collect();
                    (word(&edge[0]), to)
                })
                .collect();
            let drawn: Vec<(&str, Vec<&str>)> = lifecycle
                .edges
                .iter()
                .map(|(from, to)| (from.as_str(), words(to.iter().copied())))
                .collect();
            assert_eq!(drawn, edges, "{name}");
        }
    }
}

fn answers_of_a_state<S: Vocabulary>(
    lifecycle: &Lifecycle<S>,
    state: &str,
    output: &Value,
    name: &str,
) {
    let made = output["make"].as_str();
    let Some(state) = S::from_word(state) else {
        // A state the lifecycle doesn't know: the TypeScript says nothing of it but that no row is made in it, and the
        // crate's lifecycles can't be asked, as their states are typed.
        assert!(output.get("isTerminal").is_none(), "{name}");
        assert!(made.is_some(), "{name}");
        return;
    };
    assert_eq!(
        Some(lifecycle.is_terminal(state)),
        output["isTerminal"].as_bool(),
        "{name}"
    );
    assert_eq!(lifecycle.starts_in(state), made.is_none(), "{name}");
    assert_eq!(
        refusal_of_make(lifecycle, state, BY)
            .as_ref()
            .map(ForbiddenMove::message),
        made,
        "{name}"
    );
    let heard = Heard::new();
    let refusing = MovePolicy::refusing().heard_by(heard.clone());
    let checked = refusing.check_make(lifecycle, "rows", state, BY);
    assert_eq!(
        checked.as_ref().err().map(ForbiddenMove::message),
        made,
        "{name}"
    );
    assert_eq!(
        heard.take(),
        made.map(str::to_owned).into_iter().collect::<Vec<_>>(),
        "{name}"
    );
    assert_eq!(
        MovePolicy::release()
            .heard_by(heard.clone())
            .check_make(lifecycle, "rows", state, BY),
        Ok(()),
        "{name}"
    );
    assert!(heard.take().is_empty(), "{name}");
}

fn answers_of_a_move<S: Vocabulary>(
    lifecycle: &Lifecycle<S>,
    from: &str,
    to: &str,
    output: &Value,
    name: &str,
) {
    let moved = output["move"].as_str();
    let Some(to) = S::from_word(to) else {
        // A move to a state the lifecycle doesn't know: the crate's can't be asked for one, as their states are typed,
        // and the TypeScript refuses it but where the row stays where it stands.
        assert_eq!(moved.is_none(), from == to, "{name}");
        assert!(
            output.get("canTransition").is_none_or(|can| can == false),
            "{name}"
        );
        return;
    };
    match S::from_word(from) {
        Some(known) => {
            assert_eq!(
                Some(lifecycle.can_transition(known, to)),
                output["canTransition"].as_bool(),
                "{name}"
            );
            let transition = &output["transition"];
            match lifecycle.transition(known, to) {
                Ok(state) => assert_eq!(transition["ok"], state.as_str(), "{name}"),
                Err(InvalidTransition {
                    lifecycle: of,
                    from,
                    to,
                }) => {
                    let error = &transition["error"];
                    assert_eq!(error["tag"], "InvalidTransition", "{name}");
                    assert_eq!(
                        (
                            error["lifecycle"].as_str(),
                            error["from"].as_str(),
                            error["to"].as_str()
                        ),
                        (Some(of), Some(from), Some(to)),
                        "{name}"
                    );
                }
            }
        }
        // `canTransition` and `transition` take only states their lifecycle knows.
        None => assert!(
            output.get("canTransition").is_none() && output.get("transition").is_none(),
            "{name}"
        ),
    }
    assert_eq!(lifecycle.drawn(from, to), moved.is_none(), "{name}");
    assert_eq!(
        refusal_of_move(lifecycle, from, to, BY, ID)
            .as_ref()
            .map(ForbiddenMove::message),
        moved,
        "{name}"
    );
    let heard = Heard::new();
    let refusing = MovePolicy::refusing().heard_by(heard.clone());
    let checked = refusing.check_move(lifecycle, from, to, BY, ID);
    assert_eq!(
        checked.as_ref().err().map(ForbiddenMove::message),
        moved,
        "{name}"
    );
    assert_eq!(
        heard.take(),
        moved.map(str::to_owned).into_iter().collect::<Vec<_>>(),
        "{name}"
    );
    assert_eq!(
        MovePolicy::release()
            .heard_by(heard.clone())
            .check_move(lifecycle, from, to, BY, ID),
        Ok(()),
        "{name}"
    );
    assert!(heard.take().is_empty(), "{name}");
}

#[test]
fn answers_as_the_typescript_does() {
    let mut seen = 0;
    each_lifecycle!(answers_as_the_typescript(&mut seen));
    assert_eq!(
        seen,
        cases().len(),
        "a lifecycle the vectors keep and the crate hasn't"
    );
}

fn lists_every_state_once<S: Vocabulary>(lifecycle: &Lifecycle<S>) {
    let states: Vec<S> = lifecycle.states().collect();
    let sorted = |states: &[S]| {
        states
            .iter()
            .map(|state| state.as_str())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(sorted(&states), sorted(S::ALL), "{}", lifecycle.name);
    assert_eq!(states.len(), S::ALL.len(), "{}", lifecycle.name);
    for (_, targets) in lifecycle.edges {
        assert_eq!(
            targets.iter().collect::<HashSet<_>>().len(),
            targets.len(),
            "{}",
            lifecycle.name
        );
    }
}

#[test]
fn lists_every_state_once_and_moves_only_to_states_it_knows() {
    each_lifecycle!(lists_every_state_once());
}

fn reaches_every_state<S: Vocabulary>(lifecycle: &Lifecycle<S>) {
    assert!(!lifecycle.starts.is_empty(), "{}", lifecycle.name);
    let mut seen: HashSet<S> = lifecycle.starts.iter().copied().collect();
    let mut queue: VecDeque<S> = lifecycle.starts.iter().copied().collect();
    while let Some(state) = queue.pop_front() {
        for &next in lifecycle.edges_from(state) {
            if seen.insert(next) {
                queue.push_back(next);
            }
        }
    }
    assert_eq!(seen, S::ALL.iter().copied().collect(), "{}", lifecycle.name);
}

#[test]
fn starts_in_states_it_knows_and_reaches_every_state_from_where_it_starts() {
    each_lifecycle!(reaches_every_state());
}

fn never_leaves_a_terminal_state<S: Vocabulary>(lifecycle: &Lifecycle<S>) {
    for &state in S::ALL {
        if lifecycle.is_terminal(state) {
            for &other in S::ALL {
                assert!(
                    !lifecycle.can_transition(state, other),
                    "{}: {state} to {other}",
                    lifecycle.name
                );
            }
        }
    }
}

#[test]
fn never_leaves_a_terminal_state_of_any_lifecycle() {
    each_lifecycle!(never_leaves_a_terminal_state());
}

#[test]
fn ends_a_node_attempt_that_another_agent_takes_over_as_superseded() {
    use NodeAttemptState as A;
    assert!(NODE_ATTEMPT_LIFECYCLE.can_transition(A::Running, A::Superseded));
    assert!(NODE_ATTEMPT_LIFECYCLE.is_terminal(A::Superseded));
    assert!(PROVIDER_SESSION_LIFECYCLE.can_transition(
        ProviderSessionState::Active,
        ProviderSessionState::Superseded
    ));
}

#[test]
fn holds_an_attempt_without_a_person_and_lets_it_run_again_or_pass_to_another_agent() {
    use NodeAttemptState as A;
    let attempt = &NODE_ATTEMPT_LIFECYCLE;
    assert!(attempt.can_transition(A::Running, A::Held));
    assert!(attempt.can_transition(A::Held, A::Running));
    assert!(attempt.can_transition(A::Held, A::Superseded));
    assert!(!attempt.can_transition(A::Held, A::Succeeded));
}

#[test]
fn makes_an_attempt_admitted_and_holds_one_before_it_starts_until_it_is_given_its_place() {
    use NodeAttemptState as A;
    let attempt = &NODE_ATTEMPT_LIFECYCLE;
    assert!(attempt.starts_in(A::Admitted));
    assert!(attempt.can_transition(A::Admitted, A::Held));
    assert!(attempt.can_transition(A::Held, A::Admitted));
    // One that can't start asks the person, and one the person answered may wait for a place.
    assert!(attempt.can_transition(A::Admitted, A::WaitingAttention));
    assert!(attempt.can_transition(A::WaitingAttention, A::Held));
}

#[test]
fn ends_an_attempt_at_once_where_its_task_stops_and_failed_where_it_is_handed_over() {
    use NodeAttemptState as A;
    let attempt = &NODE_ATTEMPT_LIFECYCLE;
    for from in [A::Running, A::WaitingAttention, A::Held] {
        assert!(attempt.can_transition(from, A::Cancelled));
    }
    for from in [A::Admitted, A::WaitingAttention, A::Held] {
        assert!(attempt.can_transition(from, A::Failed));
    }
    assert_eq!(attempt.edges_from(A::Failed), [A::WaitingAttention]);
    // Nothing else leaves an end.
    for end in [A::Succeeded, A::Cancelled, A::Superseded] {
        assert!(attempt.is_terminal(end));
    }
}

#[test]
fn reopens_an_abandoned_task_and_a_merged_one_only_for_more_work_never_as_a_draft() {
    use TaskState as T;
    let task = &TASK_LIFECYCLE;
    assert!(task.can_transition(T::Open, T::Abandoned));
    assert!(task.can_transition(T::Abandoned, T::Open));
    // Its pull request merged on the host after all, it is done.
    assert!(task.can_transition(T::Abandoned, T::Done));
    // A merged task goes back to work when its lead does (ADR-034), and is done again once that is.
    assert!(!task.is_terminal(T::Done));
    assert!(task.can_transition(T::Done, T::Open));
    assert!(task.can_transition(T::Open, T::Done));
    assert!(!task.can_transition(T::Done, T::Abandoned));
    assert!(!task.can_transition(T::Done, T::Draft));
}

#[test]
fn suspends_a_stopped_run_until_it_runs_again_or_is_cancelled() {
    use RunState as R;
    let run = &RUN_LIFECYCLE;
    assert!(run.can_transition(R::Running, R::Suspended));
    assert!(run.can_transition(R::Suspended, R::Running));
    assert!(!run.can_transition(R::Suspended, R::Succeeded));
    assert!(!run.can_transition(R::Cancelled, R::Running));
}

#[test]
fn applies_issue_changes_again_only_where_they_failed() {
    use IssueChangeState as I;
    let changes = &ISSUE_CHANGE_LIFECYCLE;
    assert!(changes.can_transition(I::Failed, I::Applying));
    assert!(!changes.can_transition(I::Pending, I::Applied));
    assert!(changes.is_terminal(I::Applied));
    assert!(changes.is_terminal(I::Discarded));
}

#[test]
fn ends_a_call_answered_expired_or_withdrawn_and_opens_again_only_one_answered() {
    use AttentionState as A;
    let call = &ATTENTION_REQUEST_LIFECYCLE;
    for end in [A::Answered, A::Expired, A::Withdrawn] {
        assert!(call.can_transition(A::Open, end));
    }
    assert!(call.is_terminal(A::Expired));
    assert!(call.is_terminal(A::Withdrawn));
    assert_eq!(call.edges_from(A::Answered), [A::Open]);
    assert!(!call.can_transition(A::Answered, A::Withdrawn));
}

#[test]
fn makes_a_task_a_draft_or_open_and_a_run_admitted_or_running() {
    assert_eq!(TASK_LIFECYCLE.starts, [TaskState::Draft, TaskState::Open]);
    assert_eq!(
        RUN_LIFECYCLE.starts,
        [RunState::Admitted, RunState::Running]
    );
    assert!(!TASK_LIFECYCLE.can_transition(TaskState::Draft, TaskState::Done));
}

#[test]
fn proposes_a_plan_again_only_from_an_acceptance() {
    use PlanState as P;
    let plan = &PLAN_LIFECYCLE;
    assert_eq!(plan.starts, [P::Proposed]);
    assert!(plan.can_transition(P::Accepted, P::Proposed));
    assert!(plan.can_transition(P::Accepted, P::Declined));
    assert!(!plan.can_transition(P::Accepted, P::Replaced));
    assert!(plan.is_terminal(P::Replaced));
    assert!(plan.is_terminal(P::Declined));
}

#[test]
fn files_a_draft_only_after_it_waits_its_turn_and_discards_none_being_filed_or_sent() {
    use IssueDraftState as I;
    use ReviewDraftState as R;
    let issue = &ISSUE_DRAFT_LIFECYCLE;
    let review = &REVIEW_DRAFT_LIFECYCLE;
    assert!(!issue.can_transition(I::Pending, I::Filing));
    assert!(!issue.can_transition(I::Waiting, I::Filed));
    assert!(!issue.can_transition(I::Filing, I::Discarded));
    assert!(issue.can_transition(I::Waiting, I::Discarded));
    // Only a draft the tracker was asked for may be on it.
    assert!(!issue.can_transition(I::Waiting, I::Uncertain));
    assert!(!review.can_transition(R::Pending, R::Posted));
    assert!(!review.can_transition(R::Posting, R::Discarded));
    // Drafted again, a review not posted waits on the person; one perhaps posted keeps its warning.
    assert!(review.can_transition(R::Failed, R::Pending));
    assert!(!review.can_transition(R::Uncertain, R::Pending));
}

#[test]
fn reconciles_an_uncertain_attempt_before_deciding_its_outcome() {
    use NodeAttemptState as A;
    let attempt = &NODE_ATTEMPT_LIFECYCLE;
    assert!(!attempt.can_transition(A::Uncertain, A::Succeeded));
    assert!(attempt.can_transition(A::Uncertain, A::Reconciling));
    assert!(attempt.can_transition(A::Reconciling, A::Succeeded));
}

#[test]
fn transitions_along_an_edge_and_refuses_off_one() {
    use NodeAttemptState as A;
    assert_eq!(
        NODE_ATTEMPT_LIFECYCLE.transition(A::Admitted, A::Running),
        Ok(A::Running)
    );
    assert!(
        NODE_ATTEMPT_LIFECYCLE
            .transition(A::Succeeded, A::Running)
            .is_err()
    );
    let refused = PROVIDER_SESSION_LIFECYCLE
        .transition(
            ProviderSessionState::Completed,
            ProviderSessionState::Active,
        )
        .unwrap_err();
    assert_eq!(
        (refused.lifecycle, refused.from, refused.to),
        ("provider session", "completed", "active")
    );
    assert_eq!(
        refused.to_string(),
        "the provider session lifecycle draws no edge from completed to active"
    );
}

#[test]
fn says_a_lifecycle_with_its_article() {
    assert_eq!(TASK_LIFECYCLE.an(), "A task");
    assert_eq!(ISSUE_DRAFT_LIFECYCLE.an(), "An issue draft");
    assert_eq!(ATTENTION_REQUEST_LIFECYCLE.an(), "An attention request");
}
