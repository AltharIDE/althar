//! What the workspace serves its devices by, as `network.json` has it (`serveWorkspace`, apps/host/src/workspace/workspace.ts):
//! its own HTTPS listener, where its administrator may have installed security keys each answer to a permission is confirmed
//! with, and Althar's relay, by the same certificate and key.

use std::net::SocketAddr;
use std::sync::Arc;

use althar_kit::clock::{Clock as _, SystemClock};
use althar_rt_api::confirmed::Confirmed;
use althar_rt_host::config::error::HostError;
use althar_rt_host::config::options::HostOptions;
use althar_rt_host::network::configuration::{RelayRead, network_files, read_network};
use althar_rt_host::network::relay::{RelayFiles, read_pass_file};
use althar_rt_reach::approvals::security_keys::ConfirmedBy;
use althar_rt_reach::certificates::Served;
use althar_rt_reach::network::NetworkOptions;
use althar_rt_reach::relay::link::{LinkEvent, PassNeed, Refusal, Reports};
use althar_rt_reach::relay::{RelayOptions, Renews};
use rustls::RootCertStore;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject as _;

use super::commands::Failed;
use super::version;
use crate::runtime::Runtime;

/// Opens what the workspace is set up to be reached by: what tells those settings from others; none where nothing is set up.
pub async fn serve(runtime: &Runtime, options: &HostOptions) -> Result<Option<String>, Failed> {
    let Some(network) = read_network(&options.profile).await? else {
        return Ok(None);
    };
    let now = SystemClock.now_millis();
    let files = network_files(options, network, RelayRead::Load, now).await?;
    let services = runtime.services();
    let confirmed_by = match files.approval_keys {
        None => None,
        Some(installed) if installed.workspace_id != runtime.instance().workspace_id => {
            let words = "The approval keys belong to a different workspace.";
            return Err(HostError::invalid(words).into());
        }
        Some(installed) => Some(ConfirmedBy {
            credentials: installed.credentials,
            answers: Arc::new(Confirmed {
                permissions: services.permissions.clone(),
                commands: services.commands.clone(),
                identities: services.identities.clone(),
                reads: runtime.reads(),
                clock: services.background.clock().clone(),
            }),
        }),
    };
    let listening = runtime.own_network().listen(NetworkOptions {
        origin: files.config.origin,
        address: SocketAddr::from((files.address, files.config.port)),
        served: files.served.clone(),
        version: version(),
        confirmed_by,
    });
    let listening = listening.await;
    listening.map_err(|error| Failed::Other(error.to_string()))?;
    if let Some(relay) = files.relay {
        let relay = relayed(runtime, relay, files.served)?;
        let linking = runtime.own_network().relay(relay).await;
        linking.map_err(|error| HostError::invalid(error.to_string()))?;
    }
    Ok(Some(files.fingerprint))
}

/// Phones in through Althar's relay too, and the workspace's workers away from its network, to the same certificate and key.
fn relayed(runtime: &Runtime, files: RelayFiles, served: Served) -> Result<RelayOptions, Failed> {
    let path = files.pass_path;
    let renews: Renews = Arc::new(move || {
        let path = path.clone();
        Box::pin(async move {
            let read = read_pass_file(path).await;
            read.inspect_err(|error| {
                tracing::warn!(%error, "This workspace’s renewed relay pass couldn’t be taken; it keeps the one it has.");
            })
            .ok()
        })
    });
    let reports: Reports = Arc::new(|event| {
        said(&event);
        Box::pin(std::future::ready(()))
    });
    let authority = files.ca.map(|ca| {
        let mut trusted = RootCertStore::empty();
        for certificate in CertificateDer::pem_slice_iter(&ca).flatten() {
            trusted.add(certificate).ok()?;
        }
        Some(trusted)
    });
    let unread = || {
        HostError::invalid("The relay authority file isn’t a certificate authority’s certificate.")
    };
    Ok(RelayOptions {
        served,
        domain: files.domain,
        key: files.key,
        pass: files.pass,
        software: format!("althar-host {}", version()),
        renews: Some(renews),
        reports,
        workers: Some(Arc::new(runtime.services().workers.clone())),
        nodes: None,
        authority: authority
            .map(|trusted| trusted.ok_or_else(unread))
            .transpose()?,
    })
}

/// Says in the journal what happened to the link, as its operator is to hear it (`relayEventLog`,
/// packages/runtime/src/api/clients/relayedDoor.ts).
fn said(event: &LinkEvent) {
    match event {
        LinkEvent::Linked { region, node, .. } => tracing::info!(
            "Linked to Althar’s relay at {node}, in {region}: phones can reach this workspace through it."
        ),
        LinkEvent::Lost { node, .. } => {
            tracing::warn!("The link to the relay at {node} was lost. Linking again.");
        }
        LinkEvent::Unreachable => {
            tracing::warn!("Althar’s relay can’t be reached from here. Trying again.");
        }
        LinkEvent::Refused { reason } => {
            let why = match reason {
                Refusal::Revoked => {
                    "The relay refused this workspace’s pass: it was revoked. Phones can’t reach this workspace through the relay until it has a new pass."
                }
                Refusal::Expired | Refusal::Pass => {
                    "The relay refused this workspace’s pass as ended or unknown to it. Trying again; a renewed pass fixes it."
                }
                Refusal::Proof => {
                    "The relay refused this workspace’s relay key: it doesn’t match the pass. Trying again."
                }
                Refusal::Protocol
                | Refusal::Region
                | Refusal::Trust
                | Refusal::Busy
                | Refusal::Other => "The relay turned the link away for now. Trying again.",
            };
            tracing::warn!("{why}");
        }
        // The link takes nothing but an instant here.
        LinkEvent::Expiring { not_after } => tracing::warn!(
            "This workspace’s relay pass ends at {not_after}, and the relay hasn’t had a renewal. Looking for one now."
        ),
        LinkEvent::Draining { node } => {
            tracing::info!("The relay node {node} is going away. Linking to another.");
        }
        // Two computers hold one relay key.
        LinkEvent::Displaced { .. } => tracing::error!(
            "Another computer linked to the relay with this workspace’s relay key, so this workspace was cut off. If you didn’t move this workspace, its relay key was copied: make a new key and get a new pass for it. Linking again in a minute."
        ),
        LinkEvent::Waiting { why } => {
            let why = match why {
                PassNeed::Revoked => {
                    "This workspace’s relay pass was revoked. Phones can’t reach it through the relay until it has a new one."
                }
                PassNeed::Refused => {
                    "The relay won’t take this workspace’s pass. Phones can’t reach it through the relay until it has a new one."
                }
                PassNeed::Due | PassNeed::Expiring | PassNeed::Ended => {
                    "This workspace’s relay pass has ended. Phones can’t reach it through the relay until it has a new one."
                }
            };
            tracing::warn!("{why}");
        }
        LinkEvent::NeedsPass { why: PassNeed::Due } => {
            tracing::info!("This workspace’s relay pass is due for renewal. Looking for a new one.")
        }
        LinkEvent::NeedsPass { .. } => {
            tracing::warn!("This workspace needs a new relay pass. Looking for one.");
        }
        LinkEvent::Renewed { .. } => {
            tracing::info!("Gave the relay this workspace’s renewed pass.");
        }
    }
}
