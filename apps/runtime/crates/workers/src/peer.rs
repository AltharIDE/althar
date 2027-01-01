//! Who is at the other end of a worker's connection, by the certificate its TLS proved: the certificate's own fingerprint, or its
//! key's, which stays through a certificate signed again. Asked of the ledger as each thing is, so one removed is out at once.

use althar_rt_reach::encoded::hex;
use ring::digest::{SHA256, digest};
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::ledger::{Ledger, LedgerError};

/// A verified peer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    certificate: String,
    key: Option<String>,
}

/// How the workspace has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Enrolled(String),
    /// The person removed it, and hasn't added it again.
    Removed,
    Unknown,
}

impl Peer {
    /// For tests: one of this certificate's fingerprint.
    #[cfg(test)]
    pub(crate) fn known(certificate: &str) -> Self {
        Self {
            certificate: certificate.to_owned(),
            key: None,
        }
    }

    /// The peer of a certificate, DER.
    pub fn of(certificate: &[u8]) -> Self {
        let sha = |bytes: &[u8]| hex(digest(&SHA256, bytes).as_ref());
        let read = X509Certificate::from_der(certificate).ok();
        let key = read.map(|(_, read)| format!("key:{}", sha(read.public_key().raw)));
        Self {
            certificate: sha(certificate),
            key,
        }
    }

    /// Its certificate's own fingerprint, which an operator enrolls it by.
    pub(crate) fn fingerprint(self) -> String {
        self.certificate
    }

    /// The worker it is, enrolled now.
    pub fn enrolled(&self, ledger: &Ledger) -> Result<Option<String>, LedgerError> {
        if let Some(worker) = ledger.worker_for(&self.certificate)? {
            return Ok(Some(worker));
        }
        match &self.key {
            Some(key) => ledger.worker_for(key),
            None => Ok(None),
        }
    }

    /// How it stands.
    pub fn standing(&self, ledger: &Ledger) -> Result<Standing, LedgerError> {
        if let Some(worker) = self.enrolled(ledger)? {
            return Ok(Standing::Enrolled(worker));
        }
        let by_key = |key: &String| ledger.is_removed(key);
        let removed = ledger.is_removed(&self.certificate)?
            || self.key.as_ref().map(by_key).transpose()? == Some(true);
        Ok(if removed {
            Standing::Removed
        } else {
            Standing::Unknown
        })
    }
}
