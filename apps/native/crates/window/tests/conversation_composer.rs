//! The renderer's `tests/renderer/shared/conversation/conversation.test.tsx`, "what a conversation's composer gives back":
//! what the person says in a conversation's composer, and what goes back in it where Althar doesn't take it.

mod support;

use std::cell::RefCell;
use std::rc::Rc;

use althar_client::CallPort;
use althar_client::reads::{Read, ReadKey};
use althar_contract::{
    AttachedFile, AttachedFileKind, CoordinatorSnapshotAccepting, SentFile, SentFileGrant,
    SessionSummary,
};
use althar_window::model::{Scope, moved};
use althar_window::shared::composer::attachments::{
    Attachments, Outgoing, ReadyFile, Receiver, Said, WaitingFile,
};
use althar_window::shared::composer::comments::Comments;
use althar_window::shared::composer::crops::MemoryCrops;
use althar_window::shared::composer::drafts::Drafts;
use althar_window::shared::conversation::composer::{Composer, Queued, Sending};
use althar_window::shared::conversation::lead::{Choose, Lead};
use althar_window::shared::conversation::model::{Conversation, ConversationOf, Head};
use althar_window::shared::conversation::picks::Picks;
use althar_window::shared::items::images::Previews;
use althar_window::shared::models::Choice;
use althar_window::state::Saved;
use futures_lite::future::FutureExt;
use serde::Deserialize;
use serde_json::{Value, json};
use support::{Opened, opened};

const DRAFT: &str = "thread:th-composer";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Talk {
    thread_id: String,
    session: Option<SessionSummary>,
}

impl Head for Talk {
    fn thread_id(&self) -> &str {
        &self.thread_id
    }
    fn session(&self) -> Option<&SessionSummary> {
        self.session.as_ref()
    }
    fn accepting(&self) -> Option<&CoordinatorSnapshotAccepting> {
        None
    }
}

fn held() -> Value {
    json!({
        "id": "s1", "agentId": "claude-code", "agentName": "Claude Code", "model": "opus", "effort": "high",
        "models": [], "held": true, "state": "idle", "turnRunning": false, "turnStartedAt": null,
        "turnEndedAt": null, "background": [], "account": null, "context": null,
    })
}

struct Composing {
    opened: Opened,
    drafts: Drafts,
    composer: Composer<Talk>,
    lead: Lead,
    saved: Saved,
}

/// The composer of a conversation on thread `th-composer`, its head with `session`, and the agent its picker says.
fn composing(session: Option<Value>, agent_id: Option<&str>) -> Composing {
    let opened = opened();
    let head = json!({ "threadId": "th-composer", "session": session });
    opened.calls.answer("GetThread", move |_| Ok(head.clone()));
    let calls = opened.calls.clone();
    let read = Read::new(
        ReadKey::new("thread").of("th-composer".to_owned()),
        move |_, lane| {
            let asked = calls.request(
                "GetThread",
                json!({ "threadId": "th-composer", "limit": 0 }),
                lane,
            );
            async move {
                let value = asked.await?;
                Ok(serde_json::from_value::<Talk>(value)
                    .unwrap_or_else(|failed| panic!("a head: {failed}")))
            }
            .boxed_local()
        },
    );
    let conversation = Conversation::new(
        opened.workspace.clone(),
        ConversationOf {
            head: read,
            thread_id: Some("th-composer".into()),
            pick_starts: true,
        },
        &opened.scope,
        true,
    );
    opened.runtime.run();
    let saved = Saved::in_memory();
    let drafts = Drafts::new(&saved, &opened.scope);
    let previews = Rc::new(RefCell::new(Previews::default()));
    let images = Attachments::new(DRAFT, &drafts, previews.clone(), &opened.scope);
    let comments = Comments::new(&saved, &drafts, MemoryCrops::new(), &opened.scope);
    let choosing = conversation.clone();
    let choose: Choose = Rc::new(move |choice| choosing.choose(choice));
    let lead = Lead::new(&opened.scope, choose);
    let picks = Picks::new(opened.workspace.clone(), &opened.scope);
    let composer = Composer::new(
        DRAFT,
        &drafts,
        images,
        &comments,
        previews,
        lead.clone(),
        conversation,
        picks,
        &opened.scope,
    );
    composer.set_agent(agent_id);
    Composing {
        opened,
        drafts,
        composer,
        lead,
        saved,
    }
}

type Words = Rc<RefCell<Vec<String>>>;

