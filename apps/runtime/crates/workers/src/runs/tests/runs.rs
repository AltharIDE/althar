//! A run as the pool starts it (runs.test.ts): recorded, its start sent and what it needs after it; from ready, its folder reached
//! until its worker says how it ended, which is recorded before it is let go.

use tonic::Code;

use super::*;
use crate::protocol::wire::AgentRunOutcome as Ends;
use crate::runs::checkout::{Checkout, Remote, Repository};
use crate::runs::commands::Outcome;
use crate::runs::files::contents_of;
use crate::runs::process::SkillFile;
use crate::runs::said::Tool;
use crate::runs::starts::{Setup, Steps, Work};

fn checkout(bytes: &'static [u8]) -> Checkout {
    Checkout {
        size: bytes.len() as u64,
        sha256: sha(bytes).try_into().unwrap(),
        head: commit('a'),
        basis: Some(commit('e')),
        staged: Some(commit('d')),
        remote: None,
        known: None,
        contents: contents_of(Bytes::from_static(bytes)),
    }
}

#[tokio::test(start_paused = true)]
async fn it_is_recorded_before_its_start_is_said_and_its_end_before_it_is_let_go() {
    let home = Home::new();
    let mut call = home.connected().await;
    let (starting, start) = home.starting(&mut call, "", keeping()).await;
    assert_eq!(
        (&start.project_id, &start.workspace_id),
        (&project(), &folder())
    );
    assert!(start.keep && start.task_folder && !start.tools);
    let outstanding = home.ledger.outstanding(&home.worker_id).unwrap();
    assert_eq!(outstanding[0].run_id, start.run_id);
    assert_eq!(home.pool.connected()[0].running, 1);
    call.ready(&start.run_id);
    let process = starting.await.unwrap();
    assert!(process.owns_run() && !process.is_away());
    assert_eq!(process.facts.workspace_path, PATH);
    call.exits(&start.run_id, Ends::Exited, Some(3));
    let exit = process.exit.known_then().await.unwrap();
    assert_eq!((exit.outcome, exit.code), (Outcome::Exited, Some(3)));
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
    assert_eq!(call.ends().await, None);
    assert!(!process.owns_run());
    assert!(home.pool.ran_here(&home.worker_id, &folder()));
}

#[tokio::test(start_paused = true)]
async fn an_older_workers_own_agent_says_and_hears_through_the_run() {
    let home = Home::new();
    let mut call = home.greeted(home.older()).await;
    let (starting, start) = home.starting(&mut call, "codex", Opens::default()).await;
    // The one stream it has is at work.
    let placement = Home::placement("codex");
    let refused = home
        .pool
        .start(&home.worker_id, &placement, Opens::default());
    assert!(refused.await.unwrap_err().worker_busy);
    call.ready(&start.run_id);
    let process = starting.await.unwrap();
    let mut printed = process.take_output().unwrap();
    let data = b"hello".to_vec();
    let run_id = start.run_id.clone();
    call.send(says::Payload::Output(wire::AgentRunBytes { run_id, data }));
    assert_eq!(printed.recv().await.unwrap(), "hello");
    process.write(&[7; 5000]).await.unwrap();
    let mut lengths = Vec::new();
    for _ in 0..3 {
        lengths.push(hears!(call, Input).data.len());
    }
    assert_eq!(lengths, [2048, 2048, 904]);
    // One that prints past what anyone reads waits, and is stopped all the same.
    for _ in 0..200 {
        let run_id = start.run_id.clone();
        let data = vec![1; 2048];
        call.send(says::Payload::Output(wire::AgentRunBytes { run_id, data }));
    }
    let stops = process.stop();
    let stopped = async {
        hears!(call, Stop);
        call.exits(&start.run_id, Ends::Stopped, None);
    };
    let (exit, ()) = tokio::join!(stops, stopped);
    assert_eq!(exit.unwrap().outcome, Outcome::Stopped);
}

