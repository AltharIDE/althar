//! The agents a worker runs (apps/host/src/worker/workerAgents.ts; docs/plans/agents-on-first-use.md): every one Althar runs as
//! a program of its own, each found as on any computer. The person's own install on the worker where it fits; else the program
//! a release from before agents came on first use carries beside its adapter; else the copy Althar downloads, kept under the
//! worker's own folder and reused until its pin moves. Nothing of an agent ships in a worker's release but its adapter.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use althar_agents::connection::{
    ConnectOptions, Connector, Decided, NewSessionOptions, PermissionDecision, Transport,
};
use althar_agents::processes::clean_up;
use althar_agents::programs::installs::{Located, Whose};
use althar_agents::registry::{Agent, LaunchSpec, Registry, Role, SessionOptions};
use althar_agents::sign_in::{SignInStatus, sign_in_check};
use althar_agents::system::Variables;
use althar_rt_place::agents::installs::{Installs, Progress};
use futures_util::future::join_all;
use serde::Serialize;

use super::check::WorkerCheck;
use super::{Failed, Line, Worker, registry, sh_quoted};

/// How long an agent a check starts has to say its models.
const STARTS_WITHIN: Duration = Duration::from_secs(60);

/// An agent as a worker has it.
pub(super) struct WorkerAgent {
    /// Every command it runs pointed at its program: the one found, else where Althar keeps it.
    pub agent: Agent,
    /// Whether its program is on the worker.
    pub is_installed: bool,
    /// Althar can download it for this worker.
    pub is_downloadable: bool,
}

impl WorkerAgent {
    pub(super) fn id(&self) -> &str {
        &self.agent.id
    }
}

/// An agent, as its worker's setup lists it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Listed {
    pub id: String,
    name: String,
    pub installed: bool,
    downloadable: bool,
    pub signed_in: bool,
    /// It can't say whether it is signed in.
    pub unknown: bool,
    /// Its own sign-in where it has none inside Althar: the command to run on the worker, as it would be typed there.
    #[serde(skip_serializing_if = "Option::is_none")]
    login: Option<String>,
}

/// What a sign-in of its own, in a terminal, is run by; none for an agent that signs in inside Althar, or has none.
pub(super) fn terminal_login(agent: &Agent) -> Option<String> {
    let login = agent.login();
    (agent.sign_in.in_app.is_none() && !login.is_empty()).then(|| home_said(&login, agent))
}

/// A command as the worker's shell takes it, its home folder said `~`: shorter to read and to copy.
fn home_said(command: &str, agent: &Agent) -> String {
    let home = &agent.computer().home;
    let rest = command.strip_prefix(home.as_str());
    match rest.filter(|rest| rest.starts_with('/')) {
        Some(rest) => format!("~{rest}"),
        None => command.to_owned(),
    }
}

/// An agent found for a release, its commands pointed at its program.
fn found(agent: &Agent, installs: &Installs) -> WorkerAgent {
    let located = installs.locate(agent);
    let name = agent.cli.as_ref().map_or(&agent.id, |cli| &cli.name);
    let is_installed = located.is_some();
    // Where it isn't on the worker yet, its launch names where Althar will keep it, or its command by name, as the person's own
    // install would be found on the run's PATH.
    let at = located.unwrap_or_else(|| {
        let kept = installs.kept_at(agent);
        Located {
            whose: match kept {
                Some(_) => Whose::Althar,
                None => Whose::Theirs,
            },
            command: kept.unwrap_or_else(|| name.clone()),
            out: None,
        }
    });
    WorkerAgent {
        is_downloadable: installs.state(agent).downloadable,
        agent: agent.located(Arc::new(move || Some(at.clone()))),
        is_installed,
    }
}

/// The agents a download didn't bring, which its words say.
pub(super) fn cannot_download(words: impl Into<String>) -> Failed {
    Failed::new("CannotDownload", words)
}

impl Worker {
    fn found_in(&self, registry: &Registry) -> Vec<WorkerAgent> {
        let installs = self.installs();
        let programs = registry.agents().iter().filter(|agent| agent.cli.is_some());
        programs.map(|agent| found(agent, &installs)).collect()
    }

    /// Every agent the worker runs, as the release this runs from has it, found now.
    pub(super) fn agents(&self) -> Vec<WorkerAgent> {
        self.found_in(self.registry())
    }

