//! Althar's tools over a record, for a test in TypeScript (apps/runtime/compare/tools.test.ts) to hold what agents read
//! of it to what the TypeScript's server says of the same: each tool that only reads, and which of all of them a session
//! is offered. Run with a profile's folder, it is given a session a line, as JSON, and answers each with where to call and
//! by what token; it ends with its input.

use std::collections::BTreeSet;
use std::error::Error;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use althar_git::environment::Environment;
use althar_git::{Git, Parts};
use althar_kit::background::{AfterOpen, Background, Scope};
use althar_kit::clock::SystemClock;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::{Options, Store};
use althar_rt_read::tools::{Named, handlers, session};
use althar_rt_read::{Queries, Reading};
use althar_rt_sessions::briefs::news::{AgentModels, ModelNames};
use althar_rt_store::{ActError, Artifacts, Config, Instance, Lane, ReadError, Reads};
use althar_runtime::tools::SAYS;
use althar_tools::access::{Access, Turn};
use althar_tools::catalog::{Catalog, Role};
use althar_tools::failure::{Failure, Fault};
use althar_tools::guards::Situation;
use althar_tools::registry::Registry;
use althar_tools::server::{Called, Host, ToolServer};
use futures_util::future::{BoxFuture, FutureExt};
use serde_json::{Value, json};

struct Recorded(Queries);

/// The agents the TypeScript's tests have (`fakeAgents`, packages/runtime/tests/support/support.ts), none of which says
/// what models it offers.
struct Fakes;

const FAKES: [&str; 3] = ["claude-code", "codex", "opencode"];

impl Named for Fakes {
    fn agent(&self, id: &str) -> String {
        match FAKES.contains(&id) {
            true => format!("Fake {id}"),
            false => id.to_owned(),
        }
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, ActError>> {
        let named = FAKES.map(|id| AgentModels {
            id: id.to_owned(),
            name: self.agent(id),
            models: Vec::new(),
        });
        async { Ok(ModelNames(named.into())) }.boxed()
    }
}

fn failed(error: ReadError) -> Failure {
    Failure::Failed(Fault::of("SqlError", &error.to_string()))
}

impl Host for Recorded {
    type Action = ();

    fn turn<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Turn, Failure>> {
        let access = access.clone();
        let read = (self.0).read(Lane::Background, move |connection, _| {
            session::turn(connection, &access)
        });
        async { read.await.map_err(failed) }.boxed()
    }

    fn situation<'a>(&'a self, access: &'a Access) -> BoxFuture<'a, Result<Situation, Failure>> {
        let access = access.clone();
        let read = (self.0).read(Lane::Background, move |connection, reading| {
            session::situation(connection, reading, &access)
        });
        async { read.await.map_err(failed) }.boxed()
    }

    fn execute<'a>(
        &'a self,
        _: &'a str,
        _: &'a Access,
        (): (),
    ) -> BoxFuture<'a, Result<String, Failure>> {
        async { Err(Failure::Refused("Nothing is done here.".to_owned())) }.boxed()
    }

    fn called<'a>(&'a self, _: &'a Called) -> BoxFuture<'a, ()> {
        async {}.boxed()
    }
}

/// A session, as the TypeScript's `ToolAccess` has it.
fn access(line: &str) -> Result<Access, Box<dyn Error>> {
    let asked: Value = serde_json::from_str(line)?;
    let text = |key: &str| asked[key].as_str().unwrap_or_default().to_owned();
    Ok(Access {
        role: match asked["role"].as_str() {
            Some("coordinator") => Role::Coordinator,
            Some("lead") => Role::Lead,
            _ => Role::Reviewer,
        },
        project_id: text("projectId"),
        thread_id: text("threadId"),
        session_id: text("sessionId"),
        task_id: asked["taskId"].as_str().map(str::to_owned),
        turn: None,
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let profile = PathBuf::from(std::env::args_os().nth(1).ok_or("give a profile")?);
    let reads = Reads::new(Store::open(Options::file(profile.join("althar.sqlite")))?);
    let instance = reads.run(Lane::Interactive, Instance::read).await?;
    let config = Config {
        worktree_root: profile.join("worktrees").into(),
        artifacts: Artifacts::new(profile.join("artifacts")),
        app_version: "0.0.0-test".to_owned(),
        machine: Size::here(),
    };
    let reading = Reading::new(instance, config, SystemClock::shared());
    let git = Git::new(Parts {
        spawner: Arc::new(Lanes::new()),
        clock: SystemClock::shared(),
        opened: AfterOpen::immediate(),
        environment: Environment::of_this_process(),
    });
    let queries = Queries::new(reading, reads, git);
    let named: Arc<dyn Named> = Arc::new(Fakes);
    let (catalog, read) = (Catalog::althar()?, handlers(&queries, SAYS, &named));
    // Every other tool, done elsewhere or not yet, isn't here.
    let mut others: BTreeSet<String> = catalog.tools.iter().map(|tool| tool.key.clone()).collect();
    for done in read.keys() {
        others.remove(done);
    }
    let registry = Registry::new(catalog, read, &others).map_err(|wrong| format!("{wrong:?}"))?;
    let (background, scope) = (Background::new(SystemClock::shared()), Scope::new());
    let server = ToolServer::start(&background, &scope, registry, Recorded(queries)).await?;
    let mut granted = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let one = server.grant(access(&line?)?, None)?;
        let said = json!({ "url": one.url(), "authorization": one.authorization() });
        println!("{said}");
        std::io::stdout().flush()?;
        granted.push(one);
    }
    scope.close().await;
    Ok(())
}