#[tokio::test(start_paused = true)]
async fn what_it_needs_goes_after_its_start_once_its_worker_accepts_it() {
    let home = Home::new();
    let hello = wire::AgentWorkerHello {
        reserve_before_transfer: true,
        ..home.hello()
    };
    let mut call = home.greeted(hello).await;
    static BYTES: [u8; 3000] = [7; 3000];
    let opens = Opens {
        checkout: Some(checkout(&BYTES)),
        setup: Some(Setup {
            work: Work::One(Steps {
                directory: String::new(),
                commands: vec!["bun install".to_owned()],
            }),
            tools: vec![Tool {
                name: "bun".to_owned(),
                version: "latest".to_owned(),
            }],
        }),
        skills: Some(vec![SkillFile {
            path: "notes/SKILL.md".to_owned(),
            data: b"# Notes".to_vec(),
            executable: false,
        }]),
        tool_port: Some(4100),
        ..keeping()
    };
    let (starting, start) = home.starting(&mut call, "", opens).await;
    let source = start.source.unwrap();
    assert_eq!((source.size, source.index), (3000, commit('d')));
    call.beats(1);
    // Nothing of it before it is accepted.
    assert!(matches!(
        call.next().await,
        Some(Ok(said::Payload::Heartbeat(_)))
    ));
    let run_id = start.run_id.clone();
    call.send(says::Payload::Accepted(wire::AgentRunAccepted { run_id }));
    let plan = hears!(call, SetupChunk).data;
    assert_eq!(start.setup.unwrap().sha256, sha(&plan));
    let plan = wire::AgentWorkspaceSetup::decode(plan.as_slice()).unwrap();
    assert_eq!(
        (plan.commands[0].as_str(), plan.tools[0].name.as_str()),
        ("bun install", "bun")
    );
    let skills = hears!(call, SkillsChunk).data;
    let skills = wire::AgentSkillFiles::decode(skills.as_slice()).unwrap();
    assert_eq!(skills.files[0].path, "notes/SKILL.md");
    let sent = [
        hears!(call, Checkout).data.len(),
        hears!(call, Checkout).data.len(),
    ];
    assert_eq!(sent, [2048, 952]);
    let ready = wire::AgentRunReady {
        run_id: start.run_id.clone(),
        workspace_path: PATH.to_owned(),
        tools_port: 4200,
        skills_path: format!("/private/worker/workspaces/.{}.skills", start.run_id),
        setup: Some(wire::AgentWorkspaceSetupResult {
            exit_code: 1,
            output_tail: b"failed".to_vec(),
            ..Default::default()
        }),
        mcp_commands: vec![wire::AgentWorkerMcpCommand {
            name: "browser".to_owned(),
            executable: "/usr/local/bin/browser-mcp".to_owned(),
        }],
        ..Default::default()
    };
    let history = || {
        home.pool
            .history(&home.worker_id, &project())
            .unwrap()
            .commits
    };
    assert!(history().is_empty());
    call.send(says::Payload::Ready(ready));
    let process = starting.await.unwrap();
    assert_eq!(process.facts.tool_port, Some(4200));
    assert_eq!(process.facts.local_mcp[0].0, "browser");
    // What its send carried is in the worker's copy of the history now.
    assert_eq!(history(), [commit('a'), commit('e')]);
}

#[tokio::test(start_paused = true)]
async fn a_checkout_that_isnt_as_said_ends_its_stream() {
    let home = Home::new();
    let mut call = home.connected().await;
    let short = Checkout {
        size: 20,
        ..checkout(b"ten bytes.")
    };
    let opens = Opens {
        checkout: Some(short),
        ..keeping()
    };
    let (starting, _) = home.starting(&mut call, "", opens).await;
    let why = "Could not send the project folder to the worker.";
    assert_eq!(starting.await.unwrap_err().message, why);
    call.fails(Code::Unavailable, why).await;
}