    /// Each agent as a small program of its own, as `agents.conf` names it: the launch Althar gives it on a workspace, its paths
    /// by the worker's `current`, so it keeps working across an update. An update runs it from the release before, for the one
    /// it moves to.
    pub(super) fn write_agents(&self) -> Result<(), Failed> {
        let (folder, current) = (&self.folder, self.current());
        let release = fs::canonicalize(&current)?;
        let running = fs::canonicalize(&self.running)?;
        let at = |path: &str| stable(&stable(path, &running, &current), &release, &current);
        let programs = self.private(&folder.join("agents"))?;
        let mut lines = vec![folder.join("workspaces").to_string_lossy().into_owned()];
        let had = fs::read_dir(&programs)?.flatten();
        let mut had: HashSet<String> = had
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        let registry = registry(&self.computer, &release, None)?;
        let keep_path = format!(
            "if [ -z \"${{PATH:-}}\" ]; then PATH={}; fi\nexport PATH",
            sh_quoted(&self.worker_path(&current))
        );
        // Every agent, its program there or not yet: the workspace sees each the worker can run, and places a task only on one
        // signed in and started by its check. Bringing a program later changes its launch, never this list.
        for WorkerAgent { agent, .. } in self.found_in(&registry) {
            had.remove(&agent.id);
            let spec = agent.launch();
            let spec = spec.map_err(|error| Failed::new("Failed", error.to_string()))?;
            let env = spec.env.iter().filter(|(name, _)| *name != "PATH");
            let env: String = env
                .map(|(name, value)| format!("export {name}={}\n", sh_quoted(&at(value))))
                .collect();
            let words = [spec.command].into_iter().chain(spec.args);
            let words: Vec<String> = words.map(|word| sh_quoted(&at(&word))).collect();
            let script = format!(
                "#!/bin/sh\n{env}{keep_path}\nexec {} \"$@\"\n",
                words.join(" ")
            );
            let path = programs.join(&agent.id);
            self.keep(&format!("agents/{}", agent.id), &script)?;
            #[cfg(unix)]
            fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            lines.push(format!("*\t{}\t{}", agent.id, path.display()));
        }
        // An agent whose program the release no longer has runs no more here.
        for gone in had {
            let _ = fs::remove_file(programs.join(gone));
        }
        self.keep("agents.conf", &(lines.join("\n") + "\n"))
    }

    /// The lines of a file of names, one each.
    pub(super) fn names_in(&self, file: &str) -> Result<Vec<String>, Failed> {
        let kept = self.kept(file, 4096)?.unwrap_or_default();
        let names = kept.split('\n').filter(|name| !name.is_empty());
        Ok(names.map(str::to_owned).collect())
    }

    /// Which agents are signed in, kept where the worker reads it at each hello.
    pub(super) async fn check_agents(&self) -> Result<Vec<Listed>, Failed> {
        // One that can't say whether it is signed in counts as signed in once the worker's check started it and it offered its
        // models, until a check finds it doesn't start.
        let started = self.names_in("started")?;
        let agents = self.agents();
        let checked = agents.iter().map(async |one| {
            // One whose program isn't here yet comes with its sign-in, and runs nothing till then.
            let status = match one.is_installed {
                false => SignInStatus::SignedOut,
                true => {
                    let home = Variables::none();
                    sign_in_check(&one.agent, &home, self.spawner.as_ref())
                        .await
                        .status
                }
            };
            let id = one.id().to_owned();
            let unknown = status == SignInStatus::Unknown;
            Listed {
                name: one.agent.name.clone(),
                installed: one.is_installed,
                downloadable: one.is_downloadable,
                signed_in: status == SignInStatus::SignedIn || (unknown && started.contains(&id)),
                unknown,
                login: terminal_login(&one.agent),
                id,
            }
        });
        let listed = join_all(checked).await;
        let signed_in = listed.iter().filter(|agent| agent.signed_in);
        let now: String = signed_in.map(|agent| format!("{}\n", agent.id)).collect();
        if self.kept("signed-in", 4096)?.as_ref() != Some(&now) {
            self.keep("signed-in", &now)?;
        }
        Ok(listed)
    }

    pub(super) async fn list_agents(&self) -> Result<(), Failed> {
        let agents = self.check_agents().await?;
        let line = Line::state("agents", "done").with("agents", agents);
        self.out.line(line);
        Ok(())
    }

