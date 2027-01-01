//! What a session is given beside its brief and Althar's tools (`Outfit`): the skills of Althar's store and the person's own
//! servers, as they are ticked for its role (`AgentTools`), and what a lead's sandbox lets through from the start, worked
//! out from the folders it works in (`workedOutReach`, packages/runtime/src/policy/rules/sandboxReach.ts).

use std::collections::BTreeSet;
use std::path::PathBuf;

use althar_agents::connection::{McpServer, ServerNotice};
use althar_agents::servers::SyncedAgent;
use althar_rt_place::agents::tools::{AgentTools, HeldSkills};
use althar_rt_place::policy::permissions::Reach;
use althar_rt_place::policy::worked_out::places;
use althar_rt_place::worktrees::on_disk;
use althar_rt_sessions::sessions::ports::{
    ForSession, GivenSkill, GivenSkills, OmittedSkill, Outfit,
};
use althar_rt_store::failures::Failure;
use althar_rt_store::{Failures, Instance, Lane, Reads};
use althar_rules::system::Machine;
use althar_skills::SkillError;
use futures_util::future::BoxFuture;

/// What is said where the skills couldn't be laid out for a reason that isn't the person's.
const NOT_LAID_OUT: &str = "Althar couldn't lay them out. Its log has the details.";

/// The person's own servers and skills, and the project's folders.
pub struct Own {
    pub tools: AgentTools,
    pub reads: Reads,
    pub instance: Instance,
    pub failures: Failures,
}

impl Outfit for Own {
    fn skills<'a>(
        &'a self,
        session: ForSession<'a>,
        held: BTreeSet<String>,
    ) -> BoxFuture<'a, Result<Option<GivenSkills>, String>> {
        Box::pin(async move {
            let folders: Vec<PathBuf> = session.folders.into_iter().map(PathBuf::from).collect();
            let agent = session.agent;
            let laid_out = (self.tools).run_skills(agent, session.session_id, folders, held);
            let run = laid_out.await.map_err(|failed| match failed {
                SkillError::Refused(why) => why,
                SkillError::Store(failed) => {
                    self.failures.report(Failure {
                        place: "skills".into(),
                        agent: Some(agent.id.clone()),
                        name: "StoreFailed".into(),
                        message: failed.to_string(),
                    });
                    NOT_LAID_OUT.to_owned()
                }
            })?;
            Ok(run.map(|run| {
                let given = run.given.into_iter().map(|skill| GivenSkill {
                    id: skill.id,
                    tree_hash: skill.tree_hash,
                });
                let omitted = run.omitted.into_iter().map(|skill| OmittedSkill {
                    id: skill.id,
                    missing: skill.missing,
                });
                GivenSkills {
                    folder: run.folder,
                    session_id: session.session_id.to_owned(),
                    given: given.collect(),
                    omitted: omitted.collect(),
                }
            }))
        })
    }

    fn skills_over<'a>(&'a self, skills: &'a GivenSkills) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let session_id = skills.session_id.as_str();
            if let Err(error) = self.tools.run_skills_over(session_id).await {
                tracing::warn!(session = session_id, %error, "A session's skills couldn't be thrown away");
            }
        })
    }

    fn held_skills<'a>(&'a self, session: ForSession<'a>) -> BoxFuture<'a, HeldSkills> {
        Box::pin((self.tools).held_skills_for(session.role, session.project_id))
    }

    fn servers<'a>(
        &'a self,
        session: ForSession<'a>,
        http: bool,
        repositorys: bool,
    ) -> BoxFuture<'a, Vec<McpServer>> {
        Box::pin(async move {
            let (role, project_id) = (session.role, session.project_id);
            let given = self.tools.servers_for(role, project_id, http, repositorys);
            given.await.servers
        })
    }

    fn server_said(&self, server: &ServerNotice, why: &str) {
        let keeper = SyncedAgent::ALL
            .into_iter()
            .find(|agent| agent.word() == server.keeper);
        if let Some(keeper) = keeper {
            (self.tools).server_said(keeper, &server.name, server.status, Some(why));
        }
    }

    fn reach<'a>(
        &'a self,
        project_id: &'a str,
        task_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<Reach>> {
        Box::pin(async move {
            let (instance, project_id) = (self.instance.clone(), project_id.to_owned());
            let task_id = task_id.map(str::to_owned);
            let read = self.reads.run(Lane::Interactive, move |connection| {
                places(connection, &instance, &project_id, task_id.as_deref())
            });
            match read.await {
                Ok(places) => on_disk(move || places.reach(&Machine::local())).await,
                Err(error) => {
                    tracing::warn!(%error, "What a sandbox lets through from the start couldn't be read");
                    None
                }
            }
        })
    }
}
