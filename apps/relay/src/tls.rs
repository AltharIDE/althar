//! TLS where the relay terminates it, which is never a client's connection to its home: the link (a public
//! certificate for `link.<region>.<domain>`, ALPN `althar-link/1`), the mesh (mutual certificates from the region's
//! private authority), and the fetch of the trust bundle. TLS 1.3 only, with `ring` as the provider.
//!
//! Also the two plaintext alerts a node answers clients with, and a stream that replays the ClientHello the node
//! already read before the rest of the socket.

use std::{
    io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    client::verify_server_name,
    crypto::{CryptoProvider, ring::default_provider},
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject},
    server::{ParsedCertificate, WebPkiClientVerifier},
    version::TLS13,
};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// The link's one ALPN protocol.
pub const LINK_ALPN: &[u8] = b"althar-link/1";
/// The mesh speaks HTTP/2.
pub const MESH_ALPN: &[u8] = b"h2";
/// The fatal alert for a name the node doesn't serve.
pub const UNRECOGNIZED_NAME: u8 = 112;
/// The fatal alert for an ALPN protocol the node won't carry.
pub const NO_APPLICATION_PROTOCOL: u8 = 120;

/// A fatal alert as a plaintext TLS record, as a node sends one before any handshake.
pub fn alert(description: u8) -> [u8; 7] {
    [21, 3, 3, 0, 2, 2, description]
}

/// Why TLS material can't be used.
#[derive(Debug, Error)]
pub enum TlsError {
    /// A PEM file couldn't be read.
    #[error("{path}: {message}")]
    Pem {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        message: String,
    },
    /// rustls refused the material.
    #[error("{what}: {source}")]
    Rustls {
        /// What was being made.
        what: &'static str,
        /// What rustls said.
        source: rustls::Error,
    },
    /// The certificate isn't for the name it must serve.
    #[error("{path} is not a certificate for {name}")]
    Name {
        /// The file.
        path: PathBuf,
        /// The name.
        name: String,
    },
}

fn pem(path: &Path, message: impl ToString) -> TlsError {
    TlsError::Pem {
        path: path.to_path_buf(),
        message: message.to_string(),
    }
}

fn rustls_error(what: &'static str) -> impl FnOnce(rustls::Error) -> TlsError {
    move |source| TlsError::Rustls { what, source }
}

/// The provider every configuration uses.
pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(default_provider())
}

/// The certificates in a PEM file, leaf first; at least one.
pub fn load_chain(path: &Path) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    let chain = CertificateDer::pem_file_iter(path)
        .map_err(|error| pem(path, error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| pem(path, error))?;
    if chain.is_empty() {
        return Err(pem(path, "no certificate in the file"));
    }
    Ok(chain)
}

/// The private key in a PEM file.
pub fn load_key(path: &Path) -> Result<PrivateKeyDer<'static>, TlsError> {
    PrivateKeyDer::from_pem_file(path).map_err(|error| pem(path, error))
}

/// Certificate authorities from a PEM file; at least one.
pub fn load_roots(path: &Path) -> Result<RootCertStore, TlsError> {
    let mut roots = RootCertStore::empty();
    for certificate in load_chain(path)? {
        roots
            .add(certificate)
            .map_err(rustls_error("a certificate authority"))?;
    }
    Ok(roots)
}

/// Whether `certificate` is for `name`, by its subject alternative names.
pub fn certificate_names(certificate: &CertificateDer<'_>, name: &str) -> bool {
    let Ok(parsed) = ParsedCertificate::try_from(certificate) else {
        return false;
    };
    let Ok(name) = ServerName::try_from(name) else {
        return false;
    };
    verify_server_name(&parsed, &name).is_ok()
}

