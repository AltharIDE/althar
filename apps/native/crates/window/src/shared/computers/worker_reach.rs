//! Why a worker isn't connected to its workspace, and what to do (`shared/computers/workerReach.ts`), from what the
//! workspace knows: that it never connected, since when it has been offline, or that it is turned away for its release.
//!
//! Not ported: what asking the worker over SSH found.

use althar_contract::{WorkspaceWorker, WorkspaceWorkerBehind};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::words::clock;

/// Installs Tailscale on a Linux computer and signs it in: Tailscale's own script, then its sign-in link.
pub const TAILSCALE: &str = "curl -fsSL https://tailscale.com/install.sh | sh && sudo tailscale up";

/// A way to fix it: what to do, a line on it, and the command that does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    pub title: String,
    pub body: Option<String>,
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwayView {
    pub title: String,
    pub line: String,
    /// It hasn't been heard from: quiet, as nothing is known wrong. Else it can't come in, in red.
    pub waiting: bool,
    pub ways: Vec<Way>,
}

/// The host of a `host:port`, an IPv6 one without its brackets.
pub fn host_of(address: &str) -> &str {
    let host = match address.rfind(':') {
        Some(at) if at > 0 && !address.ends_with(']') => &address[..at],
        _ => address,
    };
    let host = host.strip_prefix('[').unwrap_or(host);
    host.strip_suffix(']').unwrap_or(host)
}

fn octets(host: &str) -> Option<[u8; 4]> {
    host.parse::<std::net::Ipv4Addr>()
        .ok()
        .map(|ip| ip.octets())
}

/// Tailscale's own range, 100.64.0.0/10: an address there is a computer's on its tailnet.
pub fn on_tailscale(host: &str) -> bool {
    octets(host).is_some_and(|ip| ip[0] == 100 && (64..=127).contains(&ip[1]))
}

/// A local network's own ranges: 10/8, 172.16/12, 192.168/16.
fn is_local(host: &str) -> bool {
    octets(host).is_some_and(|ip| match ip {
        [10, ..] | [192, 168, ..] => true,
        [172, b, ..] => (16..=31).contains(&b),
        _ => false,
    })
}

/// A network as people say it, by its address's first three parts: 192.168.1.x.
fn network_of(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').take(3).collect();
    format!("{}.x", parts.join("."))
}

/// The ways a computer reaches its workspace, for one Althar can't look at: Tailscale on both, or the workspace's network.
pub fn ways_back(workspace: &str, addresses: &[String], machine: Option<&str>) -> Vec<Way> {
    let t = &words().app.connections.worker_reach;
    let machine = machine.unwrap_or(t.the_machine);
    let hosts = || addresses.iter().map(|address| host_of(address));
    let tailscale = hosts().find(|host| on_tailscale(host));
    let local = hosts().find(|host| is_local(host));
    vec![
        Way {
            title: t.both.title.to_owned(),
            body: Some(match tailscale {
                None => t.both.body(workspace, machine),
                Some(its) => t.same_tailnet_as(workspace, its),
            }),
            command: Some(TAILSCALE.to_owned()),
        },
        Way {
            title: t.on_workspaces_network(machine, workspace),
            body: local.map(|its| t.where_workspace_is(&network_of(its), workspace, its)),
            command: None,
        },
    ]
}

/// What the workspace says of a worker that isn't connected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Away {
    /// It has never connected to this workspace.
    pub never: bool,
    /// When it left, where the workspace says.
    since: Option<String>,
    /// Its workspace turns it away for the Althar it runs: the one of the two to update.
    behind: Option<WorkspaceWorkerBehind>,
}

pub fn away_of(worker: &WorkspaceWorker) -> Away {
    Away {
        never: worker.seen.is_none(),
        since: worker.seen.as_ref().and_then(|seen| seen.left_at.clone()),
        behind: worker.behind.clone().filter(|behind| {
            matches!(
                behind,
                WorkspaceWorkerBehind::Worker | WorkspaceWorkerBehind::Workspace
            )
        }),
    }
}

impl Away {
    fn since(&self, now: Timestamp) -> Option<String> {
        self.since.as_deref().map(|since| clock(since, now))
    }

    /// The line under Never connected or Offline, on its row: why in a few words, or since when.
    pub fn line(&self, workspace: &str, now: Timestamp) -> Option<String> {
        let t = &words().app.connections.worker_reach.row;
        let since = self.since(now);
        if let Some(behind) = &self.behind {
            let update = match behind {
                WorkspaceWorkerBehind::Worker => t.update_worker.to_owned(),
                _ => t.update_workspace(workspace),
            };
            return Some(match since {
                None => update,
                Some(since) => t.since_then(&since, &update),
            });
        }
        if self.never {
            return Some(t.never(workspace));
        }
        since.map(|since| t.since(&since))
    }

    /// Why, as the strip at the head of its view says it, and what to do.
    pub fn view(
        &self,
        name: &str,
        workspace: &str,
        addresses: &[String],
        now: Timestamp,
    ) -> AwayView {
        let t = &words().app.connections.worker_reach;
        let way = |title: String, body: String| {
            vec![Way {
                title,
                body: Some(body),
                command: None,
            }]
        };
        match &self.behind {
            Some(WorkspaceWorkerBehind::Worker) => {
                let its = &t.behind.worker;
                return AwayView {
                    title: its.title(name),
                    line: its.line(workspace),
                    waiting: false,
                    ways: way(its.way(name), its.body.to_owned()),
                };
            }
            Some(_) => {
                let its = &t.behind.workspace;
                return AwayView {
                    title: its.title(workspace),
                    line: its.line(name, workspace),
                    waiting: false,
                    ways: way(its.way(workspace), its.body(name)),
                };
            }
            None => {}
        }
        let said = &t.not_connected;
        let (title, line) = if self.never {
            (
                said.never(name, workspace),
                said.never_line(workspace, false),
            )
        } else {
            (
                match self.since(now) {
                    None => said.offline(name),
                    Some(since) => said.offline_since(name, &since),
                },
                said.offline_line(workspace, false),
            )
        };
        AwayView {
            title,
            line,
            waiting: true,
            ways: ways_back(workspace, addresses, Some(name)),
        }
    }
}
