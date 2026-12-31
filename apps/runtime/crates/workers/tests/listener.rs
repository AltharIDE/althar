//! The workers' port, met by the worker's own client (apps/worker) over mutual TLS (packages/worker-protocol/tests/grpc/
//! grpc.test.ts).
#![allow(clippy::disallowed_methods, reason = "a test's own bridge and waits")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rt_workers::authority::{Authority, SERVER_NAME, key_fingerprint, worker_key};
use althar_rt_workers::ledger::{Command, Ledger};
use althar_rt_workers::listener::{Listener, Listens, Serves};
use althar_worker::grpc::{WorkerEnrollment, probe_home};
use althar_worker::wire::worker_control_service_client::WorkerControlServiceClient;
use althar_worker::wire::{
    DiagnosticClaim, DiagnosticLog, DiagnosticOutcome, DiagnosticRenew, DiagnosticResult,
    HomeFrame, WorkerFrame, WorkerHello, home_frame, worker_frame,
};
use rcgen::{KeyPair, PublicKeyData};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity};
use tonic::{Code, Status, Streaming};

fn id(prefix: &str, digit: char) -> String {
    format!("{prefix}{}", digit.to_string().repeat(32))
}

struct Home {
    _profile: tempfile::TempDir,
    authority: Authority,
    ledger: Ledger,
    listener: Listener,
    _scope: Scope,
}

/// A worker's key and the certificate the workspace signed for it.
struct Worker {
    id: String,
    key: String,
    certificate: String,
}

impl Home {
    async fn open() -> Self {
        let profile = tempfile::tempdir().unwrap();
        let clock = SystemClock::shared();
        let authority = Authority::of(profile.path(), clock.now_millis()).unwrap();
        let ledger = Ledger::open(profile.path(), &id("home_", '1'), clock.clone()).unwrap();
        let scope = Scope::new();
        let listens = Listens {
            workspace_id: id("home_", '1'),
            ledger: ledger.clone(),
            clock: clock.clone(),
            background: Background::new(clock),
        };
        let serves = Serves {
            authority: authority.certificate().as_bytes(),
            certificate: authority.serves.certificate.as_bytes(),
            key: authority.serves.key.as_bytes(),
        };
        let address = "127.0.0.1:0".parse().unwrap();
        let listener = Listener::open(listens, address, &serves, &scope)
            .await
            .unwrap();
        Self {
            _profile: profile,
            authority,
            ledger,
            listener,
            _scope: scope,
        }
    }

    fn enrolled(&self) -> Worker {
        let pair = KeyPair::generate().unwrap();
        let key = worker_key(&pair.subject_public_key_info()).unwrap();
        let id = self
            .ledger
            .enroll_named(&key_fingerprint(&key), "box", None)
            .unwrap();
        self.signed(id, &pair)
    }

    fn signed(&self, id: String, pair: &KeyPair) -> Worker {
        let key = worker_key(&pair.subject_public_key_info()).unwrap();
        let now = SystemClock::shared().now_millis();
        let certificate = self.authority.issue(&key, &id, now).unwrap();
        Worker {
            id,
            key: pair.serialize_pem(),
            certificate,
        }
    }

    fn address(&self) -> String {
        format!("https://127.0.0.1:{}", self.listener.port())
    }

    async fn probed(&self, worker: &Worker) -> Result<String, String> {
        let home = id("home_", '1');
        let enrollment = WorkerEnrollment {
            home_id: &home,
            worker_id: &worker.id,
            home_ca_pem: self.authority.certificate().as_bytes(),
            worker_certificate_pem: worker.certificate.as_bytes(),
            worker_private_key_pem: worker.key.as_bytes(),
            server_name: Some(SERVER_NAME),
        };
        let probed = probe_home(&self.address(), enrollment).await;
        probed
            .map(|hello| hello.session_id)
            .map_err(|error| format!("{error:?}"))
    }

    async fn channel(&self, worker: &Worker) -> Channel {
        let tls = ClientTlsConfig::new()
            .ca_certificate(Certificate::from_pem(self.authority.certificate()))
            .identity(Identity::from_pem(&worker.certificate, &worker.key))
            .domain_name(SERVER_NAME);
        let endpoint = Endpoint::from_shared(self.address()).unwrap();
        endpoint.tls_config(tls).unwrap().connect().await.unwrap()
    }

    /// An exchange begun, its hello said, and answered.
    async fn exchange(&self, worker: &Worker) -> Exchange {
        let (says, frames) = mpsc::channel(8);
        let hello = WorkerHello {
            worker_id: worker.id.clone(),
            min_version: 2,
            max_version: 2,
            accepts_diagnostics: true,
            renews_diagnostic_lease: true,
            streams_diagnostic_logs: true,
            accepts_project_commands: true,
        };
        says.send(frame(worker_frame::Payload::Hello(hello)))
            .await
            .unwrap();
        let mut client = WorkerControlServiceClient::new(self.channel(worker).await);
        let heard = client
            .connect(ReceiverStream::new(frames))
            .await
            .unwrap()
            .into_inner();
        let mut exchange = Exchange { says, heard };
        let Ok(Some(home_frame::Payload::Hello(hello))) = exchange.hears().await else {
            panic!("no hello");
        };
        assert!(hello.supports_project_commands);
        exchange
    }
}

