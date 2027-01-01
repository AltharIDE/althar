//! The commands of a host's releases (apps/host/src/commands/commands.ts): its installation as its operator asks of it, what
//! its updater's service and its launcher run, and its setup over SSH.

use std::path::Path;

use althar_record::{Options, Store};
use althar_rt_host::config::configuration::configured_home;
use althar_rt_host::config::error::{Code, HostError, Hosted};
use althar_rt_host::config::options::{Command, HostOptions};
use althar_rt_host::service::systemd::execute;
use althar_rt_host::service::unit::run_external;
use althar_rt_host::service::vault::has_vault;
use althar_rt_host::setup::{Host, setup_status, setup_workspace};
use althar_rt_host::updates::controller::{
    Purpose, assert_managed, outcome_of, recover, recover_before_start, request, run_queue, status,
};
use althar_rt_host::updates::info::ReleaseInfo;
use althar_rt_host::updates::lock::hold;
use althar_rt_host::updates::preflight::verify_programs;
use althar_rt_host::updates::setup::{Setup, configure_updates};
use althar_rt_host::updates::store::stamp_of;
use althar_rt_host::worker_port::read_workspace_id;
use althar_web::Web;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use super::commands::{Failed, Io, Out};
use super::{say, version};

/// Asks the system for what an update needs of it.
fn asks(
    program: &'static str,
    args: Vec<String>,
    _: Vec<(String, String)>,
) -> BoxFuture<'static, Hosted<()>> {
    Box::pin(async move {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        execute(program, &args).await.map(drop)
    })
}

/// Makes the workspace in a process of its own, whose end lets go of its store for the service that is started next: its id, or
/// why it couldn't.
async fn initialize(options: &HostOptions, io: &Io) -> Result<String, String> {
    let starts = io.starts();
    let (program, first) = starts.split_first().ok_or("This program has no path.")?;
    let mut init = tokio::process::Command::new(program);
    init.args(first).args(["init", "--json"]);
    init.args([
        "--profile",
        &options.profile,
        "--key-file",
        &options.key_file,
    ]);
    if options.worktrees_explicit {
        init.args(["--worktrees", &options.worktrees]);
    }
    init.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let ended = init.output().await.map_err(|error| error.to_string())?;
    if !ended.status.success() {
        // Why comes last, after what its log says.
        let said = String::from_utf8_lossy(&ended.stderr);
        let why = said.lines().next_back().unwrap_or_default();
        return Err(why.to_owned());
    }
    let said = String::from_utf8_lossy(&ended.stdout);
    let made = said.lines().next_back().unwrap_or_default();
    let made: Value = serde_json::from_str(made).unwrap_or_default();
    let id = made["homeId"].as_str().map(str::to_owned);
    id.ok_or_else(|| "The workspace didn’t say which it is.".to_owned())
}

/// Migrates the workspace's database and nothing else: no runtime, agent, connection or API of the release starts while what
/// it does can still be taken back.
async fn prepare(options: &HostOptions, running: &Path, info: &ReleaseInfo) -> Hosted<String> {
    let needs = |words: &'static str| HostError::new(Code::UpdateRecoveryRequired, words);
    let root = Path::new(&options.update_root);
    let installation = assert_managed(root, running, info, Purpose::Prepare)?;
    let options = HostOptions {
        profile: installation.config.profile.clone(),
        worktrees: installation.config.worktrees.clone(),
        worktrees_explicit: true,
        ..options.clone()
    };
    let configured = configured_home(&options, false).await?;
    let profile = Path::new(&configured.profile).to_owned();
    if !has_vault(&profile) {
        return Err(needs(
            "The existing host vault format is invalid or unsupported; it will not be replaced.",
        ));
    }
    let permit = installation.permit();
    let permit =
        permit.map_err(|_| needs("The candidate does not own the database update reservation."))?;
    let expected = installation.config.workspace_id;
    let migrated = tokio::task::spawn_blocking(move || {
        let database = profile.join("althar.sqlite");
        let mut store = Options::file(&database).backups(profile.join("backups"));
        if let Some(permit) = permit {
            store = store.maintenance_token(permit);
        }
        drop(Store::open(store).ok()?);
        Some(read_workspace_id(&database))
    });
    let unmigrated = || {
        let words = "The candidate could not migrate and validate the existing database.";
        HostError::new(Code::UpdateFailed, words)
    };
    let migrated = migrated.await.ok().flatten().ok_or_else(unmigrated)?;
    match migrated {
        Ok(id) if id == expected => Ok(id),
        _ => Err(needs(
            "The migrated database is not the expected workspace.",
        )),
    }
}

