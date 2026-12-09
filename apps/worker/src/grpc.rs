use std::{error::Error, io, time::Duration};

use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity};

use crate::wire::worker_control_service_client::WorkerControlServiceClient;
use crate::{HandshakeError, MAX_HELLO_BYTES, accept_home_frame, valid_id, wire, worker_hello};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a connection to the home goes quiet before it asks the home to answer, and how long it waits for the answer:
/// one to a home that went away without a word (a Mac asleep, its network gone) ends within half a minute, where TCP
/// alone would go on trying for a quarter of an hour.
const KEEPALIVE_EVERY: Duration = Duration::from_secs(15);
const KEEPALIVE_WITHIN: Duration = Duration::from_secs(10);

/// `endpoint`, its connection asking its home to answer whenever it goes quiet, and its TCP doing the same underneath.
pub(crate) fn kept_alive(endpoint: Endpoint) -> Endpoint {
    endpoint
        .http2_keep_alive_interval(KEEPALIVE_EVERY)
        .keep_alive_timeout(KEEPALIVE_WITHIN)
        .keep_alive_while_idle(true)
        .tcp_keepalive(Some(KEEPALIVE_EVERY))
        .tcp_keepalive_interval(Some(Duration::from_secs(5)))
        .tcp_keepalive_retries(Some(3))
}

pub struct WorkerEnrollment<'a> {
    pub home_id: &'a str,
    pub worker_id: &'a str,
    pub home_ca_pem: &'a [u8],
    pub worker_certificate_pem: &'a [u8],
    pub worker_private_key_pem: &'a [u8],
    /// The name the home's certificate carries, checked whatever address it is reached at: a home that is its own
    /// authority names itself so. None checks the address's own host name.
    pub server_name: Option<&'a str>,
}

pub(crate) fn endpoint(
    address: &str,
    enrollment: &WorkerEnrollment<'_>,
) -> Result<Endpoint, Box<dyn Error + Send + Sync>> {
    if !valid_id(enrollment.home_id, "home_") {
        return Err(HandshakeError::InvalidIdentity.into());
    }
    let endpoint = Endpoint::from_shared(address.to_owned())?;
    if endpoint.uri().scheme_str() != Some("https") || enrollment.home_ca_pem.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "A trusted HTTPS home is required",
        )
        .into());
    }
    let mut tls = ClientTlsConfig::new()
        .ca_certificate(Certificate::from_pem(enrollment.home_ca_pem))
        .identity(Identity::from_pem(
            enrollment.worker_certificate_pem,
            enrollment.worker_private_key_pem,
        ));
    if let Some(name) = enrollment.server_name {
        tls = tls.domain_name(name);
    }
    Ok(kept_alive(endpoint.tls_config(tls)?))
}

pub(crate) fn control_client(channel: Channel) -> WorkerControlServiceClient<Channel> {
    WorkerControlServiceClient::new(channel)
        .max_decoding_message_size(MAX_HELLO_BYTES)
        .max_encoding_message_size(MAX_HELLO_BYTES)
}

/// Confirm one enrolled TLS peer and negotiated protocol session.
pub async fn probe_home(
    address: &str,
    enrollment: WorkerEnrollment<'_>,
) -> Result<wire::HomeHello, Box<dyn Error + Send + Sync>> {
    let offer = worker_hello(enrollment.worker_id)?;
    tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
        let mut client = control_client(endpoint(address, &enrollment)?.connect().await?);
        let mut reply = client
            .connect(tokio_stream::once(offer))
            .await?
            .into_inner();
        let frame = reply.message().await?.ok_or(HandshakeError::InvalidFrame)?;
        let hello = accept_home_frame(frame, enrollment.home_id, enrollment.worker_id)?;
        if reply.message().await?.is_some() {
            return Err(HandshakeError::InvalidFrame.into());
        }
        Ok(hello)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "home_0123456789abcdef0123456789abcdef";
    const WORKER: &str = "wrk_0123456789abcdef0123456789abcdef";

    #[tokio::test]
    async fn reaches_only_a_home_it_trusts_over_https_and_gives_up_on_one_that_isnt_there() {
        let Ok(certified) = rcgen::generate_simple_self_signed(vec!["home.althar.invalid".into()])
        else {
            panic!("a certificate");
        };
        let (certificate, key) = (certified.cert.pem(), certified.signing_key.serialize_pem());
        let enrollment = |home_id, home_ca_pem| WorkerEnrollment {
            home_id,
            worker_id: WORKER,
            home_ca_pem,
            worker_certificate_pem: certificate.as_bytes(),
            worker_private_key_pem: key.as_bytes(),
            server_name: Some("home.althar.invalid"),
        };
        let trusted = enrollment(HOME, certificate.as_bytes());
        assert!(endpoint("https://127.0.0.1:7443", &trusted).is_ok());
        for (address, enrolled) in [
            ("http://127.0.0.1:7443", &trusted),
            ("not an address", &trusted),
            ("https://127.0.0.1:7443", &enrollment(HOME, b"")),
            (
                "https://127.0.0.1:7443",
                &enrollment("home_1", certificate.as_bytes()),
            ),
        ] {
            assert!(endpoint(address, enrolled).is_err(), "{address}");
        }
        // Nothing listens where it was a moment ago.
        let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
            panic!("a port");
        };
        let Ok(address) = listener.local_addr() else {
            panic!("an address");
        };
        drop(listener);
        let probed = probe_home(&format!("https://{address}"), trusted).await;
        assert!(probed.is_err());
        let unnamed = WorkerEnrollment {
            worker_id: "wrk_1",
            ..enrollment(HOME, certificate.as_bytes())
        };
        let probed = probe_home(&format!("https://{address}"), unnamed).await;
        assert!(probed.is_err_and(|error| error.to_string() == "Invalid worker or home identity"));
    }
}