fn frame(payload: worker_frame::Payload) -> WorkerFrame {
    WorkerFrame {
        payload: Some(payload),
    }
}

struct Exchange {
    says: mpsc::Sender<WorkerFrame>,
    heard: Streaming<HomeFrame>,
}

impl Exchange {
    async fn hears(&mut self) -> Result<Option<home_frame::Payload>, Status> {
        let heard = tokio::time::timeout(Duration::from_secs(10), self.heard.message()).await;
        Ok(heard.unwrap()?.and_then(|frame| frame.payload))
    }

    async fn says(&self, payload: worker_frame::Payload) {
        self.says.send(frame(payload)).await.unwrap();
    }

    async fn offered(&mut self) -> (String, String) {
        let Ok(Some(home_frame::Payload::DiagnosticOffer(offer))) = self.hears().await else {
            panic!("no offer");
        };
        assert!(offer.claimable_for_ms > 14_000);
        (offer.attempt_id, offer.fence)
    }

    async fn claims(&mut self, (attempt_id, fence): &(String, String)) {
        let (attempt_id, fence) = (attempt_id.clone(), fence.clone());
        self.says(worker_frame::Payload::DiagnosticClaim(DiagnosticClaim {
            attempt_id,
            fence,
        }))
        .await;
        let Ok(Some(home_frame::Payload::DiagnosticStart(start))) = self.hears().await else {
            panic!("no start");
        };
        assert!((1..=2000).contains(&start.run_for_ms));
    }

    async fn renews(
        &mut self,
        (attempt_id, fence): &(String, String),
        sequence: u32,
    ) -> Result<u32, Code> {
        let (attempt_id, fence) = (attempt_id.clone(), fence.clone());
        let renew = DiagnosticRenew {
            attempt_id,
            fence,
            sequence,
        };
        self.says(worker_frame::Payload::DiagnosticRenew(renew))
            .await;
        match self.hears().await {
            Ok(Some(home_frame::Payload::DiagnosticLease(lease))) => Ok(lease.run_for_ms),
            Ok(other) => panic!("{other:?}"),
            Err(status) => Err(status.code()),
        }
    }

