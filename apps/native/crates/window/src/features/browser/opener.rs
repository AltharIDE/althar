//! Where a web address from a conversation opens (ADR-100; the renderer's `features/browser/opener.ts`): a run's address
//! always beside the conversation it belongs to; a link in the thread beside it where it is a local address (what Althar
//! and its agents run here) and in the person's browser, where they're signed in, where it is the web, unless Settings ›
//! Browser keeps every link beside or every link in their browser. What isn't in a conversation opens in the person's
//! browser.
//!
//! A link to one of the conversation's runs that has stopped, as a prototype's page is once Althar restarted, brings it
//! back in one press (DEV-190): it opens beside the conversation and the run starts again where it ran, with no agent,
//! the page going on to it, where it was, once it answers. The run is known by the port it answered at on this computer,
//! as the conversation's runs and their cards in its thread say: Althar's own record of it, never a port probed.

use althar_contract::{Launch, RunItemContent, ThreadItem};
use althar_words::words;
use url::Url;

use crate::shared::cards::run_of::RunOpen;

/// Where the person has a conversation's links open (Settings › Browser).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Links {
    /// This computer's addresses beside the conversation, the web in their browser.
    Local,
    Beside,
    Outside,
}

/// A run and the project it is of: enough to run it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRun {
    pub project_id: String,
    pub opened: RunOpen,
}

/// What a conversation has of runs, for the page beside it.
#[derive(Clone, Copy, Debug)]
pub struct ConversationRuns<'a> {
    /// Those Althar runs of it now, as the runtime says them.
    pub launches: &'a [Launch],
    /// The project they're of: where it has one, a stopped run's address brings the run back.
    pub project_id: Option<&'a str>,
    /// Its thread's run cards, in the thread's order: where its runs answered, those gone since too.
    pub cards: &'a [RunItemContent],
    /// The conversation can run one again.
    pub again: bool,
}

/// Where an address goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
    /// Beside the conversation, with what is known of the run it is of.
    Beside(Option<RunOpen>),
    /// Beside the conversation, its run started again.
    Again(PageRun),
    /// In the person's browser.
    Outside,
}

/// The run cards of a thread, in its order.
pub fn run_cards_of(items: &[ThreadItem]) -> Vec<RunItemContent> {
    let runs = items.iter().filter_map(|item| match item {
        ThreadItem::RunItem(run) => Some(run.content.clone()),
        _ => None,
    });
    runs.collect()
}

/// What a run says of itself, for the page that opens it.
pub fn run_opened_of(launch: &Launch) -> RunOpen {
    RunOpen {
        id: launch.id.clone(),
        shown: launch.shown.clone(),
        task_id: launch.task_id.clone(),
        runnable_id: launch.runnable_id.clone(),
    }
}

/// An http or https page on this computer, as the contract's `isLocalAddress` has it: localhost (or a name under
/// `.localhost`), 127.0.0.1 or [::1], on any port.
fn local(address: &str) -> Option<Url> {
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    (host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]")
        .then_some(url)
}

/// Whether `address` is a page on this computer.
pub fn is_local_address(address: &str) -> bool {
    local(address).is_some()
}

/// The port an address answers at on this computer, where it is a local web address.
fn port_here(address: &str) -> Option<u16> {
    local(address)?.port_or_known_default()
}