/// Sends what the draft holds, to a screen that answers `accepts`; the words it was given are noted.
fn send(composing: &Composing, accepts: bool, now: bool) -> Words {
    let said: Words = Rc::default();
    let kept = said.clone();
    composing.composer.submit(
        &composing.drafts.text(DRAFT),
        now,
        Sending {
            after: 0.0,
            receiver: Receiver {
                name: "Claude Code".into(),
                takes: Some(true),
            },
            deliver: Box::new(move |words, _, _: Outgoing| {
                kept.borrow_mut().push(words);
                async move { accepts }.boxed_local()
            }),
            taken: None,
            lines_kept: None,
        },
    );
    composing.opened.runtime.run();
    said
}

fn write(composing: &Composing) {
    composing.drafts.set_text(DRAFT, |_| "Read this".into());
    composing.drafts.set_dictated(DRAFT, true);
    composing.drafts.set_files(DRAFT, |_| {
        vec![WaitingFile {
            id: "f1".into(),
            name: "notes.txt".into(),
            ready: Some(ReadyFile {
                sent: SentFile::Grant(SentFileGrant {
                    grant: "grant_1".into(),
                    ..Default::default()
                }),
                attached: AttachedFile {
                    id: "grant_1".into(),
                    name: "notes.txt".into(),
                    kind: AttachedFileKind::File,
                    media_type: None,
                    bytes: 12.0.into(),
                    entries: None,
                    path: String::new(),
                    extra: Default::default(),
                },
            }),
        }]
    });
}

#[test]
fn puts_a_message_althar_didnt_take_back_as_it_was_its_words_then_its_files_and_its_being_dictated()
{
    let c = composing(Some(held()), Some("claude-code"));
    write(&c);
    let said = send(&c, false, false);
    assert_eq!(*said.borrow(), ["Read this"]);
    let back = c.drafts.draft_of(DRAFT);
    assert_eq!(back.text, "Read this");
    assert_eq!(
        back.files
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["notes.txt"]
    );
    assert!(back.dictated);
}

#[test]
fn lists_the_skills_and_commands_its_agent_has_and_sends_each_picked_as_the_agent_names_it_giving_it_back_as_written()
 {
    let mut codex = held();
    codex["agentId"] = json!("codex");
    codex["agentName"] = json!("Codex");
    let c = composing(Some(codex), Some("codex"));
    c.opened.calls.answer("ListAgentCommands", |_| {
        Ok(json!({
            "started": true, "said": true,
            "commands": [
                { "name": "review", "said": "$review", "description": "Review the change", "skill": true },
                { "name": "init", "said": "/init", "skill": false },
            ],
        }))
    });
    // Read as the composer opens, and again as the list is there.
    c.composer.picks();
    c.opened.runtime.run();
    let sources = c.composer.picks();
    let listed: Vec<String> = sources[0]
        .picks
        .iter()
        .map(|one| format!("{}: {}", one.group, one.name))
        .collect();
    assert_eq!(listed, ["Skills: review", "Codex’s commands: init"]);
    assert_eq!(
        c.opened.calls.made_of("ListAgentCommands"),
        [json!({ "threadId": "th-composer", "agentId": "codex" })]
    );
    assert_eq!(sources[0].note, None);
    assert_eq!(
        sources[0].picks[0].does.as_deref(),
        Some("Review the change")
    );
    c.drafts.set_text(DRAFT, |_| {
        "/review the change, then /init and/or /reviewer".into()
    });
    let said = send(&c, false, false);
    assert_eq!(
        *said.borrow(),
        ["$review the change, then /init and/or /reviewer"]
    );
    assert_eq!(
        c.drafts.text(DRAFT),
        "/review the change, then /init and/or /reviewer"
    );
}

/// They show in the composer alone: what it is in isn't drawn again as they are read, a moment after a task opens.
#[test]
fn what_it_picks_from_is_told_to_the_composer_alone_as_it_is_read() {
    let c = composing(Some(held()), Some("claude-code"));
    c.opened.calls.answer("ListAgentCommands", |_| {
        Ok(json!({ "started": true, "said": true, "commands": [] }))
    });
    let (own, told) = Scope::counted(c.opened.runtime.runtime());
    c.composer.picks_heard_by(&own.apart());
    let before = moved();
    c.composer.picks();
    c.opened.runtime.run();
    assert_eq!(c.opened.calls.made_of("ListAgentCommands").len(), 1);
    assert_eq!((told.get(), moved()), (1, before));
}