#[tokio::test(start_paused = true)]
async fn one_that_doesnt_start_or_stop_in_time_is_lost_with_its_stream() {
    let home = Home::new();
    let mut call = home.connected().await;
    let (starting, _) = home.starting(&mut call, "", keeping()).await;
    // Its heartbeats keep its stream; its start has thirty seconds.
    let beats = async {
        for sequence in 1..1_000 {
            tokio::time::sleep(Duration::from_secs(7)).await;
            call.beats(sequence);
        }
    };
    let why = "The worker did not start the agent in time.";
    tokio::select! {
        failed = starting => assert_eq!(failed.unwrap_err().message, why),
        () = beats => {}
    }
    call.fails(Code::DeadlineExceeded, why).await;
    // What it was given is the worker's still, until it says it ended.
    let outstanding = home.ledger.outstanding(&home.worker_id).unwrap();
    let mut call = home.connected().await;
    let owed = hears!(call, Reconcile);
    assert_eq!(owed.run_id, outstanding[0].run_id);
    call.exits(&owed.run_id, Ends::Stopped, None);
    assert_eq!(call.ends().await, None);
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let why = "The worker did not confirm that the agent stopped.";
    assert_eq!(process.stop().await.unwrap_err().message, why);
    call.fails(Code::DeadlineExceeded, why).await;
}

#[tokio::test(start_paused = true)]
async fn one_nobody_waits_for_any_more_is_stopped_and_a_late_word_that_it_is_ready_let_go() {
    let home = Home::new();
    let mut call = home.connected().await;
    let (starting, start) = home.starting(&mut call, "", keeping()).await;
    drop(starting);
    assert_eq!(hears!(call, Stop).run_id, start.run_id);
    call.ready(&start.run_id);
    call.exits(&start.run_id, Ends::Stopped, None);
    assert_eq!(call.ends().await, None);
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_that_fails_to_start_says_so_in_its_workers_words_or_as_busy() {
    let home = Home::new();
    for (problem, worker_busy, why) in [
        ("The disk has 2 GB free.", false, "The disk has 2 GB free."),
        (
            "two\nlines",
            false,
            "The worker could not start the agent. Check the worker log and provider setup.",
        ),
        (
            "",
            true,
            "This worker account is busy. Wait for its current task to finish.",
        ),
    ] {
        let mut call = home.connected().await;
        let (starting, start) = home.starting(&mut call, "", keeping()).await;
        call.send(says::Payload::Exit(wire::AgentRunExit {
            run_id: start.run_id,
            outcome: Ends::StartFailed.into(),
            worker_busy,
            problem: problem.to_owned(),
            ..Default::default()
        }));
        let refused = starting.await.unwrap_err();
        assert_eq!(
            (refused.message.as_str(), refused.worker_busy),
            (why, worker_busy)
        );
        assert_eq!(call.ends().await, None);
    }
}

#[tokio::test(start_paused = true)]
async fn it_stops_once_its_project_no_longer_grants_it_and_its_stop_is_still_taken() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    home.ledger.unassign(&home.worker_id, &project()).unwrap();
    assert!(!process.owns_run());
    let refused = process.read_file("a", "").await.unwrap_err();
    assert_eq!(refused.message, "This worker file is unavailable.");
    let run_id = process.run_id.clone();
    let data = b"more".to_vec();
    call.send(says::Payload::Output(wire::AgentRunBytes { run_id, data }));
    hears!(call, Stop);
    call.exits(&process.run_id, Ends::Stopped, None);
    let exit = process.exit.known_then().await.unwrap();
    assert_eq!(exit.outcome, Outcome::Stopped);
}

#[tokio::test(start_paused = true)]
async fn a_worker_that_says_what_it_wasnt_asked_ends_its_stream() {
    let ready = |run_id: &str| wire::AgentRunReady {
        run_id: run_id.to_owned(),
        workspace_path: PATH.to_owned(),
        ..Default::default()
    };
    type Change = fn(&mut wire::AgentRunReady);
    let changes: [Change; 9] = [
        |ready| ready.workspace_path = "relative".to_owned(),
        |ready| ready.workspace_path = "/a/../b".to_owned(),
        |ready| ready.tools_port = 4200,
        |ready| ready.skills_path = "/a".to_owned(),
        |ready| ready.setup = Some(wire::AgentWorkspaceSetupResult::default()),
        |ready| {
            ready.mcp_commands = vec![wire::AgentWorkerMcpCommand {
                name: "a".to_owned(),
                executable: format!("{PATH}/a"),
            }];
        },
        |ready| {
            ready.set_aside = vec![wire::AgentSetAside {
                workspace_id: folder(),
                commit: commit('a'),
                run_id: id("war", '1'),
            }];
        },
        |ready| ready.helpers = vec![wire::AgentHelperResumed::default()],
        |ready| ready.more_helpers = true,
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let home = Home::new();
        let mut call = home.connected().await;
        let (starting, start) = home.starting(&mut call, "", keeping()).await;
        let mut said = ready(&start.run_id);
        change(&mut said);
        call.send(says::Payload::Ready(said));
        assert!(starting.await.is_err(), "{at}");
        let ended = call.ends().await.unwrap();
        assert_eq!(ended.0, Code::InvalidArgument, "{at}: {}", ended.1);
    }
    let not_its = "This stream does not own that agent run.";
    let home = Home::new();
    let mut call = home.connected().await;
    call.ready(&id("war", '9'));
    call.fails(Code::PermissionDenied, not_its).await;
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    call.exits(&process.run_id, Ends::Exited, None);
    let why = "The worker sent an invalid agent outcome.";
    call.fails(Code::InvalidArgument, why).await;
}