/// Which of a conversation's runs an address on this computer is on, by the port it answers or answered at: one running
/// there first, else the newest that answered there, as its runs and its thread's cards say. A run of a branch's copy
/// isn't one: running it again fetches its branch, which the page doesn't know.
pub fn run_at(address: &str, runs: &ConversationRuns<'_>) -> Option<PageRun> {
    let port = port_here(address)?;
    let project_id = runs.project_id?.to_owned();
    let at = |url: &Option<String>| url.as_deref().and_then(port_here) == Some(port);
    let own = || {
        runs.launches
            .iter()
            .filter(|launch| launch.branch.is_none() && at(&launch.url))
    };
    if let Some(launch) = own().find(|one| one.ended.is_none()).or(own().next_back()) {
        return Some(PageRun {
            project_id,
            opened: run_opened_of(launch),
        });
    }
    let card = (runs.cards.iter())
        .rev()
        .find(|one| one.r#ref.is_none() && at(&one.url))?;
    Some(PageRun {
        project_id,
        opened: RunOpen {
            id: card.launch_id.clone(),
            shown: card.shown.clone(),
            task_id: card.task_id.clone(),
            runnable_id: card.runnable_id.clone(),
        },
    })
}

/// Where a page goes back to on a run started again: the new run's address, with the path, query and fragment it was at,
/// as a direction picked on a prototype is. A run on a worker answers at an address of Althar's own, which says none of
/// that: its own.
pub fn spot_on(was: &str, next: &str) -> String {
    let (Some(was), Some(mut after)) = (local(was), local(next)) else {
        return next.to_owned();
    };
    after.set_path(was.path());
    after.set_query(was.query());
    after.set_fragment(was.fragment());
    after.to_string()
}

/// Whether a link opens beside the conversation, as the person keeps links.
pub fn link_opens_beside(links: Links, address: &str) -> bool {
    links == Links::Beside || (links == Links::Local && is_local_address(address))
}

/// Where a link pressed in the thread goes.
pub fn link_goes(address: &str, links: Links, runs: Option<&ConversationRuns<'_>>) -> Goes {
    if let Some(runs) = runs.filter(|runs| runs.again)
        && let Some(known) = run_at(address, runs)
        && !(runs.launches.iter()).any(|one| one.id == known.opened.id && one.ended.is_none())
    {
        return Goes::Again(known);
    }
    if link_opens_beside(links, address) {
        Goes::Beside(None)
    } else {
        Goes::Outside
    }
}

/// Where a run's address goes, with what is known of the run: said, or found by its address among those running.
pub fn run_goes(
    address: &str,
    known: Option<RunOpen>,
    runs: Option<&ConversationRuns<'_>>,
) -> Goes {
    Goes::Beside(known.or_else(|| {
        (runs?.launches.iter())
            .find(|one| one.url.as_deref() == Some(address))
            .map(run_opened_of)
    }))
}

/// What a link says it does, for assistive technology; nothing of its own where every link opens in the browser.
pub fn link_note(links: Links, address: &str) -> Option<&'static str> {
    let text = words().app.conversation.thread_host;
    match links {
        Links::Outside => None,
        _ if link_opens_beside(links, address) => Some(text.beside),
        _ => Some(text.outside),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use althar_contract::{LaunchEnded, RunItemContentRef, RunItemContentRefKind};

    fn launch(id: &str, url: &str, ended: bool) -> Launch {
        Launch {
            id: id.into(),
            url: Some(url.into()),
            ended: ended.then(LaunchEnded::default),
            ..Launch::default()
        }
    }

    fn runs<'a>(launches: &'a [Launch], cards: &'a [RunItemContent]) -> ConversationRuns<'a> {
        ConversationRuns {
            launches,
            project_id: Some("project-1"),
            cards,
            again: true,
        }
    }

    #[test]
    fn a_page_on_this_computer_is_local_and_nothing_else_is() {
        for address in [
            "http://localhost:5173/a",
            "https://app.localhost",
            "http://LOCALHOST.:80",
            "http://127.0.0.1",
            "http://[::1]:3000/",
            "http://me:secret@localhost/",
        ] {
            assert!(is_local_address(address), "{address}");
        }
        for address in [
            "https://althar.dev",
            "file:///etc/hosts",
            "ftp://localhost",
            "localhost:5173",
            "https://localhost.example.com",
            "http://127.0.0.2",
        ] {
            assert!(!is_local_address(address), "{address}");
        }
    }

    #[test]
    fn a_link_goes_where_the_person_keeps_links() {
        let (here, web) = ("http://localhost:5173/", "https://althar.dev/");
        let goes = |address, links| link_goes(address, links, None);
        assert_eq!(goes(here, Links::Local), Goes::Beside(None));
        assert_eq!(goes(web, Links::Local), Goes::Outside);
        assert_eq!(goes(web, Links::Beside), Goes::Beside(None));
        assert_eq!(goes(here, Links::Outside), Goes::Outside);
        assert_eq!(link_note(Links::Outside, web), None);
        assert_ne!(link_note(Links::Local, web), link_note(Links::Local, here));
    }

    #[test]
    fn a_link_to_a_run_that_stopped_starts_it_again_and_one_running_only_opens() {
        let stopped = [
            launch("old", "http://localhost:4000/", true),
            launch("new", "http://localhost:4000/", true),
        ];
        let Goes::Again(run) = link_goes(
            "http://localhost:4000/b?c#d",
            Links::Outside,
            Some(&runs(&stopped, &[])),
        ) else {
            panic!("it is run again, whatever the person keeps for links");
        };
        assert_eq!((&*run.project_id, &*run.opened.id), ("project-1", "new"));

        let running = [
            launch("on", "http://localhost:4000/", false),
            launch("off", "http://localhost:4000/", true),
        ];
        assert_eq!(
            link_goes(
                "http://localhost:4000/b",
                Links::Local,
                Some(&runs(&running, &[]))
            ),
            Goes::Beside(None)
        );
    }

    #[test]
    fn a_run_gone_since_is_known_by_its_card_unless_it_was_a_branchs() {
        let card = RunItemContent {
            launch_id: "gone".into(),
            url: Some("http://localhost/".into()),
            ..RunItemContent::default()
        };
        let branchs = RunItemContent {
            launch_id: "branch".into(),
            r#ref: Some(RunItemContentRef {
                kind: RunItemContentRefKind::Branch,
                which: "feature".into(),
                extra: Default::default(),
            }),
            ..card.clone()
        };
        let cards = [card, branchs];
        let found = run_at("http://localhost:80/x", &runs(&[], &cards)).expect("its card");
        assert_eq!(found.opened.id, "gone");
        assert_eq!(run_at("http://localhost:81/", &runs(&[], &cards)), None);
        assert_eq!(run_at("https://althar.dev/", &runs(&[], &cards)), None);
    }

    #[test]
    fn a_runs_address_is_always_beside_with_the_run_answering_there() {
        let running = [launch("on", "http://localhost:4000/", false)];
        let Goes::Beside(Some(run)) =
            run_goes("http://localhost:4000/", None, Some(&runs(&running, &[])))
        else {
            panic!("beside, its run known");
        };
        assert_eq!(run.id, "on");
    }

    #[test]
    fn a_page_goes_back_to_the_spot_it_was_at() {
        assert_eq!(
            spot_on("http://localhost:4000/b?c=1#d", "http://localhost:5000/"),
            "http://localhost:5000/b?c=1#d"
        );
        let worker = "https://preview.althar.dev/x";
        assert_eq!(spot_on("http://localhost:4000/b", worker), worker);
    }
}
