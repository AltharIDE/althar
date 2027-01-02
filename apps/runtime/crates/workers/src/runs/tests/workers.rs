//! The workers themselves (workers.test.ts, connection.test.ts, updates.test.ts, versions.test.ts): who is let in, how long a quiet
//! one stays, what its heartbeats say each way, and how it is brought to the workspace's release.

use tonic::Code;

use super::*;
use crate::protocol::wire::{AgentRunOutcome as Ends, AgentWorkerUpdateOutcome as Updates};
use crate::runs::pool::RepositoryAccess;
use crate::runs::state::{Behind, TaskFolder};
use crate::runs::updates::UpdateState;

#[tokio::test(start_paused = true)]
async fn a_hello_is_taken_only_whole_from_its_own_worker_and_of_a_version_the_workspace_serves() {
    type Change = fn(&mut wire::AgentWorkerHello);
    let changes: [(Change, Code); 9] = [
        (
            |hello| hello.worker_id = id("wrk", '9'),
            Code::PermissionDenied,
        ),
        (|hello| hello.version = 3, Code::PermissionDenied),
        (|hello| hello.version = 0, Code::PermissionDenied),
        (|hello| hello.capabilities.clear(), Code::InvalidArgument),
        (
            |hello| hello.capabilities.push(hello.capabilities[0].clone()),
            Code::InvalidArgument,
        ),
        (
            |hello| hello.capabilities[0].project_id = "*".to_owned(),
            Code::InvalidArgument,
        ),
        (|hello| hello.connection_id.clear(), Code::InvalidArgument),
        (
            |hello| hello.detached_runs = vec!["war_1".to_owned()],
            Code::InvalidArgument,
        ),
        (
            |hello| hello.journal_id = "wjn_1".to_owned(),
            Code::PermissionDenied,
        ),
    ];
    let home = Home::new();
    for (at, (change, code)) in changes.into_iter().enumerate() {
        let mut call = home.stream();
        let mut hello = home.hello();
        change(&mut hello);
        call.send(says::Payload::Hello(hello));
        assert_eq!(call.ends().await.unwrap().0, code, "{at}");
    }
    // Refused for its version, one of the two is to be updated. Taken, that is forgotten.
    for (version, behind) in [(3, Behind::Workspace), (0, Behind::Worker)] {
        let mut call = home.stream();
        let hello = home.hello();
        call.send(says::Payload::Hello(wire::AgentWorkerHello {
            version,
            ..hello
        }));
        call.ends().await;
        assert_eq!(home.pool.refused_for(&home.worker_id), Some(behind));
    }
    let mut call = home.connected().await;
    assert_eq!(home.pool.refused_for(&home.worker_id), None);
    // Another journal isn't the worker that was given its runs.
    let mut other = home.stream();
    other.send(says::Payload::Hello(wire::AgentWorkerHello {
        journal_id: id("wjn", '8'),
        ..home.hello()
    }));
    let why = "The worker does not have its enrolled execution journal.";
    other.fails(Code::PermissionDenied, why).await;
    // Removed, it is out at its next word.
    home.ledger.revoke(&home.worker_id).unwrap();
    call.beats(1);
    call.fails(
        Code::Unauthenticated,
        "The worker certificate is not enrolled.",
    )
    .await;
    let mut silent = home.stream();
    silent
        .fails(
            Code::DeadlineExceeded,
            "The worker did not say hello in time.",
        )
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_worker_is_there_while_it_beats_and_said_gone_only_once_it_stays_away() {
    let home = Home::new();
    let mut call = home.connected().await;
    for sequence in 1..=3 {
        tokio::time::sleep(Duration::from_secs(10)).await;
        call.beats(sequence);
    }
    // Another of its streams is kept by the same beats.
    let mut other = home.connected().await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    call.beats(4);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(home.pool.connected().len(), 1);
    // Silent itself for twenty seconds, it is there, and hears its workspace.
    other.beats(1);
    let hears = |said: &said::Payload| matches!(said, said::Payload::Heartbeat(_));
    other.until(hears).await;
    let why = "The worker’s connection went quiet.";
    call.fails(Code::Unavailable, why).await;
    other.fails(Code::Unavailable, why).await;
    // Back within ten seconds, it never left.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let call = home.connected().await;
    assert_eq!(*home.connected.lock().unwrap(), [true]);
    let seen = |home: &Home| home.ledger.workers().unwrap()[0].seen.unwrap();
    assert_eq!(seen(&home).unwrap().left_at, None);
    drop(call);
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert_eq!(*home.connected.lock().unwrap(), [true, false]);
    assert!(seen(&home).unwrap().left_at.is_some());
    // A newer connection of it ends the older's streams.
    let mut older = home.connected().await;
    let _newer = home
        .greeted(wire::AgentWorkerHello {
            connection_id: id("wcn", '8'),
            ..home.hello()
        })
        .await;
    older
        .fails(Code::Unavailable, "The worker connected again.")
        .await;
    // A beat out of order isn't one.
    let mut call = home.connected().await;
    call.beats(2);
    call.fails(
        Code::InvalidArgument,
        "The worker heartbeat was out of order.",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn its_heartbeats_say_what_it_is_and_hear_what_the_workspace_wants_of_it() {
    let home = Home::new();
    let mut call = home
        .greeted(wire::AgentWorkerHello {
            any_project: true,
            reports_sign_in: true,
            runs_mcp_servers: true,
            ..home.hello()
        })
        .await;
    let name = format!("w-{}.eu.althar-relay.net", "5".repeat(32));
    home.pool
        .want_agents(&["codex".to_owned(), "Not one".to_owned(), "codex".to_owned()]);
    home.pool.want_server_programs(&["npx".to_owned()]);
    home.pool
        .want_server_programs(&["uvx".to_owned(), "a b".to_owned()]);
    home.pool
        .relay_names(&[name.clone(), "h-1.eu.net".to_owned()]);
    home.pool
        .home_addresses(|| vec!["192.168.1.4:6770".to_owned(), "no good".to_owned()]);
    call.send(says::Payload::Heartbeat(wire::AgentWorkerHeartbeat {
        sequence: 1,
        reports_sign_in: true,
        signed_in: vec!["codex".to_owned()],
        readiness: Some(wire::AgentWorkerReadiness {
            sandbox_starts: true,
            server_programs: vec![wire::AgentWorkerServerProgram {
                name: "npx".to_owned(),
                path: "/usr/bin/npx".to_owned(),
            }],
            ..Default::default()
        }),
        capacity: Some(wire::AgentWorkerCapacity {
            platform: "linux".to_owned(),
            architecture: "arm64".to_owned(),
            cpu_cores: 4,
            ..Default::default()
        }),
        ..Default::default()
    }));
    let reply = hears!(call, Heartbeat);
    assert_eq!(reply.wanted_agents, ["codex"]);
    assert_eq!(reply.wanted_server_programs, ["uvx", "npx"]);
    assert_eq!(
        (reply.relay_names, reply.home_addresses),
        (vec![name], vec!["192.168.1.4:6770".to_owned()])
    );
    let worker = &home.pool.list(&project())[0];
    assert_eq!(
        worker.said.signed_in.as_deref(),
        Some(["codex".to_owned()].as_slice())
    );
    assert_eq!(worker.capacity.as_ref().unwrap().cpu_cores, 4);
    let programs = home.pool.server_programs(&home.worker_id).unwrap().unwrap();
    assert_eq!(programs[0].path.as_deref(), Some("/usr/bin/npx"));
    assert!(home.pool.list(&id("proj", '9')).is_empty());
    // What it said of its capacity holds only a while.
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert!(home.pool.connected()[0].capacity.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_worker_side_by_side_opens_a_stream_beside_each_at_work_and_an_older_one_has_one() {
    let home = Home::new();
    let mut call = home.connected().await;
    home.opened(&mut call).await;
    let (pool, worker_id) = (home.pool.clone(), home.worker_id.clone());
    let placement = Placement {
        folder_id: id("ws", '8'),
        ..Home::placement("")
    };
    let next = placement.clone();
    let starting = async move { pool.start(&worker_id, &next, keeping()).await };
    let opens = async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        let mut call = home.connected().await;
        let start = hears!(call, Start);
        call.ready(&start.run_id);
        settles().await;
        call
    };
    let (started, _call) = tokio::join!(starting, opens);
    started.unwrap();
    let late = home
        .pool
        .start(&home.worker_id, &placement, keeping())
        .await;
    assert_eq!(
        late.unwrap_err().message,
        "The worker didn’t open its next stream in time."
    );
    let home = Home::new();
    let _call = home.greeted(home.older()).await;
    let mut other = home.stream();
    other.send(says::Payload::Hello(home.older()));
    other
        .fails(
            Code::AlreadyExists,
            "This worker already has an agent stream.",
        )
        .await;
}

#[tokio::test(start_paused = true)]
async fn it_says_whether_it_fetches_a_repository_and_which_folders_it_let_go() {
    let home = Home::new();
    let mut call = home.connected().await;
    let url = "https://host/a.git";
    let answers = async {
        let asked = hears!(call, RepositoryCheck);
        call.send(says::Payload::RepositoryChecked(
            wire::AgentRepositoryChecked {
                check_id: asked.check_id,
                fetches: false,
                problem: " not found ".to_owned(),
            },
        ));
    };
    let (access, ()) = tokio::join!(
        home.pool.check_repository(&home.worker_id, url, None),
        answers
    );
    assert_eq!(
        access.unwrap(),
        RepositoryAccess::Refused("not found".to_owned())
    );
    assert!(
        home.pool
            .check_repository(&home.worker_id, "ftp://a/b", None)
            .await
            .is_err()
    );
    let kept = [TaskFolder {
        project_id: project(),
        folder_id: folder(),
    }];
    let projects = [project()];
    let answers = async {
        let asked = hears!(call, FoldersKeep);
        assert_eq!(asked.folders[0].workspace_id, folder());
        let gone = wire::AgentTaskFolder {
            project_id: project(),
            workspace_id: id("ws", '8'),
        };
        call.send(says::Payload::FoldersKept(wire::AgentTaskFoldersKept {
            keep_id: asked.keep_id,
            dropped: vec![gone.clone()],
            torn: vec![wire::AgentTaskFolderTorn {
                folder: Some(gone),
                result: Some(wire::AgentWorkspaceSetupResult {
                    exit_code: 1,
                    output_tail: vec![b'x'; 3000],
                    ..Default::default()
                }),
            }],
        }));
    };
    let (let_go, ()) = tokio::join!(
        home.pool.keep_folders(&home.worker_id, &projects, &kept),
        answers
    );
    let let_go = let_go.unwrap();
    assert_eq!(
        (
            let_go.dropped.len(),
            let_go.torn[0].repositories[0].printed.len()
        ),
        (1, 2048)
    );
    // Answered unasked, it ends.
    call.send(says::Payload::RepositoryChecked(
        wire::AgentRepositoryChecked::default(),
    ));
    let why = "The worker answered a repository check that wasn’t asked.";
    call.fails(Code::FailedPrecondition, why).await;
    let gone = home
        .pool
        .keep_folders(&home.worker_id, &projects, &kept)
        .await;
    assert_eq!(gone.unwrap_err().message, "The worker isn’t connected.");
}

#[tokio::test(start_paused = true)]
async fn one_the_person_removed_is_told_so_between_runs() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    assert!(!home.pool.remove(&home.worker_id));
    call.exits(&process.run_id, Ends::Stopped, None);
    call.ends().await;
    let mut call = home.connected().await;
    let mut other = home.connected().await;
    assert!(home.pool.remove(&home.worker_id));
    hears!(call, Removed);
    assert_eq!((call.ends().await, other.ends().await), (None, None));
    assert!(home.pool.connected().is_empty() && !home.pool.remove(&home.worker_id));
}

fn updatable(home: &Home, release: &str) -> wire::AgentWorkerHello {
    wire::AgentWorkerHello {
        updates_on_request: true,
        takes_named_release: true,
        release: release.to_owned(),
        ..home.hello()
    }
}

fn went(call: &Call, outcome: Updates, message: &str) {
    call.send(says::Payload::UpdateState(wire::AgentWorkerUpdateState {
        outcome: outcome.into(),
        version: String::new(),
        message: message.to_owned(),
    }));
}

#[tokio::test(start_paused = true)]
async fn a_worker_on_another_release_updates_to_its_workspaces_before_its_next_task() {
    let home = Home::with(|options| options.release = Some("2.0.0".to_owned()));
    let mut call = home.greeted(updatable(&home, "1.0.0")).await;
    let update = hears!(call, Update);
    assert_eq!((update.release.as_str(), update.anyway), ("2.0.0", false));
    let state = || home.pool.update_of(&home.worker_id);
    assert_eq!(state(), Some(UpdateState::Started));
    assert!(home.pool.connected()[0].is_busy && !home.pool.cancel_update(&home.worker_id));
    let refused = home
        .pool
        .start(&home.worker_id, &Home::placement(""), keeping())
        .await;
    assert!(refused.unwrap_err().worker_busy);
    // Something of its own runs: asked again in a while, on the same stream.
    went(&call, Updates::Waiting, "");
    settles().await;
    assert_eq!(state(), Some(UpdateState::Waiting));
    let beats = async {
        for sequence in 1..1_000 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            call.beats(sequence);
            settles().await;
            if state() == Some(UpdateState::Started) {
                return;
            }
        }
        panic!("it isn't asked again");
    };
    beats.await;
    hears!(call, Update);
    went(&call, Updates::Started, "");
    drop(call);
    settles().await;
    // Back on the release it was named: done, and said so for a while.
    let _call = home.greeted(updatable(&home, "2.0.0")).await;
    assert_eq!(state(), Some(UpdateState::Done("2.0.0".to_owned())));
    tokio::time::sleep(Duration::from_secs(121)).await;
    assert_eq!(state(), None);
}

#[tokio::test(start_paused = true)]
async fn an_update_waits_for_what_runs_unless_the_person_says_anyway_and_can_be_taken_back() {
    let home = Home::new();
    let mut call = home.greeted(updatable(&home, "1.0.0")).await;
    let process = home.opened(&mut call).await;
    let state = || home.pool.update_of(&home.worker_id);
    assert!(home.pool.update(&home.worker_id, false));
    assert_eq!(state(), Some(UpdateState::Waiting));
    assert!(home.pool.cancel_update(&home.worker_id) && state().is_none());
    assert!(home.pool.update(&home.worker_id, false));
    home.pool.hold_updates_while(|_| true);
    // Its workspace readies a task there: not yet, though a stream of it waits.
    let mut other = home.greeted(updatable(&home, "1.0.0")).await;
    assert!(home.pool.update(&home.worker_id, true));
    assert!(hears!(other, Update).anyway);
    went(&other, Updates::Failed, " No room. ");
    settles().await;
    assert_eq!(state(), Some(UpdateState::Failed("No room.".to_owned())));
    assert!(process.owns_run());
    home.pool.hold_updates_while(|_| false);
    // A folder with nothing running in it lets its stream go, so its worker can update; it is taken up again after.
    assert!(home.pool.update(&home.worker_id, false));
    process.release();
    assert_eq!(call.ends().await, None);
    hears!(other, Update);
    assert!(process.is_away());
}

#[tokio::test(start_paused = true)]
async fn one_that_never_comes_back_from_its_update_has_failed_and_one_that_cant_be_asked_isnt() {
    let home = Home::with(|options| options.release = Some("2.0.0".to_owned()));
    let call = home.greeted(updatable(&home, "1.0.0")).await;
    drop(call);
    settles().await;
    tokio::time::sleep(Duration::from_secs(16 * 60)).await;
    let failed = home.pool.update_of(&home.worker_id);
    assert!(matches!(failed, Some(UpdateState::Failed(why)) if why.contains("hasn’t come back")));
    let home = Home::new();
    let _call = home.connected().await;
    assert!(!home.pool.update(&home.worker_id, false));
}