/// The link's server: TLS 1.3, ALPN `althar-link/1` only, with a certificate that must be for `name`.
pub fn link_server(
    chain_path: &Path,
    key_path: &Path,
    name: &str,
) -> Result<ServerConfig, TlsError> {
    let chain = load_chain(chain_path)?;
    if !certificate_names(&chain[0], name) {
        return Err(TlsError::Name {
            path: chain_path.to_path_buf(),
            name: name.to_owned(),
        });
    }
    let key = load_key(key_path)?;
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(rustls_error("the link's TLS"))?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(rustls_error("the link's certificate"))?;
    config.alpn_protocols = vec![LINK_ALPN.to_vec()];
    // A home links once and holds it: resumption would only keep state for nothing.
    config.send_tls13_tickets = 0;
    Ok(config)
}

/// The mesh's server: TLS 1.3, ALPN `h2`, and a client certificate from the region's authority required.
pub fn mesh_server(
    roots: RootCertStore,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<ServerConfig, TlsError> {
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider())
        .build()
        .map_err(|error| TlsError::Pem {
            path: PathBuf::from("mesh.ca"),
            message: error.to_string(),
        })?;
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(rustls_error("the mesh's TLS"))?
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)
        .map_err(rustls_error("the mesh certificate"))?;
    config.alpn_protocols = vec![MESH_ALPN.to_vec()];
    config.send_tls13_tickets = 0;
    Ok(config)
}

/// The mesh's client: TLS 1.3, ALPN `h2`, this node's certificate, and peers' checked against the region's
/// authority.
pub fn mesh_client(
    roots: RootCertStore,
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
) -> Result<ClientConfig, TlsError> {
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(rustls_error("the mesh's TLS"))?
        .with_root_certificates(roots)
        .with_client_auth_cert(chain, key)
        .map_err(rustls_error("the mesh certificate"))?;
    config.alpn_protocols = vec![MESH_ALPN.to_vec()];
    Ok(config)
}