#[test]
fn says_its_agent_hasnt_started_yet_where_the_skills_listed_are_those_found_in_its_folders() {
    // No session on the thread: a new conversation, or one whose agent stopped. The picker's agent is asked for all the
    // same.
    let c = composing(None, Some("claude-code"));
    c.opened.calls.answer("ListAgentCommands", |_| {
        Ok(json!({ "started": false, "said": false, "commands": [{ "name": "review", "said": "/review", "skill": true }] }))
    });
    c.opened.calls.answer("Status", |_| {
        Ok(json!({
            "agents": [{
                "accounts": [], "addsAccounts": false, "download": null, "guide": null, "id": "claude-code",
                "installed": true, "kept": true, "login": "x", "name": "Claude Code", "problem": null,
                "signIn": "signed_in", "version": null, "ways": [],
            }],
            "apiVersion": 1, "appVersion": "0",
        }))
    });
    c.composer.picks();
    c.opened.runtime.run();
    let sources = c.composer.picks();
    assert_eq!(
        sources[0].note.as_deref(),
        Some("Claude Code hasn’t started yet. These are the skills in your folders.")
    );
    assert_eq!(
        c.opened.calls.made_of("ListAgentCommands"),
        [json!({ "threadId": "th-composer", "agentId": "claude-code" })]
    );
    assert_eq!(
        sources[0]
            .picks
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["review"]
    );
}

#[test]
fn leaves_the_composer_empty_once_althar_has_it() {
    let c = composing(Some(held()), Some("claude-code"));
    write(&c);
    send(&c, true, false);
    assert!(c.drafts.draft_of(DRAFT).files.is_empty());
    assert_eq!(c.drafts.text(DRAFT), "");
}

#[test]
fn hands_the_thread_over_with_what_is_said_to_the_agent_picked_to_take_over_and_gives_the_pick_back_where_it_didnt_go()
 {
    let c = composing(Some(held()), Some("claude-code"));
    c.opened.calls.refuse(
        "SwitchAgent",
        althar_contract::ErrorCode::NotFound(Default::default()),
    );
    let session = serde_json::from_value::<SessionSummary>(held())
        .unwrap_or_else(|failed| panic!("a session: {failed}"));
    let codex = Choice::new("codex", Some("gpt-5.2-codex"), None);
    c.lead.choose(Some(&session), codex.clone());
    c.drafts.set_text(DRAFT, |_| "Take over".into());
    let said = send(&c, true, false);
    // It went to the agent taking over, not to the screen's own delivery.
    assert!(said.borrow().is_empty());
    let made = c.opened.calls.made_of("SwitchAgent");
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["body"], "Take over");
    // Althar didn't take it: the words are back, and so is the agent picked.
    assert_eq!(c.drafts.text(DRAFT), "Take over");
    assert_eq!(c.lead.waiting(Some(&session)), Some(codex));
}

fn queued(id: &str, text: &str) -> Queued {
    Queued {
        id: id.into(),
        r#move: format!("message:{id}"),
        text: text.into(),
        said: Said::default(),
    }
}

#[test]
fn takes_a_queued_message_back_into_the_composer_after_what_is_written_and_puts_the_composer_back_where_it_was_refused()
 {
    let c = composing(Some(held()), Some("claude-code"));
    c.drafts.set_text(DRAFT, |_| "Already here".into());
    c.opened.calls.accept("TakeBack");
    c.composer.edit("m1", &[queued("m1", "Use the helper")]);
    assert_eq!(c.drafts.text(DRAFT), "Already here\n\nUse the helper");
    c.opened.runtime.run();
    let taken = c.opened.calls.made_of("TakeBack");
    assert_eq!(
        taken
            .iter()
            .map(|made| made["itemId"].clone())
            .collect::<Vec<_>>(),
        [json!("m1")]
    );
    assert_eq!(c.drafts.text(DRAFT), "Already here\n\nUse the helper");

    // One the agent had already read comes back where it was: the composer goes back to what it held.
    let c = composing(Some(held()), Some("claude-code"));
    c.drafts.set_text(DRAFT, |_| "Already here".into());
    c.opened.calls.refuse(
        "TakeBack",
        althar_contract::ErrorCode::NotFound(Default::default()),
    );
    c.composer.edit("m1", &[queued("m1", "Use the helper")]);
    assert_eq!(c.drafts.text(DRAFT), "Already here\n\nUse the helper");
    c.opened.runtime.run();
    assert_eq!(c.drafts.text(DRAFT), "Already here");
}

#[test]
fn quotes_words_an_agent_said_at_the_caret_unsent_and_asks_for_the_focus_with_the_caret_under_them()
{
    let c = composing(Some(held()), Some("claude-code"));
    c.drafts.set_text(DRAFT, |_| "My answer".into());
    c.composer.quote("Use the helper.\n\nIt is simpler.");
    assert_eq!(
        c.drafts.text(DRAFT),
        "My answer\n\n> Use the helper.\n>\n> It is simpler.\n\n"
    );
    let at = c.drafts.take_focus(DRAFT);
    assert_eq!(at, Some(Some(c.drafts.text(DRAFT).chars().count())));
    assert!(c.opened.calls.made_of("Send").is_empty());
    let _ = &c.saved;
}
