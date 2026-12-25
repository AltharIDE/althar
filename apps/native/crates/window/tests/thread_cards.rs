//! What the person presses on the cards an agent leaves in its thread, shown from the press until the thread says it: a
//! review drafted (the renderer's `ReviewCard.tsx`), and Auto's move of a lead to a lighter model (`ModelMoveOf.tsx`).

mod support;

use althar_client::reads::keys;
use althar_contract::{ErrorCode, ErrorCodeNotFound, ReviewVerdict, ThreadSnapshot};
use althar_window::shared::conversation::{Conversation, ConversationOf};
use althar_window::shared::thread::cards::{Cards, Moving, Reviewing};
use serde_json::json;
use support::{Opened, opened};

fn cards(opened: &Opened) -> Cards {
    let conversation: Conversation<ThreadSnapshot> = Conversation::new(
        opened.workspace.clone(),
        ConversationOf {
            head: keys::thread("th1"),
            thread_id: Some("th1".to_owned()),
            pick_starts: true,
        },
        &opened.scope,
        false,
    );
    Cards::new(opened.workspace.clone(), &conversation, &opened.scope)
}

fn gone() -> ErrorCode {
    ErrorCode::NotFound(ErrorCodeNotFound::default())
}

#[test]
fn a_reviews_verdict_and_a_comment_dropped_show_from_the_press_and_give_way_once_read_back() {
    let opened = opened();
    let cards = cards(&opened);
    opened.calls.accept("ChangeReviewDraft");
    cards.choose_verdict("rvd1", ReviewVerdict::Approve);
    cards.keep_comment("rvd1", "c1", false);
    let shown = cards.reviewing("rvd1");
    assert_eq!(shown.verdict, Some(ReviewVerdict::Approve));
    assert_eq!(shown.kept.get("c1"), Some(&false));
    opened.runtime.run();
    assert_eq!(cards.reviewing("rvd1"), Reviewing::default());
    let made = opened.calls.made_of("ChangeReviewDraft");
    assert_eq!(made[0]["verdict"], "approve");
    assert_eq!(made[1]["comments"], json!([{ "id": "c1", "kept": false }]));
    assert!(made.iter().all(|one| one["draftId"] == "rvd1"));
}

#[test]
fn a_review_is_reworded_while_its_card_says_it_saves() {
    let opened = opened();
    let cards = cards(&opened);
    opened.calls.accept("ChangeReviewDraft");
    cards.reword_review("rvd1", "Nearly.", &[("c1".into(), "Say why.".into())]);
    assert!(cards.reviewing("rvd1").saving);
    opened.runtime.run();
    assert!(!cards.reviewing("rvd1").saving);
    let made = &opened.calls.made_of("ChangeReviewDraft")[0];
    assert_eq!(made["summary"], "Nearly.");
    assert_eq!(
        made["comments"],
        json!([{ "id": "c1", "body": "Say why." }])
    );
}

#[test]
fn an_automations_next_reviews_post_themselves_only_once_this_one_went() {
    let opened = opened();
    let cards = cards(&opened);
    opened.calls.accept("SetAutomationPostsReviews");
    opened.calls.refuse("PostReviewDraft", gone());
    cards.post_review("rvd1", Some(3), Some("aut1"));
    opened.runtime.run();
    assert_eq!(opened.calls.made_of("PostReviewDraft")[0]["revision"], 3);
    assert!(opened.calls.made_of("SetAutomationPostsReviews").is_empty());
    opened.calls.accept("PostReviewDraft");
    cards.post_review("rvd1", Some(3), Some("aut1"));
    opened.runtime.run();
    let on = opened.calls.made_of("SetAutomationPostsReviews");
    assert_eq!(
        (&on[0]["automationId"], &on[0]["on"]),
        (&json!("aut1"), &json!(true))
    );
}

#[test]
fn a_model_kept_shows_from_the_press_and_goes_back_with_why_where_it_wasnt_taken() {
    let opened = opened();
    let cards = cards(&opened);
    assert_eq!(
        cards.moving("i1", false).kept,
        Some(false),
        "as the thread says"
    );
    opened.calls.refuse("KeepTheModel", gone());
    cards.keep_model("i1", true);
    let pressed = Moving {
        kept: Some(true),
        busy: true,
        error: None,
    };
    assert_eq!(cards.moving("i1", false), pressed);
    opened.runtime.run();
    let back = cards.moving("i1", false);
    assert_eq!((back.kept, back.busy), (Some(false), false));
    assert!(back.error.is_some());
}

#[test]
fn an_earlier_answer_on_a_review_never_takes_back_a_later_choice() {
    let opened = opened();
    let cards = cards(&opened);
    opened.calls.accept("ChangeReviewDraft");
    opened.calls.hold("ChangeReviewDraft");
    cards.choose_verdict("rvd1", ReviewVerdict::Approve);
    cards.keep_comment("rvd1", "c1", false);
    cards.choose_verdict("rvd1", ReviewVerdict::Comment);
    cards.keep_comment("rvd1", "c1", true);
    opened.runtime.run();
    assert!(opened.calls.let_go("ChangeReviewDraft"));
    assert!(opened.calls.let_go("ChangeReviewDraft"));
    opened.runtime.run();
    let shown = cards.reviewing("rvd1");
    assert_eq!(shown.verdict, Some(ReviewVerdict::Comment));
    assert_eq!(shown.kept.get("c1"), Some(&true));
    assert!(opened.calls.let_go("ChangeReviewDraft"));
    assert!(opened.calls.let_go("ChangeReviewDraft"));
    opened.runtime.run();
    assert_eq!(cards.reviewing("rvd1"), Reviewing::default());
}