#[tokio::test(start_paused = true)]
async fn it_goes_only_to_a_worker_that_offers_what_it_needs_and_with_a_whole_send() {
    let home = Home::new();
    let refusal = async |placement: Placement, opens: Opens| {
        let started = home.pool.start(&home.worker_id, &placement, opens).await;
        started.unwrap_err().message
    };
    let nowhere = refusal(Home::placement(""), keeping()).await;
    assert!(
        nowhere.starts_with("This agent isn’t available"),
        "{nowhere}"
    );
    let mut hello = home.hello();
    hello.fetches_from_code_host = false;
    hello.keeps_history = false;
    let offer = &mut hello.capabilities[0];
    (
        offer.workspace_sets,
        offer.workspace_setup,
        offer.skill_files,
    ) = (false, false, false);
    let _call = home.greeted(hello).await;
    let why = refusal(Home::placement("codex"), Opens::default()).await;
    assert_eq!(
        why,
        "This worker runs a task’s agents only as helpers in its folder."
    );
    let remote = Remote {
        url: "https://host/a.git".to_owned(),
        have: Vec::new(),
        header: None,
    };
    let repository = |digit: char, directory: &str| Repository {
        folder_id: id("ws", digit),
        directory: directory.to_owned(),
        checkout: checkout(b"bytes"),
    };
    let setup = Setup {
        work: Work::One(Steps::default()),
        tools: Vec::new(),
    };
    let opens = |change: fn(&mut Opens)| {
        let mut opens = keeping();
        change(&mut opens);
        opens
    };
    let mut cases = vec![
        (
            opens(|one| one.tool_port = Some(0)),
            "The worker needs a valid local tool",
        ),
        (
            opens(|one| one.skills = Some(Vec::new())),
            "Update this worker to load the selected",
        ),
        (
            opens(|one| {
                let head = "main".to_owned();
                one.checkout = Some(Checkout {
                    head,
                    ..checkout(b"a")
                });
            }),
            "The worker needs a valid, bounded Git bundle.",
        ),
    ];
    let mut fetches = keeping();
    fetches.checkout = Some(Checkout {
        remote: Some(remote),
        ..checkout(b"a")
    });
    cases.push((fetches, "Update this worker: it fetches"));
    let mut sets_up = keeping();
    sets_up.setup = Some(setup);
    cases.push((sets_up, "Update this worker to run the project’s setup"));
    let mut set = keeping();
    set.repositories = Some(vec![repository('4', "a"), repository('8', "b")]);
    cases.push((set, "Update this worker to run a task with several"));
    let mut twice = keeping();
    twice.repositories = Some(vec![repository('4', "a"), repository('8', "a")]);
    cases.push((twice, "The worker needs a valid, bounded set"));
    for (opens, why) in cases {
        let refused = refusal(Home::placement(""), opens).await;
        assert!(refused.starts_with(why), "{refused}");
    }
    let elsewhere = Placement {
        project_id: id("proj", '9'),
        ..Home::placement("")
    };
    let refused = refusal(elsewhere, keeping()).await;
    assert!(
        refused.contains("Settings › Computers") || refused.contains("Update"),
        "{refused}"
    );
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
}
