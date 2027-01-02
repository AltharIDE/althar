//! A workspace's port open here, and the workers it signed (tests/{listener,runs}.rs).
#![allow(dead_code, reason = "each test uses its own of it")]

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rt_workers::authority::{Authority, SERVER_NAME, key_fingerprint, worker_key};
use althar_rt_workers::ledger::Ledger;
use althar_rt_workers::listener::{Listener, Listens, Serves};
use althar_rt_workers::runs::pool::{Options, Pool};
use althar_worker::grpc::{WorkerEnrollment, probe_home};
use rcgen::{KeyPair, PublicKeyData};
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity};

pub fn id(prefix: &str, digit: char) -> String {
    format!("{prefix}{}", digit.to_string().repeat(32))
}

pub struct Home {
    pub _profile: tempfile::TempDir,
    pub authority: Authority,
    pub ledger: Ledger,
    pub listener: Listener,
    pub pool: Pool,
    pub _scope: Scope,
}

/// A worker's key and the certificate the workspace signed for it.
pub struct Worker {
    pub id: String,
    pub key: String,
    pub certificate: String,
}

impl Home {
    pub async fn open() -> Self {
        let profile = tempfile::tempdir().unwrap();
        let clock = SystemClock::shared();
        let authority = Authority::of(profile.path(), clock.now_millis()).unwrap();
        let ledger = Ledger::open(profile.path(), &id("home_", '1'), clock.clone()).unwrap();
        let scope = Scope::new();
        let background = Background::new(clock.clone());
        let options = Options::new(id("home_", '1').into(), ledger.clone(), background.clone());
        let pool = Pool::new(options, &scope);
        let listens = Listens {
            workspace_id: id("home_", '1'),
            ledger: ledger.clone(),
            clock: clock.clone(),
            pool: pool.clone(),
            background,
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
            pool,
            _scope: scope,
        }
    }

    pub fn enrolled(&self) -> Worker {
        let pair = KeyPair::generate().unwrap();
        let key = worker_key(&pair.subject_public_key_info()).unwrap();
        let id = self
            .ledger
            .enroll_named(&key_fingerprint(&key), "box", None)
            .unwrap();
        self.signed(id, &pair)
    }

    pub fn signed(&self, id: String, pair: &KeyPair) -> Worker {
        let key = worker_key(&pair.subject_public_key_info()).unwrap();
        let now = SystemClock::shared().now_millis();
        let certificate = self.authority.issue(&key, &id, now).unwrap();
        Worker {
            id,
            key: pair.serialize_pem(),
            certificate,
        }
    }

    pub fn address(&self) -> String {
        format!("https://127.0.0.1:{}", self.listener.port())
    }

    pub async fn probed(&self, worker: &Worker) -> Result<String, String> {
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

    pub async fn channel(&self, worker: &Worker) -> Channel {
        let tls = ClientTlsConfig::new()
            .ca_certificate(Certificate::from_pem(self.authority.certificate()))
            .identity(Identity::from_pem(&worker.certificate, &worker.key))
            .domain_name(SERVER_NAME);
        let endpoint = Endpoint::from_shared(self.address()).unwrap();
        endpoint.tls_config(tls).unwrap().connect().await.unwrap()
    }

    /// One enrolled, and set to work on a project.
    pub fn enrolled_for(&self, project_id: &str) -> Worker {
        let worker = self.enrolled();
        self.ledger
            .assign(&worker.id, &[project_id.to_owned()])
            .unwrap();
        worker
    }

    /// One the authority signed, whom the ledger may not have.
    pub fn signed_as(&self, id: String) -> Worker {
        self.signed(id, &KeyPair::generate().unwrap())
    }
}
