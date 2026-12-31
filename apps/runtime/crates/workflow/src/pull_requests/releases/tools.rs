//! The release tools, a lead's and the coordinator's alike (`releaseTools`, packages/runtime/src/workflow/pullRequests/
//! coordinatorReleases.ts). What each is, its words and its input, is the catalog's (`althar_tools::catalog`).

use std::sync::LazyLock;

use althar_record::json::Json;
use althar_tools::registry::Handlers;
use althar_tools::takes::Takes as Reads;

use super::super::tools::{Asked, PullRequestTools, Tools};
use super::TagAsked;
use crate::changes::lead_tags::read_by;
use crate::errands::taking::ToDo;
use crate::failed::Failed;

/// What a tag on the host is asked for with: the coordinator's `push_tag`, whose input the catalog reads.
static ON_HOST: LazyLock<Reads> = LazyLock::new(|| {
    let takes = r#"{"type":"object","fields":[["tag",{"type":"string"}],["repository",{"type":"one","of":[{"type":"one","of":[{"type":"string"},{"type":"null"}]},{"type":"undefined"}]},true],["commit",{"type":"one","of":[{"type":"one","of":[{"type":"string"},{"type":"null"}]},{"type":"undefined"}]},true],["move",{"type":"one","of":[{"type":"boolean"},{"type":"undefined"}]},true],["delete",{"type":"one","of":[{"type":"boolean"},{"type":"undefined"}]},true],["message",{"type":"one","of":[{"type":"string"},{"type":"undefined"}]},true],["errand",{"type":"one","of":[{"type":"string"},{"type":"undefined"}]},true],["step",{"type":"one","of":[{"type":"string"},{"type":"undefined"}]},true]]}"#;
    serde_json::from_str(takes).expect("what a tag on the host takes")
});

/// Those that go on the person's word: each says what it would do, which the errands decide on.
pub fn asked_for(tools: &PullRequestTools) -> Handlers<ToDo> {
    let [tags, approves, publishes, branches, opens] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with_asked_for("push_tag (coordinator)", move |call| {
            tags.clone()
                .asks(call, |tools: Tools, asked: Asked| async move {
                    let (given, project) = (&asked.given, asked.project());
                    let tag = TagAsked::of(given);
                    let wanted = tools.projects.tag_on_host(&tools.changes, project, tag);
                    Ok(wanted.await?.on_word("push_tag", given))
                })
        })
        .with_asked_for("approve_release_run", move |call| {
            approves
                .clone()
                .asks(call, |tools: Tools, asked: Asked| async move {
                    let (given, project) = (&asked.given, asked.project());
                    let wanted = tools.projects.approve_run(project, given).await?;
                    Ok(wanted.on_word("approve_release_run", given))
                })
        })
        .with_asked_for("publish_release", move |call| {
            publishes
                .clone()
                .asks(call, |tools: Tools, asked: Asked| async move {
                    let (given, project) = (&asked.given, asked.project());
                    let wanted = tools.projects.publish_release(project, given).await?;
                    Ok(wanted.on_word("publish_release", given))
                })
        })
        .with_asked_for("create_branch", move |call| {
            branches
                .clone()
                .asks(call, |tools: Tools, asked: Asked| async move {
                    let (given, project) = (&asked.given, asked.project());
                    let wanted = tools.projects.create_branch(&tools.changes, project, given);
                    Ok(wanted.await?.on_word("create_branch", given))
                })
        })
        .with_asked_for("open_pull_request", move |call| {
            opens
                .clone()
                .asks(call, |tools: Tools, asked: Asked| async move {
                    let (given, project) = (&asked.given, asked.project());
                    let wanted = tools.projects.open_pull_request(project, given).await?;
                    Ok(wanted.on_word("open_pull_request", given))
                })
        })
}

impl Tools {
    /// A lead's tag: without the person's word, they are asked on a card; on it, the lead's own, where it made one and nothing else
    /// is asked, else Althar's on the host, as an errand's step is.
    async fn push_tag_for_lead(&self, asked: &Asked) -> Result<String, Failed> {
        let (task, given) = (asked.task()?, &asked.given);
        let named = |name: &str| {
            let is_none = |value: &Json| matches!(value, Json::Null | Json::Bool(false));
            given.get(name).is_some_and(|value| !is_none(value))
        };
        if !named("message") && !named("errand") {
            return self
                .changes
                .push_tag_asking(task, given, &asked.access)
                .await;
        }
        let elsewhere = ["errand", "commit", "move", "delete"];
        let own = match elsewhere.into_iter().any(named) {
            true => None,
            false => self.changes.own_tag_on_word(task, given).await?,
        };
        let wanted = match own {
            Some(own) => own,
            None => {
                read_by(&ON_HOST, given)?;
                let tag = TagAsked::of(given);
                self.projects
                    .tag_on_host(&self.changes, asked.project(), tag)
                    .await?
            }
        };
        let todo = wanted.on_word("push_tag", given);
        self.errands.execute(&asked.access, todo).await
    }
}

/// Those that go in any turn.
pub fn handlers<A>(tools: &PullRequestTools) -> Handlers<A> {
    let [reads, steps, reruns, tags] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("push_tag (lead)", move |call| {
            tags.clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    tools.push_tag_for_lead(&asked).await
                })
        })
        .with("read_release", move |call| {
            reads
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let of = (
                        asked.text("tag").unwrap_or_default(),
                        asked.text("repository"),
                    );
                    tools.projects.read_release(asked.project(), of).await
                })
        })
        .with("read_release_steps", move |call| {
            steps
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let named = asked.text("repository");
                    tools
                        .projects
                        .read_release_steps(asked.project(), named, &tools.worktree_root.now())
                        .await
                })
        })
        .with("rerun_failed_jobs", move |call| {
            reruns
                .clone()
                .done(call, |tools: Tools, asked: Asked| async move {
                    let of = (
                        asked.text("tag").unwrap_or_default(),
                        asked.text("repository"),
                        asked.text("workflow"),
                    );
                    tools.projects.rerun_failed_jobs(asked.project(), of).await
                })
        })
}
