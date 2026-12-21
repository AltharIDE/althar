//! A link that opens Althar on a project with a task drafted (`althar://new`), as the renderer follows it
//! (apps/desktop/src/renderer/features/tabs/useLinkDrafts.ts): its project is found by the workspace (`FindProjects`:
//! its id, or a repository of it), and its words go under what the project's composer holds, a blank line between,
//! never over it, and once where the same link is opened again; the project opens, its composer taking the focus.
//! Nothing is sent: the person reads it and sends it, or doesn't.
//!
//! Not as Electron's yet, said rather than approximated: a link whose project isn't here, or is several, or that says
//! too much or starts with a command, is said over the window in Electron (its link dialog, with New project where the
//! project isn't here). The native window draws no such dialog yet, so the window comes forward and why is written in
//! main.log. And the project opens as the window opens a project, not on its coordinator's conversation over an aside,
//! which waits for the project's screen and its composer.

use althar_window::shared::composer::drafts::{Drafts, draft_key};

/// What following a link found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    /// One project: its task is drafted there.
    Drafted(String),
    /// No project of the link's here.
    NotHere,
    /// Several projects have its repository, newest first.
    Several(Vec<String>),
}

/// What the projects found mean for the link.
pub fn followed(ids: Vec<String>) -> Followed {
    match ids.as_slice() {
        [only] => Followed::Drafted(only.clone()),
        [] => Followed::NotHere,
        _ => Followed::Several(ids),
    }
}

/// Puts the link's words under the project's coordinator's draft, once, and gives that composer the focus.
pub fn draft_in(drafts: &Drafts, project_id: &str, text: &str) {
    let key = draft_key::coordinator(project_id);
    // The same link opened again, as a browser may hand it twice, drafts its words once.
    let now = drafts.text(&key);
    let now = now.trim_end();
    if !text.is_empty() && now != text && !now.ends_with(&format!("\n\n{text}")) {
        drafts.add_to_draft(&key, text);
    }
    drafts.focus_draft(&key, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_store::testing::TestRuntime;
    use althar_window::model::Scope;
    use althar_window::state::Saved;

    fn drafts() -> (Drafts, TestRuntime) {
        let runtime = TestRuntime::new();
        let (scope, _) = Scope::counted(runtime.runtime());
        (Drafts::new(&Saved::in_memory(), &scope), runtime)
    }

    #[test]
    fn drafts_the_task_under_what_the_composer_holds_and_once_where_the_link_comes_again() {
        let (drafts, _runtime) = drafts();
        let key = draft_key::coordinator("prj_1");
        drafts.set_text(&key, |_| "What I was writing".to_owned());
        draft_in(&drafts, "prj_1", "Fix the login page");
        assert_eq!(
            drafts.text(&key),
            "What I was writing\n\nFix the login page"
        );
        draft_in(&drafts, "prj_1", "Fix the login page");
        assert_eq!(
            drafts.text(&key),
            "What I was writing\n\nFix the login page"
        );
        assert!(drafts.wants_focus(&key));
    }

    #[test]
    fn drafts_into_an_empty_composer_as_it_is_and_nothing_for_a_link_with_no_words() {
        let (drafts, _runtime) = drafts();
        let key = draft_key::coordinator("prj_1");
        draft_in(&drafts, "prj_1", "Fix the login page");
        assert_eq!(drafts.text(&key), "Fix the login page");
        draft_in(&drafts, "prj_2", "");
        assert_eq!(drafts.text(&draft_key::coordinator("prj_2")), "");
    }

    #[test]
    fn drafts_only_where_one_project_is_found() {
        assert_eq!(
            followed(vec!["prj_1".into()]),
            Followed::Drafted("prj_1".into())
        );
        assert_eq!(followed(vec![]), Followed::NotHere);
        assert_eq!(
            followed(vec!["prj_2".into(), "prj_1".into()]),
            Followed::Several(vec!["prj_2".into(), "prj_1".into()])
        );
    }
}
