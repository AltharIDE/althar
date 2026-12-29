//! Answers an earlier release left on their way to the agent on their thread next
//! (packages/runtime/tests/policy/permissions/queuedAnswers.test.ts): each given its question, once for a store.

mod common;

use std::sync::Arc;

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::policy::permissions::judge::NobodyJudges;
use althar_rt_store::Live;

use common::asking;
use common::support::home::Home;
use common::support::vectors;

/// Every question here is asked and answered in the same words, at the same time: only its command tells one from another.
const ANSWERED: &str = r#"INSERT INTO attention_requests (id, project_id, thread_id, kind, payload, state, created_at, answered_at)
  VALUES (printf('attn_%032d', ?1), 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000002', 'question',
    '{"fields":[{"id":"go","question":"Proceed?","options":[]}],"answers":{"go":{"values":[],"words":"Yes"}}}', 'answered',
    '2026-11-02T09:00:00.000Z', '2026-11-02T09:00:00.000Z')"#;

/// A message put in the thread's queue by a command, whose receipt keeps the digest of what it carried.
const QUEUED: &str = "INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, disposition, body, author_actor_id, state, accepted_at)
  VALUES (printf('input_%032d', ?1), 'proj_00000000000000000000000000000001', 'thr_00000000000000000000000000000002', 1000 + ?1,
    printf('cmd_%032d', ?1), 'after_current', 'Proceed? Yes', 'act_00000000000000000000000000000002', ?2, '2026-11-02T09:00:00.000Z')";
const RECEIPT: &str = "INSERT INTO command_receipts (actor_id, command_id, command_type, schema_version, payload_digest, device_id, result, received_at, completed_at)
  VALUES ('act_00000000000000000000000000000002', printf('cmd_%032d', ?1), 'thread.send', 1, ?2,
    'dev_00000000000000000000000000000001', 'null', '2026-11-02T09:00:00.000Z', '2026-11-02T09:00:00.000Z')";

/// What an earlier release's commands said, as it digested them, of the first question and of the third:
/// `{"commandType":"thread.send","onBehalfOf":null,"payload":{"answered":"attn_…","threadId":"thr_…"}}`.
const OF_THE_FIRST: &str = "a8664a35eb1b85585e9ef98c45475c78d0b3420651e09303026ad44034f4749d";
const OF_THE_THIRD: &str = "8fbabf73eceb74c1b8e3d334acd8d8830563f0f2862cd6a7d130fb0463ec7bfe";

const TOLD_AS: &str = "SELECT payload ->> '$.toldAs', payload ->> '$.telling' FROM attention_requests WHERE kind = 'question' ORDER BY id";
const KEPT: &str = "SELECT count(*) FROM settings WHERE key = 'questions.queued_answers_linked'";

fn home() -> Home {
    let kept = vectors("permissions.json");
    let seed = kept[0].input.get("seed").unwrap().clone();
    Home::of(&fields! { "seed" => seed })
}

async fn links(home: &Home) -> String {
    let (_, questions) = asking(home, Live::new(), Arc::new(NobodyJudges), Arc::default());
    questions.link_queued().await;
    home.read(TOLD_AS).text()
}

#[tokio::test]
async fn each_is_given_the_question_its_command_named_once_for_a_store() {
    let home = home();
    // A new store, with nothing to look for as it is opened, keeps nothing.
    assert_eq!(links(&home).await, "[]");
    assert_eq!(home.read(KEPT).text(), "[[0]]");
    let ran = |sql: &str, given: &[&dyn althar_record::rusqlite::ToSql]| {
        home.beside.execute(sql, given).unwrap();
    };
    for n in 1..=4 {
        ran(ANSWERED, &[&n]);
    }
    let queued = [
        (1, "noted", OF_THE_FIRST),
        (2, "queued", OF_THE_THIRD),
        // One of Althar's own that tells no answer.
        (3, "queued", &"0".repeat(64)),
        (4, "delivered", &"1".repeat(64)),
    ];
    for (n, state, digest) in queued {
        ran(QUEUED, &[&n, &state]);
        ran(RECEIPT, &[&n, &digest]);
    }
    // One release owed the second's telling without keeping so on its question.
    let owed = "INSERT INTO work_items (id, project_id, kind, subject_type, subject_id, payload, state, available_at, claimed_by_instance_id, lease_expires_at, created_at, updated_at)
      VALUES ('work_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'call_closed', 'attention_request',
        'attn_00000000000000000000000000000002', '{}', 'claimed', '2026-11-02T09:00:00.000Z', 'rti_00000000000000000000000000000001',
        '2026-11-02T10:00:00.000Z', '2026-11-02T09:00:00.000Z', '2026-11-02T09:00:00.000Z')";
    ran(owed, &[]);
    let given = r#"[["input_00000000000000000000000000000001",null],[null,"work_00000000000000000000000000000001"],["input_00000000000000000000000000000002",null],[null,null]]"#;
    assert_eq!(links(&home).await, given);
    assert_eq!(home.read(KEPT).text(), "[[1]]");
    // Looked for once: a store opened again isn't read through again.
    ran(
        "UPDATE attention_requests SET payload = json_remove(payload, '$.toldAs', '$.telling')",
        &[],
    );
    let none = Json::List(vec![Json::List(vec![Json::Null, Json::Null]); 4]).text();
    assert_eq!(links(&home).await, none);
}
