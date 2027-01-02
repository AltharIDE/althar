//! The renderer's `tests/renderer/shared/composer/helpMeFix.test.tsx`: "Help me fix it" on a failed run's card: a prompt in
//! the thread's composer, never sent. (Its last case draws the real composer: grey for Tab, taken into the field by Tab.
//! That is the kit's field; here, the suggestion is the one the field is given.)

use althar_store::testing::TestRuntime;
use althar_window::model::Scope;
use althar_window::shared::composer::attachments::WaitingFile;
use althar_window::shared::composer::drafts::Drafts;
use althar_window::shared::composer::help_me_fix::{Ended, Fix, HelpMeFix, help_prompt, tail_of};
use althar_window::state::Saved;

fn run() -> Fix {
    Fix {
        name: Some("Mobile on iOS simulator".to_owned()),
        command: "bun --filter mobile ios".to_owned(),
        ended: Some(Ended {
            code: Some(65.0),
            last: None,
        }),
    }
}

fn printed() -> Result<Option<String>, ()> {
    Ok(Some("Building…\nerror: no such module Foo".to_owned()))
}

fn drafts() -> (TestRuntime, Scope, Drafts) {
    let runtime = TestRuntime::new();
    let (scope, _) = Scope::counted(runtime.runtime());
    let drafts = Drafts::new(&Saved::in_memory(), &scope);
    (runtime, scope, drafts)
}

#[test]
fn help_me_fix_it_names_the_run_and_its_exit_code_and_carries_the_end_of_its_output() {
    let said = help_prompt(&run(), Some(&tail_of("a\nb\nerror: no such module Foo\n")));
    assert!(said.contains("“Mobile on iOS simulator”"));
    assert!(said.contains("exit code 65"));
    assert!(said.contains("error: no such module Foo"));
    assert!(help_prompt(&run(), None).contains("no longer kept"));
    let hundred = (0..100)
        .map(|n| format!("l{n}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(tail_of(&hundred).split('\n').count(), 40);
}

#[test]
fn help_me_fix_it_suggests_it_for_tab_where_nothing_is_written_and_sends_nothing() {
    let (_runtime, scope, drafts) = drafts();
    let key = "thread:help-a";
    let help = HelpMeFix::new(key, &drafts, &scope);
    help.help(&run(), printed(), false);
    assert!(
        help.suggestion()
            .is_some_and(|said| said.contains("no such module Foo"))
    );
    assert_eq!(drafts.text(key), "");
    // It takes the focus at once.
    assert!(drafts.wants_focus(key));
}

#[test]
fn help_me_fix_it_goes_on_a_new_line_under_what_is_written_with_a_file_attached_or_while_the_agent_works()
 {
    let (_runtime, scope, drafts) = drafts();
    let key = "thread:help-b";
    drafts.set_text(key, |_| "Also check the Podfile  ".into());
    let help = HelpMeFix::new(key, &drafts, &scope);
    help.help(&run(), printed(), false);
    assert_eq!(
        drafts.text(key),
        format!(
            "Also check the Podfile\n{}",
            help_prompt(&run(), Some("Building…\nerror: no such module Foo"))
        )
    );
    assert_eq!(help.suggestion(), None);

    let busy = HelpMeFix::new("thread:help-c", &drafts, &scope);
    busy.help(&run(), printed(), true);
    assert!(drafts.text("thread:help-c").contains("exit code 65"));

    drafts.set_files("thread:help-d", |_| {
        vec![WaitingFile {
            id: "f".to_owned(),
            name: "f".to_owned(),
            ready: None,
        }]
    });
    let attached = HelpMeFix::new("thread:help-d", &drafts, &scope);
    attached.help(&run(), printed(), false);
    assert!(drafts.text("thread:help-d").contains("exit code 65"));
    assert_eq!(attached.suggestion(), None);
}

#[test]
fn help_me_fix_it_falls_back_to_pointing_at_output_where_the_output_cant_be_read() {
    let (_runtime, scope, drafts) = drafts();
    let help = HelpMeFix::new("thread:help-e", &drafts, &scope);
    help.help(&run(), Err(()), false);
    assert_eq!(help.suggestion(), Some(help_prompt(&run(), None)));
    // A card kept past a restart: the output is gone, and the prompt says so, with the line the card kept.
    let kept = Fix {
        ended: Some(Ended {
            code: Some(65.0),
            last: Some("Error: Port 5173 is already in use".to_owned()),
        }),
        ..run()
    };
    assert!(help_prompt(&kept, None).contains(
        "no longer kept; the last line it printed was: Error: Port 5173 is already in use"
    ));
}

#[test]
fn help_me_fix_it_is_no_longer_suggested_once_written_over() {
    let (_runtime, scope, drafts) = drafts();
    let key = "thread:help-f";
    let help = HelpMeFix::new(key, &drafts, &scope);
    help.help(&run(), printed(), false);
    assert!(help.suggestion().is_some());
    drafts.set_text(key, |_| "Something else".into());
    assert_eq!(help.suggestion(), None);
}