/// The client that fetches the trust bundle: TLS 1.3, the public authorities or the ones given.
pub fn https_client(roots: Option<RootCertStore>) -> Result<ClientConfig, TlsError> {
    let roots = roots.unwrap_or_else(|| RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    });
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(rustls_error("the trust fetch's TLS"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

/// A stream that reads `prefix` before `inner`: the ClientHello the node read to route by, given back to the TLS
/// terminator as if unread.
#[derive(Debug)]
pub struct Prefixed<S> {
    prefix: Vec<u8>,
    taken: usize,
    inner: S,
}

impl<S> Prefixed<S> {
    /// `prefix`, then `inner`.
    pub fn new(prefix: Vec<u8>, inner: S) -> Self {
        Self {
            prefix,
            taken: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Prefixed<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.taken < self.prefix.len() {
            let count = (self.prefix.len() - self.taken).min(buffer.remaining());
            let from = self.taken;
            buffer.put_slice(&self.prefix[from..from + count]);
            self.taken += count;
            if self.taken == self.prefix.len() {
                self.prefix = Vec::new();
                self.taken = 0;
            }
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(context, buffer)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Prefixed<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(context, buffer)
    }

    // rustls queues a handshake's records as separate chunks and writes them with one vectored write; without
    // this, only the first would go, and a failed handshake's last-gasp alert, written once, would be lost.
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffers: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(context, buffers)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn replays_the_prefix_then_reads_on() {
        let (mut far, near) = tokio::io::duplex(64);
        let mut stream = Prefixed::new(b"client hello".to_vec(), near);
        assert!(far.write_all(b" and the rest").await.is_ok());
        drop(far);
        let mut read = String::new();
        assert!(stream.read_to_string(&mut read).await.is_ok());
        assert_eq!(read, "client hello and the rest");
    }

    #[tokio::test]
    async fn writes_straight_to_the_stream_whatever_it_replays() {
        let (mut far, near) = tokio::io::duplex(64);
        let mut stream = Prefixed::new(b"client hello".to_vec(), near);
        assert!(stream.write_all(b"server hello").await.is_ok());
        assert!(stream.shutdown().await.is_ok());
        let mut read = String::new();
        assert!(far.read_to_string(&mut read).await.is_ok());
        assert_eq!(read, "server hello");
    }

    #[tokio::test]
    async fn passes_vectored_writes_through_so_queued_records_go_together() {
        let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:0").await else {
            panic!("a port");
        };
        let Ok(address) = listener.local_addr() else {
            panic!("an address");
        };
        let Ok(socket) = tokio::net::TcpStream::connect(address).await else {
            panic!("a connection");
        };
        let Ok((mut far, _)) = listener.accept().await else {
            panic!("accepted");
        };
        let mut stream = Prefixed::new(Vec::new(), socket);
        assert!(stream.is_write_vectored());
        let slices = [
            io::IoSlice::new(b"server hello, "),
            io::IoSlice::new(b"then the alert"),
        ];
        let written = stream.write_vectored(&slices).await.unwrap_or(0);
        assert_eq!(written, 28);
        let mut read = [0u8; 28];
        assert!(far.read_exact(&mut read).await.is_ok());
        assert_eq!(&read, b"server hello, then the alert");
    }

    #[test]
    fn writes_alerts_as_plaintext_records() {
        assert_eq!(alert(UNRECOGNIZED_NAME), [0x15, 3, 3, 0, 2, 2, 112]);
        assert_eq!(alert(NO_APPLICATION_PROTOCOL)[6], 120);
    }

    #[test]
    fn names_what_is_wrong_with_tls_material() {
        let missing = load_chain(Path::new("/nonexistent/link.pem"));
        assert!(matches!(missing, Err(TlsError::Pem { .. })));
        let Ok(folder) = tempfile::tempdir() else {
            panic!("a temporary folder");
        };
        let empty = folder.path().join("empty.pem");
        let _ = std::fs::write(&empty, "");
        let error = load_chain(&empty)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(error.contains("no certificate"), "{error}");
        let Ok(certified) =
            rcgen::generate_simple_self_signed(vec!["link.eu.althar-relay.net".to_owned()])
        else {
            panic!("a certificate");
        };
        let chain = folder.path().join("link.pem");
        let key = folder.path().join("link.key");
        let _ = std::fs::write(&chain, certified.cert.pem());
        let _ = std::fs::write(&key, certified.signing_key.serialize_pem());
        assert!(link_server(&chain, &key, "link.eu.althar-relay.net").is_ok());
        let wrong = link_server(&chain, &key, "link.na.althar-relay.net");
        assert!(matches!(wrong, Err(TlsError::Name { .. })));
        assert!(load_roots(&chain).is_ok());
        assert!(https_client(None).is_ok());
        // A file whose PEM is broken, and a key that isn't the certificate's.
        let broken = folder.path().join("broken.pem");
        let _ = std::fs::write(
            &broken,
            "-----BEGIN CERTIFICATE-----\n!!!\n-----END CERTIFICATE-----\n",
        );
        assert!(matches!(load_chain(&broken), Err(TlsError::Pem { .. })));
        let Ok(other) = rcgen::KeyPair::generate() else {
            panic!("a key");
        };
        let other_key = folder.path().join("other.key");
        let _ = std::fs::write(&other_key, other.serialize_pem());
        let mismatched = link_server(&chain, &other_key, "link.eu.althar-relay.net");
        assert!(matches!(mismatched, Err(TlsError::Rustls { .. })));
    }

    #[test]
    fn says_a_certificate_is_for_no_name_it_cant_read() {
        let Ok(certified) =
            rcgen::generate_simple_self_signed(vec!["link.eu.althar-relay.net".to_owned()])
        else {
            panic!("a certificate");
        };
        let certificate = certified.cert.der();
        assert!(certificate_names(certificate, "link.eu.althar-relay.net"));
        assert!(!certificate_names(certificate, "link.na.althar-relay.net"));
        assert!(!certificate_names(certificate, "not a name"));
        assert!(!certificate_names(
            &CertificateDer::from(b"not a certificate".to_vec()),
            "link.eu.althar-relay.net"
        ));
    }
}
