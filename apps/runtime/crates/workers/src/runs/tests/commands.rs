//! What works in a folder on a worker (managed.test.ts): commands, agents and terminals, started, heard, spoken to and stopped.

use tonic::Code;

use super::*;
use crate::protocol::wire::AgentRunOutcome as Ends;
use crate::runs::checkout::Checkout;
use crate::runs::commands::{Kind, Managed, OLDER_WORKER_COMMANDS, Outcome, Starts};
use crate::runs::files::contents_of;
use crate::runs::settled::Refused;

#[derive(Clone, Default)]
pub(super) struct Heard(Arc<Mutex<Vec<u8>>>);

impl Heard {
    pub(super) fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

pub(super) fn starts(digit: char, kind: Kind, heard: &Heard) -> Starts {
    let into = heard.clone();
    Starts {
        id: id("proc", digit),
        directory: String::new(),
        kind,
        hears: Arc::new(move |bytes| into.0.lock().unwrap().extend_from_slice(bytes)),
    }
}

pub(super) fn helper() -> Kind {
    Kind::Helper {
        provider_id: "codex".to_owned(),
        skills: None,
        checkout: None,
    }
}

pub(super) fn of(process: &Process, digit: char) -> wire::AgentManagedRef {
    wire::AgentManagedRef {
        run_id: process.run_id.clone(),
        command_id: id("proc", digit),
    }
}

/// Starts one, its worker saying at once that it runs.
pub(super) async fn started(
    call: &mut Call,
    process: &Process,
    digit: char,
    kind: Kind,
    heard: &Heard,
) -> Result<Managed, Refused> {
    let is_start = |frame: &said::Payload| {
        matches!(
            frame,
            said::Payload::ManagedStart(_)
                | said::Payload::HelperStart(_)
                | said::Payload::TerminalStart(_)
        )
    };
    let starting = process.start(starts(digit, kind, heard));
    let answers = async {
        call.until(is_start).await;
        call.send(says::Payload::ManagedReady(of(process, digit)));
        std::future::pending::<()>().await;
    };
    tokio::select! {
        started = starting => started,
        () = answers => unreachable!(),
    }
}

fn prints(call: &Call, process: &Process, digit: char, text: &str) {
    call.send(says::Payload::ManagedOutput(wire::AgentManagedOutput {
        managed: Some(of(process, digit)),
        data: text.as_bytes().to_vec(),
    }));
}

fn ends(call: &Call, process: &Process, digit: char, outcome: Ends, exit_code: Option<u32>) {
    call.send(says::Payload::ManagedExit(wire::AgentManagedExit {
        managed: Some(of(process, digit)),
        outcome: outcome.into(),
        exit_code,
    }));
}

#[tokio::test(start_paused = true)]
async fn a_command_is_heard_as_it_prints_and_its_end_is_said_to_be_had() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let kind = Kind::Command("make".to_owned());
    let command = started(&mut call, &process, '1', kind, &heard)
        .await
        .unwrap();
    assert!(command.is_at_work());
    prints(&call, &process, '1', "one ");
    prints(&call, &process, '1', "two");
    ends(&call, &process, '1', Ends::Exited, Some(2));
    let exit = command.exit.known_then().await.unwrap();
    assert_eq!((exit.outcome, exit.code), (Outcome::Exited, Some(2)));
    assert_eq!(heard.text(), "one two");
    assert_eq!(hears!(call, ManagedEnded), of(&process, '1'));
    assert!(!command.is_at_work());
    let refused = process
        .start(starts('1', Kind::Command(" ".to_owned()), &heard))
        .await;
    assert!(
        refused
            .err()
            .unwrap()
            .message
            .starts_with("This command is too large")
    );
}

