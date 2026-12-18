#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<std::process::ExitCode, Box<dyn std::error::Error + Send + Sync>> {
    use althar_worker::{
        agent::{
            AgentConfig, Route, SlotEnd, run_agent_unit, run_agent_unit_with_repository_setup,
            run_agent_unit_with_setup, watch_agent_slot,
        },
        agent_slots::{AgentSlots, serve_streams},
        cleanup::sweep,
        diagnostic::{DiagnosticJournal, read_credentials, run_worker_once},
        grpc::WorkerEnrollment,
        project::{ProjectConfig, run_unit},
        relay::WorkerRelay,
    };
    use std::{cell::Cell, env, io, path::Path, process::ExitCode, time::Duration};

    const USAGE: &str = "Usage: althar-worker serve <worker-folder>\n       althar-worker uninstall [<worker-folder>]\n       althar-worker <https-home:port> <home-id> <worker-id> <home-ca.pem> <worker-cert.pem> <worker-key.pem> <journal-dir> [--relay <wss-url> <relay-token-file> <relay-ca.pem>] [--project-config <private-file> | --agent-config <private-file>] [--watch]";
    let raw = env::args_os().skip(1).collect::<Vec<_>>();
    if let [flag, executable, args @ ..] = raw.as_slice()
        && flag == "--project-unit"
    {
        return Ok(run_unit(Path::new(executable), args).await?);
    }
    if let [flag, executable, args @ ..] = raw.as_slice()
        && flag == "--agent-unit"
    {
        return Ok(run_agent_unit(Path::new(executable), args).await?);
    }
    if let [flag, cols, rows, shell] = raw.as_slice()
        && flag == "--terminal-unit"
    {
        let side = |value: &std::ffi::OsString| {
            value
                .to_str()
                .and_then(|value| value.parse::<u16>().ok())
                .filter(|value| *value > 0)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid terminal size"))
        };
        return Ok(althar_worker::agent_terminal::run_terminal_unit(
            side(cols)?,
            side(rows)?,
            Path::new(shell),
        )
        .await?);
    }
    if let [flag, shell] = raw.as_slice()
        && flag == "--terminal-shell"
    {
        return Ok(althar_worker::agent_terminal::become_terminal_shell(shell)?);
    }
    if let [flag, args @ ..] = raw.as_slice()
        && flag == "--agent-unit-with-repository-setup"
    {
        return Ok(run_agent_unit_with_repository_setup(args).await?);
    }
    if let [flag, folder, count, tail @ ..] = raw.as_slice()
        && flag == "--agent-unit-with-setup"
    {
        let count = count
            .to_str()
            .and_then(|count| count.parse::<usize>().ok())
            .filter(|count| *count < tail.len())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Invalid workspace setup arguments",
                )
            })?;
        let (commands, launch) = tail.split_at(count);
        let (executable, args) = launch.split_first().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Missing agent executable")
        })?;
        return Ok(run_agent_unit_with_setup(
            Path::new(executable),
            args,
            Path::new(folder),
            commands,
        )
        .await?);
    }
    if let [command, folder] = raw.as_slice()
        && command == "serve"
    {
        return serve(Path::new(folder)).await;
    }
    if let [command, rest @ ..] = raw.as_slice()
        && command == "uninstall"
        && rest.len() <= 2
    {
        let folder = match rest.first() {
            Some(folder) => Path::new(folder).to_path_buf(),
            None => althar_worker::uninstall::default_folder()?,
        };
        // Started by the worker its home removed, it names itself: only that worker is taken off.
        let taken = match rest.get(1) {
            Some(expected) => {
                althar_worker::uninstall::uninstall_expecting(&folder, &expected.to_string_lossy())
                    .await
            }
            None => althar_worker::uninstall::uninstall(&folder).await,
        };
        return Ok(match taken {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        });
    }
    let args = raw
        .into_iter()
        .map(|arg| {
            arg.into_string()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, USAGE))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if args == ["--help"] {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
    let Some([address, home_id, worker_id, ca, certificate, key, journal]) = args.get(..7) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE).into());
    };
    let mut relay_files = None;
    let mut project = None;
    let mut agents = None;
    let mut watch = false;
    let mut options = &args[7..];
    loop {
        options = match options {
            [] => break,
            [flag, url, token, ca, rest @ ..] if flag == "--relay" && relay_files.is_none() => {
                relay_files = Some((
                    url,
                    read_credentials(Path::new(token), true)?,
                    read_credentials(Path::new(ca), false)?,
                ));
                rest
            }
            [flag, path, rest @ ..] if flag == "--project-config" && project.is_none() => {
                project = Some(ProjectConfig::read(Path::new(path))?);
                rest
            }
            [flag, path, rest @ ..] if flag == "--agent-config" && agents.is_none() => {
                agents = Some(AgentConfig::read(Path::new(path))?);
                rest
            }
            [flag, rest @ ..] if flag == "--watch" && !watch => {
                watch = true;
                rest
            }
            _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE).into()),
        };
    }
    if agents.is_some() && (!watch || project.is_some()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE).into());
    }
    let relay = relay_files
        .as_ref()
        .map(|(url, token, ca)| {
            Ok::<_, std::str::Utf8Error>(WorkerRelay {
                url,
                token: std::str::from_utf8(token)?.trim(),
                ca_pem: ca,
            })
        })
        .transpose()?;
    let enrollment = WorkerEnrollment {
        home_id,
        worker_id,
        home_ca_pem: &read_credentials(Path::new(ca), false)?,
        worker_certificate_pem: &read_credentials(Path::new(certificate), false)?,
        worker_private_key_pem: &read_credentials(Path::new(key), true)?,
        server_name: None,
    };
    let journal = DiagnosticJournal::open(Path::new(journal), &enrollment)?;
    if let Some(config) = &agents {
        sweep(config.workspaces(), &journal).await;
    }
    let run = || {
        run_worker_once(
            address,
            &enrollment,
            &journal,
            relay.as_ref(),
            project.as_ref(),
        )
    };
    let print_result = |result: althar_worker::wire::DiagnosticResult| {
        println!("{} {}", result.attempt_id, result.outcome().as_str_name());
    };
    if !watch {
        if let Some(result) = run().await? {
            print_result(result);
        } else if project.is_some() {
            println!("No queued worker run");
        } else {
            println!("No queued diagnostic");
        }
        return Ok(ExitCode::SUCCESS);
    }

    // One journal; a project command's exchanges one at a time, an agent's side by side. Dropping an in-flight
    // exchange closes its unit's grant pipe, so service shutdown also stops the command.
    use tokio::signal::unix::{SignalKind, signal};
    let mut stop = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    let work = async {
        if let Some(config) = &agents {
            let slots = AgentSlots::default();
            let failures = Cell::new(0u32);
            let end = serve_streams(
                &slots,
                |delay, took| {
                    let (enrollment, relay, journal, slots, failures) =
                        (&enrollment, relay.as_ref(), &journal, &slots, &failures);
                    async move {
                        tokio::time::sleep(delay).await;
                        let result = watch_agent_slot(
                            Route::Address(address, relay),
                            enrollment,
                            config,
                            journal,
                            slots,
                            &took,
                        )
                        .await;
                        if took.get() {
                            failures.set(0);
                        }
                        result
                    }
                },
                |result| {
                    let Err(error) = result else {
                        failures.set(0);
                        return Duration::ZERO;
                    };
                    if failures.get() == 0 {
                        eprintln!("Worker connection failed: {error}. Retrying.");
                    }
                    let seconds = 2u64.pow(failures.get().min(5)).min(30);
                    failures.set(failures.get().saturating_add(1));
                    Duration::from_secs(seconds)
                },
            )
            .await;
            // Set up by hand, it is its operator's to take away: it only stops.
            if end == SlotEnd::Removed {
                eprintln!("The home removed this worker. It stops.");
            }
            return;
        }
        let mut failures = 0u32;
        loop {
            let result = run().await;
            let delay = match result {
                Ok(Some(result)) => {
                    failures = 0;
                    print_result(result);
                    Duration::ZERO
                }
                Ok(None) => {
                    failures = 0;
                    Duration::from_secs(1)
                }
                Err(error) => {
                    let seconds = 2u64.pow(failures.min(5)).min(30);
                    if failures == 0 {
                        eprintln!("Worker connection failed: {error}. Retrying.");
                    }
                    failures = failures.saturating_add(1);
                    Duration::from_secs(seconds)
                }
            };
            tokio::time::sleep(delay).await;
        }
    };
    tokio::select! {
        biased;
        _ = stop.recv() => {},
        _ = interrupt.recv() => {},
        _ = work => {},
    }
    Ok(ExitCode::SUCCESS)
}