pub async fn run(
    command: Command,
    options: &HostOptions,
    io: &Io,
    out: &Out,
) -> Result<(), Failed> {
    let info = ReleaseInfo::here(&version());
    let printed = |info: &ReleaseInfo| serde_json::to_string(info).unwrap_or_default();
    let root = Path::new(&options.update_root);
    let failed = |words: &'static str| HostError::new(Code::UpdateFailed, words);
    match command {
        Command::ReleaseInfo => out.say(&info, &printed(&info)),
        Command::VerifyRelease => {
            verify_programs(&io.running).await?;
            out.say(&info, &printed(&info));
        }
        Command::Setup => {
            let host = Host {
                running: &io.running,
                info: &info,
                path: &io.path,
                say: &say,
            };
            setup_workspace(options, &host, async || initialize(options, io).await).await?;
        }
        Command::SetupStatus => {
            let status = setup_status(options).await?;
            out.say(&status, &status.to_string());
        }
        Command::ConfigureUpdates => {
            let configured = configured_home(options, false).await?;
            let setup = Setup {
                running: &io.running,
                info: &info,
                signed: None,
                path: &io.path,
                run: &run_external,
                asks: &asks,
            };
            let made = configure_updates(&configured, &setup).await?;
            let policy = match made.automatic {
                true => "compatible releases on the next service start",
                false => "explicit apply",
            };
            let words = format!(
                "Verified updates configured at {}.\nApplication policy: {policy}.\nStart the workspace with systemctl --user enable --now {}.service.",
                made.root, options.service_name
            );
            out.say(&made, &words);
        }
        Command::UpdateStatus => {
            let status = status(root)?;
            let recovery = match status.recovery_required {
                true => "\nRecovery is required before the host can start.",
                false => "",
            };
            let words = format!(
                "Installed: {}\nStaged: {}\nApplication policy: {}{recovery}",
                status.version,
                status.staged.as_deref().unwrap_or("none"),
                status.automatic
            );
            out.say(&status, &words);
        }
        Command::Update => {
            let id = request(root, options.apply_update, options.allow_incompatible).await?;
            if !options.wait {
                let words = format!(
                    "Update request queued: {id}.\nUse update-status to inspect the installed and staged release."
                );
                out.say(&json!({ "requestId": id, "state": "queued" }), &words);
                return Ok(());
            }
            let receipt = outcome_of(root, &id).await?;
            let state = serde_json::to_value(receipt.state).unwrap_or_default();
            let on = receipt.version.clone().unwrap_or_else(version);
            let words = format!("Update {}: {on}", state.as_str().unwrap_or_default());
            out.say(&receipt, &words);
        }
        Command::UpdateWorker => {
            if io.update_locked.as_ref() != Some(&options.update_root) {
                return Err(HostError::new(
                    Code::UpdateBusy,
                    "Run the updater through its configured systemd unit, which holds the installation lock.",
                )
                .into());
            }
            held(root, true).await?;
            run_queue(root, &Web::new(io.proxies.clone())).await?;
        }
        Command::RecoverUpdate => {
            let locked = async || {
                let lock = root.join("update.lock").to_string_lossy().into_owned();
                let controller = controller(options).to_string();
                let options = ["--exclusive", "--nonblock", "--conflict-exit-code", "0"];
                let asked = [
                    "recover-locked",
                    "--installation",
                    &root.to_string_lossy(),
                    "--controller-pid",
                    &controller,
                ];
                let starts = io.starts();
                let starts = starts.iter().map(String::as_str);
                let words = options.into_iter().chain(["--no-fork", &lock]);
                let words: Vec<&str> = words.chain(starts).chain(asked).collect();
                execute("/usr/bin/flock", &words).await.map(drop)
            };
            recover(root, locked).await?;
        }
        Command::RecoverLocked => {
            // Another has it, and recovers it or is updating: whoever asked looks at what it left.
            if !held(root, false).await? {
                return Ok(());
            }
            let parent = stamp_of(controller(options));
            let gone = || failed("The managed service process is no longer present.");
            recover_before_start(root, parent.ok_or_else(gone)?).await?;
        }
        Command::PrepareUpdate => {
            let id = prepare(options, &io.running, &info).await?;
            let made = json!({ "homeId": id });
            out.say(&made, &made.to_string());
        }
        // A release is made where the apps are built (apps/host/src/updates/publish.ts), never on a workspace's own computer.
        _ => {
            return Err(HostError::new(
                Code::UnsupportedPlatform,
                "This host makes no releases. Use the build of apps/host.",
            )
            .into());
        }
    }
    Ok(())
}

/// Holds the installation's lock for as long as this runs.
async fn held(root: &Path, wait: bool) -> Hosted<bool> {
    let lock = root.join("update.lock");
    let held = tokio::task::spawn_blocking(move || hold(&lock, wait));
    let held = held.await.ok().and_then(Result::ok);
    held.ok_or_else(HostError::storage)
}

/// The process a service's recovery is for: the one named, else the one that started this.
fn controller(options: &HostOptions) -> i64 {
    match options.controller_pid {
        Some(pid) => i64::try_from(pid).unwrap_or(i64::MAX),
        None => i64::from(std::os::unix::process::parent_id()),
    }
}