#[tokio::test(start_paused = true)]
async fn one_is_stopped_once_its_worker_confirms_it_or_said_not_to_be() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    for (outcome, stops) in [(Ends::Stopped, true), (Ends::Unconfirmed, false)] {
        let kind = Kind::Command("make".to_owned());
        let command = started(&mut call, &process, '1', kind, &heard)
            .await
            .unwrap();
        let confirms = async {
            hears!(call, ManagedStop);
            ends(&call, &process, '1', outcome, None);
        };
        let (stopped, ()) = tokio::join!(command.stop(), confirms);
        assert_eq!(stopped.is_ok(), stops);
    }
    // One whose start nobody waits for any more is stopped as it comes.
    let starting = process.start(starts('2', Kind::Command("make".to_owned()), &heard));
    tokio::select! {
        _ = starting => unreachable!(),
        _ = call.until(|frame| matches!(frame, said::Payload::ManagedStart(_))) => {}
    }
    call.send(says::Payload::ManagedReady(of(&process, '2')));
    assert_eq!(hears!(call, ManagedStop), of(&process, '2'));
    // And one never confirmed takes its stream with it: its worker isn't answering.
    call.fails(
        Code::DeadlineExceeded,
        "The worker did not confirm the managed command in time.",
    )
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_helper_is_spoken_to_in_order_and_its_copy_sent_before_it_starts() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let lead = started(&mut call, &process, '1', helper(), &heard)
        .await
        .unwrap();
    let (one, two) = tokio::join!(lead.write(b"first "), lead.write(&[b'x'; 3000]));
    one.and(two).unwrap();
    let mut sent = Vec::new();
    while sent.len() < 3006 {
        sent.extend(hears!(call, HelperInput).data);
    }
    assert!(sent.starts_with(b"first x"));
    let copy = Checkout {
        size: 5,
        sha256: sha(b"bytes").try_into().unwrap(),
        head: commit('a'),
        basis: None,
        staged: None,
        remote: None,
        known: None,
        contents: contents_of(Bytes::from_static(b"bytes")),
    };
    let kind = Kind::Helper {
        provider_id: "codex".to_owned(),
        skills: None,
        checkout: Some(Box::new(copy)),
    };
    let starting = process.start(starts('2', kind, &heard));
    let answers = async {
        assert_eq!(hears!(call, HelperStart).checkout.unwrap().size, 5);
        assert_eq!(hears!(call, HelperCheckoutChunk).data, b"bytes");
        call.send(says::Payload::ManagedReady(of(&process, '2')));
    };
    let (reviewer, ()) = tokio::join!(starting, answers);
    let path = reviewer.unwrap().checkout_path.unwrap();
    assert_eq!(
        path,
        format!(
            "/private/worker/workspaces/{}-{}",
            process.run_id,
            id("proc", '2')
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_terminal_is_shaped_held_and_says_what_runs_in_front() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    let fronts = Arc::new(Mutex::new(Vec::new()));
    let into = fronts.clone();
    let kind = Kind::Terminal {
        cols: 80,
        rows: 0,
        fronts: Arc::new(move |name| into.lock().unwrap().push(name.to_owned())),
    };
    let heard = Heard::default();
    let terminal = started(&mut call, &process, '1', kind, &heard)
        .await
        .unwrap();
    terminal.resize(9000, 24);
    let size = hears!(call, TerminalSize);
    assert_eq!((size.cols, size.rows), (4096, 24));
    terminal.hold(true);
    while !hears!(call, TerminalFlow).paused {}
    call.send(says::Payload::TerminalFront(wire::AgentTerminalFront {
        managed: Some(of(&process, '1')),
        name: "vim".to_owned(),
    }));
    settles().await;
    assert_eq!(*fronts.lock().unwrap(), ["vim"]);
}

#[tokio::test(start_paused = true)]
async fn an_older_release_runs_only_so_many_and_what_it_lacks_asks_for_its_update() {
    let home = Home::new();
    let mut hello = home.older();
    hello.capabilities[0].many_commands = false;
    hello.capabilities[0].terminals = false;
    let mut call = home.greeted(hello).await;
    let process = home.opened(&mut call).await;
    let heard = Heard::default();
    let digits = "0123456789".chars();
    for digit in digits.take(OLDER_WORKER_COMMANDS) {
        let kind = Kind::Command("make".to_owned());
        started(&mut call, &process, digit, kind, &heard)
            .await
            .unwrap();
    }
    let refused = process
        .start(starts('9', helper(), &heard))
        .await
        .err()
        .unwrap();
    assert!(refused.message.contains("at most 8"), "{}", refused.message);
    let kind = Kind::Terminal {
        cols: 1,
        rows: 1,
        fronts: Arc::new(|_| {}),
    };
    let refused = process
        .start(starts('9', kind, &heard))
        .await
        .err()
        .unwrap();
    assert_eq!(
        refused.message,
        "Update this worker to open terminals in its task folders."
    );
}

#[tokio::test(start_paused = true)]
async fn what_a_worker_says_of_one_it_wasnt_given_ends_its_stream() {
    let home = Home::new();
    let mut call = home.connected().await;
    let process = home.opened(&mut call).await;
    prints(&call, &process, '1', "a");
    let why = "The worker sent an unassigned managed command.";
    call.fails(Code::InvalidArgument, why).await;
}
