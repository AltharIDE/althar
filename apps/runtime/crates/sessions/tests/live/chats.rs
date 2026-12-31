//! A chat whose agent is started again (packages/runtime/tests/sessions/briefs/carriedOn.test.ts): it is told the thread so
//! far once, as its first turn is made, and waits for what is asked next unless a turn of it was cut short.

use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_store::live::TurnStopper;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::going_wrong::INPUTS;
use crate::support::{Runtime, message, until};
use crate::turns::at_work;

const CHAT: &str = "UPDATE tasks SET artifact_chat = 1";
const SO_FAR: &str = "The thread so far, oldest first:";
const HISTORY: &str = "SELECT json_extract(content, '$.title') FROM thread_items WHERE kind = 'notice' AND content LIKE '%history%'";

/// An artifact's own chat, its first words said and answered.
pub async fn talked() -> Runtime {
    let runtime = Runtime::start().await;
    runtime.home.beside.execute(CHAT, []).unwrap();
    runtime
        .script
        .then("lead", json!([{ "say": "Basil likes the sun." }]));
    runtime.lead().await;
    runtime.settled().await;
    // Opened with nothing asked, it waits for the first words.
    assert!(prompts(&runtime).is_empty());
    runtime.say("Which herb goes on the sill?").await;
    assert_eq!(runtime.turns(1).await, ["completed"]);
    let prompts = prompts(&runtime);
    assert!(!prompts[0].contains(SO_FAR), "{}", prompts[0]);
    runtime
}

pub fn prompts(runtime: &Runtime) -> Vec<String> {
    runtime.script.played().prompts.clone()
}

/// That a prompt carries the chat on, with each of `said` in it once, the last as the turn's own words.
pub fn carries_on(prompt: &str, said: &[&str]) {
    assert!(
        prompt.starts_with("You are carrying on an artifact's own chat"),
        "{prompt}"
    );
    assert!(prompt.contains(SO_FAR), "{prompt}");
    for words in said {
        assert_eq!(prompt.matches(words).count(), 1, "{words}: {prompt}");
    }
    assert!(prompt.ends_with(said.last().unwrap()), "{prompt}");
}