    async fn ends(
        &mut self,
        (attempt_id, fence): &(String, String),
        outcome: DiagnosticOutcome,
    ) -> Result<(), Code> {
        let result = DiagnosticResult {
            attempt_id: attempt_id.clone(),
            fence: fence.clone(),
            outcome: outcome.into(),
            output: b"Linux\n".to_vec(),
        };
        self.says(worker_frame::Payload::DiagnosticResult(result))
            .await;
        match self.hears().await {
            Ok(None) => Ok(()),
            Ok(other) => panic!("{other:?}"),
            Err(status) => Err(status.code()),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_worker_enrolled_now_is_greeted_and_only_as_itself() {
    let home = Home::open().await;
    let worker = home.enrolled();
    let session = home.probed(&worker).await.unwrap();
    assert_ne!(session, home.probed(&worker).await.unwrap());

    // Signed by the authority, and nobody the ledger has.
    let stranger = home.signed(id("wrk_", 'f'), &KeyPair::generate().unwrap());
    assert!(
        home.probed(&stranger)
            .await
            .unwrap_err()
            .contains("Unauthenticated")
    );
    // Claiming to be another.
    let other = home.enrolled();
    let posing = Worker {
        id: other.id,
        ..home.enrolled()
    };
    assert!(
        home.probed(&posing)
            .await
            .unwrap_err()
            .contains("WrongWorker")
    );
    // Of an authority of its own: its TLS never gets through.
    let elsewhere = Home::open().await;
    let foreign = elsewhere.enrolled();
    let refused = home.probed(&foreign).await.unwrap_err();
    assert!(!refused.contains("Unauthenticated"), "{refused}");
    // Removed, from its next word on.
    home.ledger.revoke(&worker.id).unwrap();
    assert!(
        home.probed(&worker)
            .await
            .unwrap_err()
            .contains("Unauthenticated")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_diagnostic_is_offered_claimed_renewed_heard_and_ended() {
    let home = Home::open().await;
    let worker = home.enrolled();
    // Nothing waits for it.
    assert_eq!(home.exchange(&worker).await.hears().await.unwrap(), None);
    let attempt = home.ledger.enqueue(&worker.id, None).unwrap();
    let mut exchange = home.exchange(&worker).await;
    let offer = exchange.offered().await;
    assert_eq!(offer.0, attempt);
    // One exchange at a time.
    let mut second = home.exchange(&worker).await;
    assert_eq!(
        second.hears().await.unwrap_err().code(),
        Code::AlreadyExists
    );
    exchange.claims(&offer).await;
    assert!(exchange.renews(&offer, 1).await.unwrap() > 0);
    let log = DiagnosticLog {
        attempt_id: offer.0.clone(),
        fence: offer.1.clone(),
        offset: 0,
        output: b"Lin".to_vec(),
    };
    exchange
        .says(worker_frame::Payload::DiagnosticLog(log))
        .await;
    exchange
        .ends(&offer, DiagnosticOutcome::Succeeded)
        .await
        .unwrap();
    assert_eq!(home.ledger.log(&attempt, 0).unwrap().bytes, b"Lin");
    let result = home.ledger.result(&attempt).unwrap();
    assert_eq!(
        (result.state.as_str(), result.output.as_deref()),
        ("succeeded", Some("Linux\n"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_out_of_turn_or_of_another_attempt_ends_the_exchange() {
    let home = Home::open().await;
    let worker = home.enrolled();
    home.ledger.enqueue(&worker.id, None).unwrap();
    let mut exchange = home.exchange(&worker).await;
    let offer = exchange.offered().await;
    let forged = (offer.0.clone(), id("wfn_", '0'));
    assert_eq!(
        exchange.ends(&forged, DiagnosticOutcome::Failed).await,
        Err(Code::PermissionDenied)
    );
    // Not renewed before it is claimed, nor out of order; and claimed once.
    let mut exchange = home.exchange(&worker).await;
    exchange.offered().await;
    assert_eq!(
        exchange.renews(&offer, 1).await,
        Err(Code::FailedPrecondition)
    );
    let mut exchange = home.exchange(&worker).await;
    exchange.offered().await;
    exchange.claims(&offer).await;
    assert_eq!(
        exchange.renews(&offer, 2).await,
        Err(Code::FailedPrecondition)
    );
    let mut exchange = home.exchange(&worker).await;
    let Ok(Some(home_frame::Payload::DiagnosticOffer(again))) = exchange.hears().await else {
        panic!("no offer");
    };
    assert_eq!(again.claimable_for_ms, 0);
    assert_eq!(
        exchange.ends(&offer, DiagnosticOutcome::Cancelled).await,
        Err(Code::InvalidArgument)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_the_person_cancels_is_told_by_a_lease_of_nothing() {
    let home = Home::open().await;
    let worker = home.enrolled();
    let command = Command {
        project_id: id("proj_", '1'),
        name: "check".to_owned(),
    };
    let attempt = home.ledger.enqueue(&worker.id, Some(&command)).unwrap();
    let mut exchange = home.exchange(&worker).await;
    let offer = exchange.offered().await;
    exchange.claims(&offer).await;
    home.ledger.cancel(&attempt).unwrap();
    assert_eq!(exchange.renews(&offer, 1).await, Ok(0));
    assert_eq!(
        exchange.ends(&offer, DiagnosticOutcome::Cancelled).await,
        Ok(())
    );
    assert_eq!(home.ledger.result(&attempt).unwrap().state, "cancelled");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_from_elsewhere_is_served_as_one_on_the_port_and_said_verified_once_it_is_a_workers()
 {
    let home = Home::open().await;
    // As the relay brings one: its bytes carried, its TLS the worker's own with the workspace.
    let bridge = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = bridge.local_addr().unwrap().port();
    let verified = Arc::new(AtomicUsize::new(0));
    let (listener, told) = (home.listener.clone(), verified.clone());
    let carries = tokio::spawn(async move {
        loop {
            let (socket, _) = bridge.accept().await.unwrap();
            let told = told.clone();
            listener.inject(socket, move || {
                told.fetch_add(1, Ordering::SeqCst);
            });
        }
    });
    let through = async |worker: &Worker| {
        let workspace = id("home_", '1');
        let enrollment = WorkerEnrollment {
            home_id: &workspace,
            worker_id: &worker.id,
            home_ca_pem: home.authority.certificate().as_bytes(),
            worker_certificate_pem: worker.certificate.as_bytes(),
            worker_private_key_pem: worker.key.as_bytes(),
            server_name: Some(SERVER_NAME),
        };
        probe_home(&format!("https://127.0.0.1:{port}"), enrollment)
            .await
            .is_ok()
    };
    let worker = home.enrolled();
    assert!(through(&worker).await);
    assert_eq!(verified.load(Ordering::SeqCst), 1);
    home.ledger.revoke(&worker.id).unwrap();
    assert!(!through(&worker).await);
    assert_eq!(verified.load(Ordering::SeqCst), 1);
    carries.abort();
    // Closed, it answers nobody.
    let worker = home.enrolled();
    home.listener.close().await;
    assert!(home.probed(&worker).await.is_err());
}
