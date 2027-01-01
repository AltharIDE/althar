//! A task's folder on a worker through a dropped connection (keptHelpers.test.ts, kept.test.ts, reconcile.test.ts, brought.test.ts):
//! taken up again where it was, or lost in words that say so, and what it held brought back first.

use tonic::Code;

use super::commands::{Heard, helper, of, started};
use super::*;
use crate::protocol::wire::AgentRunOutcome as Ends;
use crate::runs::brought::{BringingBack, Brought, CheckoutAsked};
use crate::runs::commands::{HELPER_GONE, Outcome};
use crate::runs::process::{AWAY, KEPT_RUN_GONE};

fn output(process: &Process, text: &str) -> says::Payload {
    says::Payload::ManagedOutput(wire::AgentManagedOutput {
        managed: Some(of(process, '1')),
        data: text.as_bytes().to_vec(),
    })
}

#[tokio::test(start_paused = true)]
async fn a_lead_goes_on_through_a_dropped_connection_where_its_conversation_was() {
    let home = Home::with(|options| options.takes_kept_runs = true);
    let keeps = Arc::new(Keeps::default());
    home.pool.keep_runs(keeps.clone());
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let lead = started(&mut call, &process, '1', helper(), &heard)
        .await
        .unwrap();
    call.send(output(&process, "said before"));
    lead.write(b"asked before, ").await.unwrap();
    assert_eq!(hears!(call, HelperInput).data, b"asked before, ");
    // Its stream is lost: nothing of it ends, and what reaches the worker waits or fails.
    drop(call);
    settles().await;
    assert!(process.is_away() && !process.owns_run() && lead.is_at_work());
    assert_eq!(process.read_file("a", "").await.unwrap_err().message, AWAY);
    lead.write(b"asked while away").await.unwrap();
    // Back, it hasn't taken the last six bytes of what it was sent.
    let mut call = home.connected().await;
    let resume = hears!(call, Resume);
    assert_eq!(
        (resume.helpers.len(), resume.helpers[0].output_received),
        (1, 11)
    );
    call.send(says::Payload::Resumed(wire::AgentRunReady {
        run_id: process.run_id.clone(),
        workspace_path: PATH.to_owned(),
        helpers: vec![wire::AgentHelperResumed {
            command_id: id("proc", '1'),
            input_received: 8,
        }],
        ..Default::default()
    }));
    let mut sent = Vec::new();
    while sent.len() < 22 {
        sent.extend(hears!(call, HelperInput).data);
    }
    assert_eq!(sent, b"efore, asked while away"[1..].to_vec());
    assert!(process.owns_run() && !process.is_away());
    call.send(output(&process, ", and after"));
    settles().await;
    assert_eq!(heard.text(), "said before, and after");
    assert!(keeps.lost.lock().unwrap().is_empty() && keeps.taken.lock().unwrap().is_empty());
    // It ends as any run does, with what works in it.
    call.exits(&process.run_id, Ends::Stopped, None);
    assert_eq!(
        process.exit.known_then().await.unwrap().outcome,
        Outcome::Stopped
    );
    assert_eq!(
        lead.exit.known_then().await.unwrap_err().message,
        "The worker folder ended."
    );
}

#[tokio::test(start_paused = true)]
async fn a_lead_whose_worker_holds_its_folder_no_more_hears_that_rather_than_that_it_ended() {
    let home = Home::with(|options| options.takes_kept_runs = true);
    home.pool.keep_runs(Arc::new(Keeps::default()));
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let lead = started(&mut call, &process, '1', helper(), &heard)
        .await
        .unwrap();
    drop(call);
    settles().await;
    // Its worker started again: asked to take the folder up, it can't say how it ended.
    let mut call = home.connected().await;
    hears!(call, Resume);
    call.exits(&process.run_id, Ends::Unconfirmed, None);
    assert_eq!(
        lead.exit.known_then().await.unwrap_err().message,
        KEPT_RUN_GONE
    );
}

