//! The home's place to ask (`features/home/ask`): words its project didn't take wait in its composer again, with whatever
//! was written there meanwhile.

use althar_store::testing::TestRuntime;
use althar_window::features::home::ask::{AskModel, Asking, Sent};
use althar_window::model::Scope;
use althar_window::shared::composer::drafts::{Drafts, draft_key};
use althar_window::shared::composer::open_coordinator::Coordinators;
use althar_window::state::Saved;

#[test]
fn words_given_back_unsaid_wait_with_those_written_since() {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    let saved = Saved::in_memory();
    let drafts = Drafts::new(&saved, &scope);
    let coordinators = Coordinators::new(&scope);
    let ask = AskModel::new(&saved, &drafts, &coordinators, &scope);
    let projects = ["p1".to_owned()];
    let asking = Asking {
        projects: &projects,
        chats: None,
        agents: &[],
    };
    let shown = coordinators.shown_screen("p1", false);
    drafts.set_text(draft_key::HOME, |_| "Make it a task.".to_owned());
    let sent = ask.send("Make it a task.", &asking);
    assert_eq!(
        sent,
        Sent::Talk {
            project_id: "p1".to_owned()
        }
    );
    assert_eq!(drafts.text(draft_key::HOME), "");
    // Back at the home before the project took them, and on with the next.
    drafts.set_text(draft_key::HOME, |_| "And another".to_owned());
    drop(shown);
    runtime.run();
    assert_eq!(
        drafts.text(draft_key::HOME),
        "And another\n\nMake it a task."
    );
}