/// A worker its home set up, as its service runs it: all it needs is in its folder, as setting it up left it.
///
/// - `enrollment`: the home's ID, this worker's ID, the name the home's certificate carries, then each address the
///   home may be reached at (`host:port`), best first, a line each: read again as it tries them, and kept as its home's
///   heartbeats say them (home_addresses.rs);
/// - `home-ca.pem`, the home's own authority; `worker.pem` and `worker.key`, its certificate and its own key;
/// - `agents.conf`, its agents for any project (`*`), and `signed-in`, those signed in, a provider ID a line;
/// - `release`, the Althar release it runs; `journal`, where it keeps what it did.
///
/// It tries each address in turn, then each of the home's names at Althar's relay, which the home's heartbeats tell it
/// and `relays` keeps; and keeps to the one that answered until it stops answering, which `reached` keeps for the next
/// start. Through the relay, it tries its addresses again every two minutes, and goes back to the first that answers.
#[cfg(target_os = "linux")]
async fn serve(
    folder: &std::path::Path,
) -> Result<std::process::ExitCode, Box<dyn std::error::Error + Send + Sync>> {
    use althar_worker::{
        agent::{AgentConfig, Route, SlotEnd, answers_at, watch_agent_slot},
        agent_slots::{AgentSlots, serve_streams},
        althar_relay::RelayNames,
        cleanup::sweep,
        diagnostic::{DiagnosticJournal, read_credentials},
        grpc::WorkerEnrollment,
        home_addresses::HomeAddresses,
        uninstall,
    };
    use std::{
        cell::{Cell, RefCell},
        fs, io,
        process::ExitCode,
        time::Duration,
    };
    use tokio::signal::unix::{SignalKind, signal};

    let bad = |what: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "The worker folder's {what} can't be read. Set the worker up again from Althar."
            ),
        )
    };
    let enrollment_text = String::from_utf8(read_credentials(&folder.join("enrollment"), true)?)
        .map_err(|_| bad("enrollment"))?;
    let mut lines = enrollment_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3);
    let (Some(home_id), Some(worker_id), Some(server_name)) =
        (lines.next(), lines.next(), lines.next())
    else {
        return Err(bad("enrollment").into());
    };
    // Read again each time it tries them: those its setup or its home's heartbeats wrote since are tried with no restart.
    let Some(addresses) = HomeAddresses::open(folder.join("enrollment")) else {
        return Err(bad("enrollment").into());
    };
    let ca = read_credentials(&folder.join("home-ca.pem"), false)?;
    let certificate = read_credentials(&folder.join("worker.pem"), false)?;
    let key = read_credentials(&folder.join("worker.key"), true)?;
    let enrollment = WorkerEnrollment {
        home_id,
        worker_id,
        home_ca_pem: &ca,
        worker_certificate_pem: &certificate,
        worker_private_key_pem: &key,
        server_name: Some(server_name),
    };
    let release = fs::read_to_string(folder.join("release")).unwrap_or_default();
    let config = AgentConfig::read(&folder.join("agents.conf"))?
        .with_status(folder.join("signed-in"), release.trim().to_owned());
    let journal = DiagnosticJournal::open(&folder.join("journal"), &enrollment)?;
    // What a crash left of runs its home is done with (cleanup.rs).
    sweep(config.workspaces(), &journal).await;
    let mut stop = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    // The home's names at Althar's relay, as it said them last: where none of its addresses answers, it is reached there.
    let relays = RelayNames::open(folder.join("relays"), home_id);
    // Its addresses as its enrollment names them now, then its names at the relay, in order; and how many are addresses.
    let routes = || {
        let direct = addresses.now();
        let count = direct.len();
        (
            direct.into_iter().chain(relays.names()).collect::<Vec<_>>(),
            count,
        )
    };
    // The way that answered last time first: a restart doesn't wait on one that never answers. Through the relay too, so
    // a worker away from the home's network goes on reaching it there, until one of its addresses answers again.
    let reached = folder.join("reached");
    let kept = RefCell::new(
        fs::read_to_string(&reached)
            .unwrap_or_default()
            .trim()
            .to_owned(),
    );
    let at = Cell::new(
        routes()
            .0
            .iter()
            .position(|route| *route == *kept.borrow())
            .unwrap_or(0),
    );
    let failures = Cell::new(0u32);
    // Its streams side by side, each run on one of its own, one waiting beside them for the next.
    let slots = AgentSlots::hearing(relays.clone(), addresses.clone());
    let work = async {
        loop {
            let end = serve_streams(
                &slots,
                |delay, took| {
                    let (enrollment, config, journal, slots) =
                        (&enrollment, &config, &journal, &slots);
                    let (at, kept, failures, reached, routes) =
                        (&at, &kept, &failures, &reached, &routes);
                    async move {
                        tokio::time::sleep(delay).await;
                        let (routes, direct) = routes();
                        let index = at.get() % routes.len();
                        let way = &routes[index];
                        let (route, place) = if index < direct {
                            (Route::Address(way, None), format!("at {way}"))
                        } else {
                            (
                                Route::Relayed(way),
                                format!("through Althar's relay as {way}"),
                            )
                        };
                        let result =
                            watch_agent_slot(route, enrollment, config, journal, slots, &took)
                                .await;
                        // It answered: the way to try first next time.
                        if took.get() || result.is_ok() {
                            failures.set(0);
                            if *kept.borrow() != *way {
                                *kept.borrow_mut() = way.clone();
                                let _ = fs::write(reached, way);
                            }
                        }
                        if let Err(error) = &result
                            && !took.get()
                            && failures.get() == 0
                        {
                            eprintln!("Couldn't reach the home {place}: {error}. Trying again.");
                        }
                        result
                    }
                },
                |result| {
                    if result.is_ok() {
                        return Duration::ZERO;
                    }
                    failures.set(failures.get().saturating_add(1));
                    at.set(at.get().wrapping_add(1));
                    // Each address once in a row, then each name at the relay; then wait, a little longer each round, up
                    // to 30 seconds: its home waits for it by these rounds (WORKER_RECONNECT_ROUND_MS, in the worker
                    // protocol's handshake.ts), so a longest round changed here changes there too.
                    let count = routes().0.len();
                    if at.get().is_multiple_of(count) {
                        let round = failures.get() / count as u32;
                        Duration::from_secs(2u64.pow(round.min(5)).min(30))
                    } else {
                        Duration::ZERO
                    }
                },
            )
            .await;
            if end == SlotEnd::Removed {
                // Its uninstall stops this service; until it does, nothing more to do. Where it couldn't start,
                // the home says so again at the next connection.
                match uninstall::begin(folder, worker_id).await {
                    Ok(()) => std::future::pending::<()>().await,
                    Err(error) => {
                        eprintln!(
                            "The home removed this worker, but it couldn't uninstall itself: {error}"
                        );
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                }
            }
        }
    };
    // Its home's own addresses first, always: through the relay, it asks each again now and then, in the time a stream
    // has to connect, and the first that answers is its way again. The stream waiting through the relay ends for one to
    // open there; a run's goes on through the relay until it ends.
    let addresses_again = async {
        const EVERY: Duration = Duration::from_secs(120);
        let mut every = tokio::time::interval_at(tokio::time::Instant::now() + EVERY, EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if !relays.names().contains(&*kept.borrow()) {
                continue;
            }
            for (index, address) in addresses.now().iter().enumerate() {
                if answers_at(address, &enrollment).await {
                    eprintln!(
                        "The home answers at {address} again: no longer through Althar's relay."
                    );
                    at.set(index);
                    failures.set(0);
                    *kept.borrow_mut() = address.clone();
                    let _ = fs::write(&reached, address);
                    slots.direct_again();
                    break;
                }
            }
        }
    };
    tokio::select! {
        biased;
        _ = stop.recv() => {},
        _ = interrupt.recv() => {},
        _ = work => {},
        _ = addresses_again => {},
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("The native Althar worker requires Linux");
    std::process::ExitCode::FAILURE
}