#[tokio::test(start_paused = true)]
async fn one_its_worker_no_longer_has_is_gone_and_one_stopped_while_away_stops_there() {
    let home = Home::with(|options| options.takes_kept_runs = true);
    home.pool.keep_runs(Arc::new(Keeps::default()));
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let lead = started(&mut call, &process, '1', helper(), &heard)
        .await
        .unwrap();
    let other = started(&mut call, &process, '2', helper(), &heard)
        .await
        .unwrap();
    drop(call);
    settles().await;
    // Its worker isn't there to confirm it.
    assert!(other.stop().await.is_err() && !other.is_at_work());
    let mut call = home.connected().await;
    let resume = hears!(call, Resume);
    assert_eq!(resume.helpers.len(), 1);
    call.send(says::Payload::Resumed(wire::AgentRunReady {
        run_id: process.run_id.clone(),
        workspace_path: PATH.to_owned(),
        ..Default::default()
    }));
    assert_eq!(
        lead.exit.known_then().await.unwrap_err().message,
        HELPER_GONE
    );
    assert!(process.owns_run());
    // The folder stopped while its worker is away ends here, and there as it comes back.
    drop(call);
    settles().await;
    assert_eq!(process.stop().await.unwrap_err().message, AWAY);
    let mut call = home.connected().await;
    let owed = hears!(call, Reconcile);
    call.exits(&owed.run_id, Ends::Stopped, None);
    assert_eq!(call.ends().await, None);
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_older_worker_back_without_a_run_it_kept_has_lost_it() {
    let home = Home::with(|options| options.takes_kept_runs = true);
    let keeps = Arc::new(Keeps::default());
    home.pool.keep_runs(keeps.clone());
    let mut call = home.greeted(home.older()).await;
    let process = home.opened(&mut call).await;
    // Its lease ran out: an end it can't confirm is its stream lost, not the run's end.
    call.exits(&process.run_id, Ends::Unconfirmed, None);
    assert_eq!(call.ends().await, None);
    assert!(process.is_away());
    let named = wire::AgentWorkerHello {
        detached_runs: vec![process.run_id.clone()],
        ..home.older()
    };
    let mut call = home.greeted(named).await;
    hears!(call, Resume);
    call.send(says::Payload::Resumed(wire::AgentRunReady {
        run_id: process.run_id.clone(),
        workspace_path: PATH.to_owned(),
        ..Default::default()
    }));
    settles().await;
    assert!(process.owns_run());
    drop(call);
    settles().await;
    // It keeps more than it names: not lost yet.
    let more = wire::AgentWorkerHello {
        more_detached: true,
        ..home.older()
    };
    drop(home.greeted(more).await);
    settles().await;
    assert!(process.is_away());
    let mut call = home.greeted(home.older()).await;
    assert_eq!(
        process.exit.known_then().await.unwrap_err().message,
        KEPT_RUN_GONE
    );
    assert_eq!(hears!(call, Reconcile).run_id, process.run_id);
    settles().await;
    assert_eq!(
        *keeps.lost.lock().unwrap(),
        std::slice::from_ref(&process.run_id)
    );
}

#[tokio::test(start_paused = true)]
async fn after_a_restart_each_run_waits_for_the_workspace_to_say_then_is_taken_up_or_stopped() {
    let home = Home::new();
    let mut call = home.connected().await;
    let run_id = home.opened(&mut call).await.run_id;
    drop(call);
    settles().await;
    // The workspace starts again: its pool knows nothing of the run but what the ledger has.
    let mut options = Options::new(
        id("home", '5').into(),
        home.ledger.clone(),
        home.background.clone(),
    );
    options.takes_kept_runs = true;
    let home = Home {
        pool: Pool::new(options, &home.scope),
        ..home
    };
    let mut call = home.connected().await;
    let keeps = Arc::new(Keeps::default());
    *keeps.wants.lock().unwrap() = Some(Wants::Wait);
    home.pool.keep_runs(keeps.clone());
    call.beats(1);
    assert!(matches!(
        call.next().await,
        Some(Ok(said::Payload::Heartbeat(_)))
    ));
    *keeps.wants.lock().unwrap() = Some(Wants::TakesUp {
        tool_port: Some(4100),
        repositories: Vec::new(),
    });
    home.pool.offer_all();
    assert_eq!(hears!(call, Resume).run_id, run_id);
    call.send(says::Payload::Resumed(wire::AgentRunReady {
        run_id: run_id.clone(),
        workspace_path: PATH.to_owned(),
        tools_port: 4200,
        ..Default::default()
    }));
    settles().await;
    let process = keeps.taken.lock().unwrap().pop().unwrap();
    assert_eq!(
        (process.facts.tool_port, process.owns_run()),
        (Some(4200), true)
    );
    // Asked for one it no longer holds, though it keeps its folder: reconciled on its next stream.
    drop(call);
    settles().await;
    let mut call = home.connected().await;
    hears!(call, Resume);
    call.exits(&run_id, Ends::Unconfirmed, None);
    assert_eq!(call.ends().await, None);
    assert!(process.exit.known_then().await.is_ok());
    let mut call = home.connected().await;
    assert_eq!(hears!(call, Reconcile).run_id, run_id);
}

/// A workspace whose worker comes back without the run it held, and what of it lands as each test says.
async fn owed(
    lands: bool,
) -> (
    Home,
    Call,
    wire::AgentRunReconcile,
    Arc<Mutex<Option<Brought>>>,
) {
    let home = Home::new();
    let mut call = home.connected().await;
    home.opened(&mut call).await;
    drop(call);
    settles().await;
    let options = Options::new(
        id("home", '5').into(),
        home.ledger.clone(),
        home.background.clone(),
    );
    let home = Home {
        pool: Pool::new(options, &home.scope),
        ..home
    };
    let came = Arc::new(Mutex::new(None));
    let keeps = Keeps::default();
    let into = came.clone();
    let bringing = BringingBack {
        asked: vec![CheckoutAsked {
            base_tree: commit('b'),
            base_head: commit('a'),
            ..Default::default()
        }],
        canvases: true,
        lands: Box::new(move |brought, permitted| {
            Box::pin(async move {
                assert!(permitted.is_none_or(|permitted| permitted()));
                *into.lock().unwrap() = Some(brought);
                lands
            })
        }),
    };
    *keeps.comes.lock().unwrap() = Some(Box::pin(std::future::ready(Ok(Some(bringing)))));
    home.pool.keep_runs(Arc::new(keeps));
    let mut call = home.connected().await;
    let asked = hears!(call, Reconcile);
    assert_eq!(asked.checkouts[0].base_head, commit('a'));
    (home, call, asked, came)
}

fn changes(asked: &wire::AgentRunReconcile, patch: &[u8]) -> says::Payload {
    says::Payload::Snapshot(wire::AgentSnapshotResult {
        run_id: asked.run_id.clone(),
        tree: commit('c'),
        head: commit('a'),
        size: u32::try_from(patch.len()).unwrap(),
        sha256: sha(patch),
        commits_sha256: sha(b""),
        ..Default::default()
    })
}

fn patch(asked: &wire::AgentRunReconcile, data: &[u8]) -> says::Payload {
    says::Payload::Patch(wire::AgentRunBytes {
        run_id: asked.run_id.clone(),
        data: data.to_vec(),
    })
}

fn listing(asked: &wire::AgentRunReconcile, files: Vec<wire::AgentListedFile>) -> says::Payload {
    says::Payload::FileListing(wire::AgentFileListing {
        file: asked.canvases.clone(),
        unavailable: files.is_empty(),
        files,
        ..Default::default()
    })
}

#[tokio::test(start_paused = true)]
async fn what_a_run_held_lands_before_its_end_is_recorded() {
    let (home, mut call, asked, came) = owed(true).await;
    call.send(changes(&asked, b"a patch"));
    call.send(patch(&asked, b"a pa"));
    // Its heartbeats go meanwhile.
    call.beats(1);
    call.send(patch(&asked, b"tch"));
    let listed = wire::AgentListedFile {
        path: "board.json".to_owned(),
        size: 2,
    };
    call.send(listing(&asked, vec![listed]));
    call.send(says::Payload::FileResult(wire::AgentFileResult {
        file: asked.canvases.clone(),
        size: 2,
        sha256: sha(b"{}"),
        ..Default::default()
    }));
    call.send(says::Payload::FileChunk(wire::AgentFileChunk {
        file: asked.canvases.clone(),
        data: b"{}".to_vec(),
    }));
    call.exits(&asked.run_id, Ends::Stopped, None);
    assert_eq!(call.ends().await, None);
    let brought = came.lock().unwrap().take();
    let Some(Brought::Whole {
        checkouts,
        canvases,
    }) = brought
    else {
        panic!("{brought:?}");
    };
    assert_eq!(checkouts[0].patch.read().unwrap(), b"a patch");
    let canvases = canvases.unwrap();
    assert_eq!(
        (canvases[0].0.as_str(), canvases[0].1.read().unwrap()),
        ("board.json", b"{}".to_vec())
    );
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_that_didnt_all_come_or_land_stays_on_its_worker_and_is_asked_for_again() {
    let short = "Not all of the task’s last changes came back: they stay on the worker, and are asked for again as it reconnects.";
    let (home, mut call, asked, came) = owed(true).await;
    call.send(changes(&asked, b"a patch"));
    call.exits(&asked.run_id, Ends::Stopped, None);
    call.fails(Code::Unavailable, short).await;
    assert!(matches!(
        came.lock().unwrap().take(),
        Some(Brought::Short(_))
    ));
    assert_eq!(home.ledger.outstanding(&home.worker_id).unwrap().len(), 1);
    let (home, mut call, asked, came) = owed(false).await;
    call.send(changes(&asked, b""));
    call.send(listing(&asked, Vec::new()));
    call.exits(&asked.run_id, Ends::Stopped, None);
    call.fails(Code::Unavailable, short).await;
    let brought = came.lock().unwrap().take();
    assert!(
        matches!(brought, Some(Brought::Whole { canvases: None, .. })),
        "{brought:?}"
    );
    assert_eq!(home.ledger.outstanding(&home.worker_id).unwrap().len(), 1);
    // Its stream gone first, whoever would land it hears so.
    let (_home, call, asked, came) = owed(true).await;
    call.send(changes(&asked, b"a patch"));
    drop(call);
    settles().await;
    assert!(
        matches!(came.lock().unwrap().take(), Some(Brought::Short(why)) if why.contains("connection ended"))
    );
    // What it wasn't asked for ends its stream.
    let (_home, mut call, asked, _) = owed(true).await;
    call.send(patch(&asked, b"unsaid"));
    let why = "The worker sent changes of its run the workspace didn’t ask for.";
    call.fails(Code::InvalidArgument, why).await;
}

#[tokio::test(start_paused = true)]
async fn nothing_of_a_run_its_project_no_longer_grants_lands_and_its_stop_is_recorded() {
    let (home, mut call, asked, came) = owed(true).await;
    home.ledger.unassign(&home.worker_id, &project()).unwrap();
    call.send(changes(&asked, b"a patch"));
    call.send(patch(&asked, b"a patch"));
    call.exits(&asked.run_id, Ends::Stopped, None);
    assert_eq!(call.ends().await, None);
    assert!(matches!(
        came.lock().unwrap().take(),
        Some(Brought::Withdrawn)
    ));
    assert!(home.ledger.outstanding(&home.worker_id).unwrap().is_empty());
}