pub async fn takes_back(runtime: &Runtime, body: &str) {
    let item = "SELECT id FROM thread_items WHERE json_extract(content, '$.text') = ?1";
    let item: String = (runtime.home.beside)
        .query_row(item, [body], |row| row.get(0))
        .unwrap();
    let envelope = message(THREAD, "").envelope;
    let taken = runtime.sessions().take_back(envelope, &item);
    taken.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chat_started_again_waits_for_the_next_word_and_is_told_the_thread_once() {
    let runtime = talked().await.crash().await;
    // Said and taken back with no agent there: no agent is ever told it.
    runtime.say("Forget the thyme").await;
    takes_back(&runtime, "Forget the thyme").await;
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.settled().await;
    assert_eq!(prompts(&runtime).len(), 1, "nothing asked is left to do");
    runtime
        .script
        .then("lead", json!([{ "say": "Mint prefers shade." }]));
    runtime.script.then("lead", json!([{ "say": "Yes." }]));
    runtime.say("And the mint?").await;
    runtime.turns(2).await;
    let told = prompts(&runtime);
    let said = [
        "Which herb goes on the sill?",
        "Basil likes the sun.",
        "And the mint?",
    ];
    carries_on(&told[1], &said);
    assert!(!told[1].contains("Forget the thyme"), "{}", told[1]);
    // Told once: its next turn says its own words alone.
    runtime.say("Both, then?").await;
    runtime.turns(3).await;
    assert!(!prompts(&runtime)[2].contains(SO_FAR));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_althar_cut_short_goes_on_at_try_again_and_one_the_person_stopped_does_not() {
    for (by, goes_on) in [
        (TurnStopper::Connection, true),
        (TurnStopper::Person, false),
    ] {
        let runtime = talked().await;
        runtime.script.then("lead", json!([{ "steered": "takes" }]));
        runtime.say("And the mint?").await;
        at_work(&runtime, 2).await;
        let sessions = runtime.sessions();
        sessions.interrupt(THREAD, Some(by), true).await.unwrap();
        assert_eq!(runtime.turns(2).await, ["completed", "interrupted"]);
        sessions.stop(THREAD, TurnStopper::Person).await.unwrap();
        runtime
            .script
            .then("lead", json!([{ "say": "Mint prefers shade." }]));
        assert!(sessions.try_again(THREAD, true).await.unwrap());
        runtime.settled().await;
        if goes_on {
            runtime.turns(3).await;
            let told = prompts(&runtime);
            assert_eq!(told[2].matches("And the mint?").count(), 1);
            continue;
        }
        assert_eq!(
            prompts(&runtime).len(),
            2,
            "what they stopped stays stopped"
        );
        runtime.say("Never mind, thyme?").await;
        runtime.turns(3).await;
        carries_on(
            &prompts(&runtime)[2],
            &[
                "Basil likes the sun.",
                "And the mint?",
                "Never mind, thyme?",
            ],
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_request_taken_back_is_not_gone_on_with_and_one_left_is_said_once() {
    for taken in [true, false] {
        let runtime = talked().await;
        runtime.script.then("lead", json!([{ "fail": "service" }]));
        runtime.say("And the mint?").await;
        assert_eq!(runtime.turns(2).await.len(), 2);
        let sessions = runtime.sessions();
        sessions.stop(THREAD, TurnStopper::Person).await.unwrap();
        let state = "SELECT state FROM user_inputs ORDER BY sequence DESC LIMIT 1";
        if taken {
            assert_eq!(runtime.rows(state), r#"[["queued"]]"#);
            takes_back(&runtime, "And the mint?").await;
        }
        runtime
            .script
            .then("lead", json!([{ "say": "Thyme, then." }]));
        assert!(sessions.try_again(THREAD, true).await.unwrap());
        runtime.settled().await;
        if taken {
            assert_eq!(prompts(&runtime).len(), 2, "nothing asked is left to try");
            runtime.say("And the thyme?").await;
        }
        runtime.turns(3).await;
        let told = &prompts(&runtime)[2];
        let last = if taken {
            "And the thyme?"
        } else {
            "And the mint?"
        };
        carries_on(
            told,
            &["Which herb goes on the sill?", "Basil likes the sun.", last],
        );
        assert_eq!(told.contains("And the mint?"), !taken, "{told}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_history_that_cannot_be_read_is_said_once_and_what_waits_goes_once_it_can() {
    let runtime = talked().await.crash().await;
    let away = "ALTER TABLE brought_in RENAME TO away";
    let back = "ALTER TABLE away RENAME TO brought_in";
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.home.beside.execute(away, []).unwrap();
    runtime.say("And the mint?").await;
    let said = until("it is said", || runtime.rows(HISTORY) != "[]");
    runtime.as_time_goes(said).await;
    let title = r#"[["Althar can't read this chat's history right now."]]"#;
    assert_eq!(runtime.rows(HISTORY), title);
    assert_eq!(prompts(&runtime).len(), 1, "no turn goes out without it");
    let waits = r#"[["Which herb goes on the sill?","delivered",0],["And the mint?","queued",0]]"#;
    assert_eq!(runtime.rows(INPUTS), waits);
    runtime
        .script
        .then("lead", json!([{ "say": "Mint prefers shade." }]));
    runtime.home.beside.execute(back, []).unwrap();
    assert_eq!(runtime.turns(2).await, ["completed", "completed"]);
    carries_on(
        &prompts(&runtime)[1],
        &["Basil likes the sun.", "And the mint?"],
    );
    assert_eq!(runtime.rows(HISTORY), title);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_that_waits_in_the_queue_is_said_by_its_message_alone() {
    let runtime = talked().await.crash().await;
    let asked = "INSERT INTO attention_requests (id, project_id, thread_id, task_id, kind, payload, state, created_at, answered_at)
      VALUES ('attn_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000002',
        'task_00000000000000000000000000000001', 'question',
        '{\"fields\":[{\"id\":\"place\",\"question\":\"Where?\",\"options\":[]}],\"answers\":{\"place\":{\"values\":[],\"words\":\"By the window\"}}}',
        'answered', '2026-11-02T09:00:00.000Z', '2026-11-02T09:00:00.000Z')";
    let line = "INSERT INTO thread_items (id, project_id, thread_id, sequence, kind, content, subject_id, created_at)
      VALUES ('item_000000000000000000000000000000ff', 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000002', 900,
        'question', '{\"title\":\"Where?\",\"fields\":[{\"id\":\"place\",\"question\":\"Where?\",\"options\":[]}]}',
        'attn_00000000000000000000000000000001', '2026-11-02T09:00:00.000Z')";
    runtime.home.beside.execute(asked, []).unwrap();
    runtime.home.beside.execute(line, []).unwrap();
    let answer = Message {
        sender: Sender::Internal,
        quiet: true,
        answers: Some("attn_00000000000000000000000000000001".to_owned()),
        ..message(THREAD, "The person answered: By the window")
    };
    let accepted = runtime.sends(answer).await;
    let told_as = "SELECT payload ->> '$.toldAs' FROM attention_requests";
    let told_as = runtime.rows(told_as);
    assert!(!told_as.contains("null"), "{told_as} {accepted:?}");
    runtime.script.then("lead", json!([{ "say": "Noted." }]));
    runtime.script.then("lead", json!([{ "say": "Yes." }]));
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.turns(2).await;
    let told = &prompts(&runtime)[1];
    assert_eq!(told.matches("By the window").count(), 1, "{told}");
    // Told, the answer is the thread's to replay.
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert!(runtime.sessions().start_last(THREAD).await.unwrap());
    runtime.say("Is it dry there?").await;
    runtime.turns(3).await;
    assert!(prompts(&runtime)[2].contains("By the window"));
}