    /// The releases on this computer a program may be lent from: the one the worker runs first.
    fn releases_here(&self) -> Vec<PathBuf> {
        let current = self.current_release();
        let others = fs::read_dir(&self.program).into_iter().flatten().flatten();
        let others = others.filter(|entry| {
            // By name: `current` is a real path, which a folder reached through a link doesn't spell the same.
            let name = entry.file_name();
            let is_current = current.as_deref().and_then(Path::file_name) == Some(&name);
            name.to_string_lossy().starts_with("bundle-") && !is_current
        });
        let others: Vec<PathBuf> = others.map(|entry| entry.path()).collect();
        current.into_iter().chain(others).collect()
    }

    /// Brings an agent's program onto the worker: adopted from a release on this computer that carries the one pinned, else
    /// downloaded, checked and kept. How, or what stopped it in a sentence.
    async fn bring(&self, id: &str, progress: Option<Progress>) -> Result<&'static str, String> {
        let installs = self.installs();
        let agent = self.registry().get(id);
        let agent = agent.ok_or("This worker has no such agent.")?;
        for release in self.releases_here() {
            let theirs = registry(&self.computer, &release, None).ok();
            // Its package's folder: its program's path, without the program's own path in the package.
            let bundled = theirs.as_ref().and_then(|theirs| theirs.get(id)?.bundled());
            let packages = release.join("node_modules");
            let package = bundled
                .as_deref()
                .filter(|program| program.starts_with(&packages) && program.exists())
                .and_then(|program| {
                    let mut folders = program.ancestors().skip(1);
                    folders.find(|folder| folder.join("package.json").is_file())
                });
            let Some(package) = package else { continue };
            let adopted = installs.adopt(agent, package).await;
            if adopted.map_err(|failed| failed.summary)? {
                return Ok("adopted");
            }
        }
        let installed = installs.install(agent, progress).await;
        installed.map_err(|failed| failed.summary)?;
        Ok("downloaded")
    }

    /// An agent's own program onto the worker, where it isn't there yet, said as its sign-in's `getting` steps; then its launch
    /// names it. One Althar can't download is the person's to install there, which it says.
    pub(super) async fn bring_agent(&self, one: &WorkerAgent) -> Result<(), Failed> {
        if one.is_installed {
            return Ok(());
        }
        let name = one.agent.name.clone();
        if !one.is_downloadable {
            let guide = one.agent.cli.as_ref().and_then(|cli| cli.guide.as_ref());
            let guide = guide.map_or_else(String::new, |guide| format!(" ({guide})"));
            let words = format!(
                "{name} isn’t on this worker, and Althar can’t download it there. Install it on the worker{guide}, then sign it in."
            );
            return Err(Failed::new("NotInstalled", words).at("sign-in"));
        }
        let (out, named) = (self.out.clone(), name.clone());
        let getting = move |bytes: u64, total: Option<u64>| {
            let line = Line::step("sign-in").with("kind", "getting");
            let line = line.with("name", &named).with("bytes", bytes);
            out.line(line.maybe("totalBytes", total));
        };
        getting(0, None);
        // Once a second at most.
        let said = Mutex::new(None::<Instant>);
        let progress: Progress = Arc::new(move |bytes, total| {
            let mut said = said.lock().unwrap_or_else(PoisonError::into_inner);
            if said.is_some_and(|said| said.elapsed() < Duration::from_secs(1)) {
                return;
            }
            *said = Some(Instant::now());
            getting(bytes, total);
        });
        let brought = self.bring(one.id(), Some(progress)).await;
        brought.map_err(|words| cannot_download(words).at("sign-in"))?;
        let line = Line::step("sign-in")
            .with("kind", "got")
            .with("name", &name);
        self.out.line(line);
        // Its launch names it now; with no release current yet, nothing launches, and enrolling writes them.
        match self.current_release() {
            Some(_) => self.write_agents(),
            None => Ok(()),
        }
    }

    /// The programs of the agents signed in here, and of those `wanted`, there for this release before the worker runs on it. One
    /// that can't be brought is said, and the rest go on.
    pub(super) async fn prepare_agents(&self, wanted: &[String]) -> Result<(), Failed> {
        let mut ids = self.names_in("signed-in")?;
        ids.extend(wanted.iter().cloned());
        let listed = self.agents();
        let mut done = HashSet::new();
        for id in &ids {
            let agent = listed.iter().find(|one| one.id() == id);
            let missing = agent.is_some_and(|one| !one.is_installed && one.is_downloadable);
            if !missing || !done.insert(id) {
                continue;
            }
            let said = |state| Line::state("prepare", state).with("agent", id);
            self.out.line(said("started"));
            self.out.line(match self.bring(id, None).await {
                Ok(how) => said("done").with("how", how),
                Err(words) => said("failed")
                    .with("code", "CannotDownload")
                    .with("message", words),
            });
        }
        Ok(())
    }

    /// Starts an agent by the worker's own program for it, in an empty folder, as a run would: the models it offers, each by its
    /// id and name; or what stopped it, in its words.
    pub(super) async fn start_once(
        &self,
        id: &str,
        path: &str,
        sandbox_starts: bool,
    ) -> Result<Vec<(String, String)>, String> {
        let folder = althar_kit::files::private_temp("althar-worker-check-");
        let folder = folder.map_err(|error| error.to_string())?;
        let program = self.folder.join("agents").join(id);
        let spec = LaunchSpec {
            env: [("PATH", path)].into_iter().collect(),
            ..LaunchSpec::new(program.to_string_lossy(), [] as [&str; 0])
        };
        let registry = registry(&self.computer, &self.running, Some(sandbox_starts));
        let registry = registry.map_err(|error| error.message)?;
        let agent = registry.get(id).ok_or("This worker has no such agent.")?;
        let connector = Connector::new(&self.processes);
        let asked = self.models_of(agent, spec, folder.path(), &connector);
        let asked = tokio::time::timeout(STARTS_WITHIN, asked).await;
        connector.close().await;
        clean_up(&folder.keep(), "where an agent was checked");
        asked.unwrap_or_else(|_| Err("Operation timed out after '1m'".to_owned()))
    }

    async fn models_of(
        &self,
        agent: &Agent,
        spec: LaunchSpec,
        cwd: &Path,
        connector: &Connector,
    ) -> Result<Vec<(String, String)>, String> {
        let options = ConnectOptions {
            transport: Transport::Process {
                spec: Box::new(spec),
                cwd: cwd.to_owned(),
                expected_version: None,
                capture: None,
                stderr: None,
            },
            checkpoint: None,
            // It is never prompted, so it has nothing to ask.
            on_permission: Arc::new(|_| {
                let decision = PermissionDecision {
                    decision: Decided::Reject,
                    reason: None,
                    decided_by: None,
                };
                Box::pin(std::future::ready(decision))
            }),
            permissions: agent.permissions.clone(),
            fails_in_text: None,
            on_question: None,
            on_spawn: None,
        };
        let connection = connector.connect(options).await;
        let connection = connection.map_err(|error| error.to_string())?;
        let meta = agent.session_meta(Role::Lead, &SessionOptions::default());
        let session = connection.new_session(NewSessionOptions {
            cwd: cwd.to_string_lossy().into_owned(),
            mode: agent.modes.ask.clone(),
            mode_option_id: Some(agent.options.mode.clone()),
            meta: meta.and_then(|meta| meta.as_object().cloned()),
            ..NewSessionOptions::default()
        });
        let session = session.await.map_err(|error| error.to_string());
        let models = session.map(|session| {
            let options = session.options();
            // The agent's own `model` option, or the first in its category.
            let own = Some(&agent.options.model);
            let own = options.iter().find(|one| Some(&one.id) == own);
            let first = || {
                let mut all = options.iter();
                all.find(|one| one.category.as_deref() == Some("model"))
            };
            let choices = own.or_else(first).map(|option| &option.choices);
            let choices = choices.into_iter().flatten();
            choices
                .map(|choice| (choice.value.clone(), choice.name.clone()))
                .collect()
        });
        connection.close().await;
        models
    }

    /// The whole check, said as a step: `check done` with what it found, by agent.
    pub(super) async fn check(&self, wanted: &[String]) -> Result<WorkerCheck, Failed> {
        self.out.line(Line::state("check", "started"));
        self.drop_timer().await;
        // An agent signed in here whose program went missing comes back first, as an update would have brought it.
        let _ = self.prepare_agents(wanted).await;
        if !wanted.is_empty() {
            self.write_agents()?;
        }
        let listed = self.check_agents().await?;
        let ids = |which: fn(&Listed) -> bool| -> HashSet<String> {
            let which = listed.iter().filter(|agent| which(agent));
            which.map(|agent| agent.id.clone()).collect()
        };
        // One that can't say is tried: started, it is signed in; not, it isn't.
        let unknown = ids(|agent| agent.unknown && agent.installed);
        let tried = &ids(|agent| agent.signed_in) | &unknown;
        let seen = |sandbox: &super::check::Sandbox| {
            let line = Line::state("sandbox", "seen").with("sandbox", sandbox);
            self.out.line(line);
        };
        let mut found = self.check_worker(&self.agents(), &tried, seen).await?;
        let mut proven = String::new();
        for agent in found
            .agents
            .iter_mut()
            .filter(|agent| unknown.contains(&agent.id))
        {
            agent.signed_in = matches!(agent.started, Some(Ok(())));
            if agent.signed_in {
                proven.push_str(&format!("{}\n", agent.id));
            }
        }
        self.keep("started", &proven)?;
        self.check_agents().await?;
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Said<'a> {
            id: &'a str,
            name: &'a str,
            signed_in: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            started: Option<bool>,
            #[serde(skip_serializing_if = "Option::is_none")]
            message: Option<&'a str>,
            models: usize,
        }
        let agents = found.agents.iter().map(|agent| Said {
            id: &agent.id,
            name: &agent.name,
            signed_in: agent.signed_in,
            started: agent.started.as_ref().map(Result::is_ok),
            message: (agent.started.as_ref())
                .and_then(|started| started.as_ref().err().map(String::as_str)),
            models: agent.models.len(),
        });
        let line = Line::state("check", "done").with("sandbox", &found.sandbox);
        let line = line.with("tools", &found.tools);
        self.out
            .line(line.with("agents", agents.collect::<Vec<_>>()));
        Ok(found)
    }

    /// Whether the check found all a workspace wants of its agents: the sandbox starts, and each wanted is there and starts
    /// where it is signed in. Where it didn't, the worker looks again sooner.
    pub(super) async fn check_wanted(&self, wanted: &[String]) -> Result<bool, Failed> {
        let found = self.check(wanted).await?;
        if wanted.is_empty() {
            return Ok(true);
        }
        let stopped = found.agents.iter().any(|agent| {
            agent.signed_in && matches!(agent.started, Some(Err(_))) && wanted.contains(&agent.id)
        });
        let missing = self.agents().iter().any(|one| {
            one.is_downloadable && !one.is_installed && wanted.iter().any(|id| id == one.id())
        });
        Ok(found.sandbox.starts && !stopped && !missing)
    }

    /// Lets the sandbox start where only root may, with `sudo -n` where this login may without a password; then checks again.
    /// Where it may not, the check's command stays for an administrator to run, and this fails saying so.
    pub(super) async fn allow_sandbox(&self) -> Result<(), Failed> {
        let before = self.check(&[]).await?.sandbox;
        if before.starts {
            return Ok(());
        }
        // The check's own command, as `sudo sh -c '<script>'`: the script alone goes to sudo.
        let fix = before.fix.as_deref();
        let script = fix.and_then(|fix| fix.strip_prefix("sudo sh -c '")?.strip_suffix('\''));
        let Some(script) = script else {
            let words = "Nothing Althar knows lets the sandbox start on this computer.";
            return Err(Failed::new("SandboxUnfixable", words));
        };
        let args = ["-n", "sh", "-c", script];
        let within = Duration::from_secs(30);
        if !self.ran("sudo", &args, None, within).await.ok {
            let words = "This login can’t use sudo without a password here.";
            return Err(Failed::new("NeedsAdministrator", words));
        }
        if !self.check(&[]).await?.sandbox.starts {
            let words = "The sandbox still can’t start after that.";
            return Err(Failed::new("SandboxStillFails", words));
        }
        Ok(())
    }
}

/// A path in a release, as the worker's stable `current` names it: every release has the same layout.
fn stable(path: &str, release: &Path, current: &Path) -> String {
    match Path::new(path).strip_prefix(release) {
        Ok(rest) if rest.as_os_str().is_empty() => path.to_owned(),
        Ok(rest) => current.join(rest).to_string_lossy().into_owned(),
        Err(_) => path.to_owned(),
    }
}
