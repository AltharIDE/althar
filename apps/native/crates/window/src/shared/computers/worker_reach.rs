//! A worker that can't reach its workspace, in words (`workerReach.ts`, the kit's `WorkerReachStrip`). A worker calls its
//! workspace, never the other way round, on the addresses the workspace gave it, so where Althar can ask it over SSH, what
//! it found decides the words: which of the workspace's addresses it tried and what came back, its own network and
//! whether it is on Tailscale, and the likelier fix first, said for the two computers as they are. Where it can't be
//! asked, the workspace's own addresses and the ways a computer reaches it. The same words for Computers, the last step
//! of adding one over SSH, and the code way.

use althar_client::elsewhere::model::{
    WorkerOwnNetwork, WorkerReach, WorkerReachFound, WorkerReachResult,
};
use althar_contract::{WorkspaceWorker, WorkspaceWorkerBehind};
use althar_kit_setup::computers::{
    WorkerReachTone, WorkerReachTried, WorkerReachView, WorkerReachWay,
};
use althar_words::words;
use jiff::Timestamp;

use crate::shared::words::clock;

/// Installs Tailscale on a Linux computer and signs it in: Tailscale's own script, then its sign-in link.
pub const TAILSCALE: &str = "curl -fsSL https://tailscale.com/install.sh | sh && sudo tailscale up";

fn way(title: impl Into<String>, body: Option<String>, command: Option<&str>) -> WorkerReachWay {
    WorkerReachWay {
        title: title.into(),
        body,
        command: command.map(str::to_owned),
    }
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

fn octets(host: &str) -> Option<[u16; 4]> {
    let parts: Vec<u16> = host
        .split('.')
        .map(|part| {
            let digits =
                (1..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
            part.parse::<u16>().ok().filter(|one| digits && *one <= 255)
        })
        .collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Tailscale's own range, 100.64.0.0/10: an address there is a computer's on its tailnet.
pub fn on_tailscale(host: &str) -> bool {
    octets(host).is_some_and(|ip| ip[0] == 100 && (64..=127).contains(&ip[1]))
}

/// A local network's own ranges: 10/8, 172.16/12, 192.168/16.
fn local(host: &str) -> bool {
    octets(host).is_some_and(|[a, b, ..]| {
        a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168)
    })
}

/// A network as people say it, by its address's first three parts: 192.168.1.x.
fn network_of(host: &str) -> String {
    let first: Vec<&str> = host.split('.').take(3).collect();
    format!("{}.x", first.join("."))
}

/// What an address of the workspace is, as the person knows it.
pub fn via_of(host: &str) -> &'static str {
    let via = words().app.connections.worker_reach.via;
    if on_tailscale(host) || host.ends_with(".ts.net") {
        via.tailscale
    } else if local(host) {
        via.local
    } else if host.contains(':') {
        via.ipv6
    } else if host.ends_with(".local") || !host.contains('.') {
        via.name
    } else {
        via.internet
    }
}

/// What came back from one of them, in a few words.
fn said_of(result: WorkerReachResult, host: &str, name: &str, own: &WorkerOwnNetwork) -> String {
    let said = words().app.connections.worker_reach.said;
    match result {
        WorkerReachResult::Answered => said.answered,
        WorkerReachResult::NoAnswer => said.no_answer,
        WorkerReachResult::Refused => said.refused,
        // An address on Tailscale is out of reach from a computer that isn't on it.
        WorkerReachResult::NoRoute if on_tailscale(host) && !own.tailscale => {
            return said.no_tailscale(name);
        }
        WorkerReachResult::NoRoute => said.no_route,
        WorkerReachResult::NoName => said.no_name,
        WorkerReachResult::NotHome => said.not_in_workspace,
        WorkerReachResult::Rejected => return said.rejected(name),
        WorkerReachResult::Failed => said.failed,
    }
    .to_owned()
}

/// Each address it tried, as the strip lists them.
pub fn tried_of(reach: &WorkerReach, name: &str) -> Vec<WorkerReachTried> {
    reach
        .tried
        .iter()
        .map(|one| {
            let host = host_of(&one.address);
            WorkerReachTried {
                via: via_of(host).to_owned(),
                said: said_of(one.result, host, name, &reach.own),
                answered: one.result == WorkerReachResult::Answered,
                address: one.address.clone(),
            }
        })
        .collect()
}

/// What is known of the workspace's own network, from what it gives workers: its address on Tailscale, and on a local
/// network.
#[derive(Clone, Copy, Default)]
struct Its<'a> {
    tailscale: Option<&'a str>,
    local: Option<&'a str>,
}

fn its<'a>(addresses: impl Iterator<Item = &'a str> + Clone) -> Its<'a> {
    let mut hosts = addresses.map(host_of);
    Its {
        tailscale: hosts.clone().find(|host| on_tailscale(host)),
        local: hosts.find(|host| local(host)),
    }
}

/// The ways a computer reaches its workspace, for one Althar can't look at: Tailscale on both, or the workspace's network.
pub fn ways_back(workspace: &str, addresses: &[String], machine: &str) -> Vec<WorkerReachWay> {
    let t = words().app.connections.worker_reach;
    let its = its(addresses.iter().map(String::as_str));
    vec![
        way(
            t.both.title,
            Some(match its.tailscale {
                None => t.both.body(workspace, machine),
                Some(address) => t.same_tailnet_as(workspace, address),
            }),
            Some(TAILSCALE),
        ),
        way(
            t.on_workspaces_network(machine, workspace),
            its.local
                .map(|local| t.where_workspace_is(&network_of(local), workspace, local)),
            None,
        ),
    ]
}

/// The worker and its workspace, as the window names them.
#[derive(Clone, Copy, Debug)]
pub struct Between<'a> {
    /// The worker, as the person knows it.
    pub name: &'a str,
    /// Its workspace: This Mac, or the workspace's own name.
    pub workspace: &'a str,
    /// Where the workspace asks workers to reach it now, `host:port`, as it says; none where it can't.
    pub addresses: Option<&'a [String]>,
}

/// The way through on Tailscale that fits the two computers as they are: on it, or not, each.
fn tailscale_way(reach: &WorkerReach, on: Between) -> WorkerReachWay {
    let t = words().app.connections.worker_reach;
    let Between {
        name, workspace, ..
    } = on;
    let given = its(reach.tried.iter().map(|one| one.address.as_str())).tailscale;
    let its = given.or_else(|| its(on.addresses?.iter().map(String::as_str)).tailscale);
    match (reach.own.tailscale, its) {
        (true, Some(address)) => way(
            t.same_tailnet.title,
            Some(t.same_tailnet.body(name, workspace, address)),
            None,
        ),
        (true, None) => way(
            t.workspace_too.title(workspace),
            Some(t.workspace_too.body(name)),
            None,
        ),
        (false, Some(address)) => way(
            t.install_tailscale(name),
            Some(t.same_tailnet_as(workspace, address)),
            Some(TAILSCALE),
        ),
        (false, None) => way(
            t.both.title,
            Some(t.both.body(workspace, name)),
            Some(TAILSCALE),
        ),
    }
}

/// Whether what it found has it reaching its workspace: one address answered, so it connects in a moment.
pub fn reaches(reach: &WorkerReach) -> bool {
    reach
        .tried
        .iter()
        .any(|one| one.result == WorkerReachResult::Answered)
}

/// What a worker found of its way back, as the strip says it: why, and the likelier fix first. `never`: it has never
/// connected, said in its title; else it can't reach its workspace now.
pub fn reach_view_of(reach: &WorkerReach, on: Between, never: bool) -> WorkerReachView {
    let t = words().app.connections.worker_reach;
    let Between {
        name,
        workspace,
        addresses,
    } = on;
    let tried = tried_of(reach, name);
    if reaches(reach) {
        return WorkerReachView {
            title: t.reaches.title(name, workspace),
            line: Some(t.reaches.line.to_owned()),
            tone: Some(WorkerReachTone::Waiting),
            tried,
            ..WorkerReachView::default()
        };
    }
    let says = |line: String, ways: Vec<WorkerReachWay>| WorkerReachView {
        title: if never {
            t.never_reached(name, workspace)
        } else {
            t.cant_reach(name, workspace)
        },
        line: Some(line),
        ways,
        tried: tried.clone(),
        ..WorkerReachView::default()
    };
    let came = |result| reach.tried.iter().find(|one| one.result == result);
    if let Some(rejected) = came(WorkerReachResult::Rejected) {
        let host = host_of(&rejected.address);
        return says(
            (t.rejected).line(workspace, host, name, rejected.detail.as_deref()),
            vec![way(
                t.rejected.title(name),
                Some(t.rejected.body(workspace, name)),
                None,
            )],
        );
    }
    let refused = came(WorkerReachResult::Refused).is_some();
    if let Some(other) = came(WorkerReachResult::NotHome).filter(|_| !refused) {
        return says(
            (t.something_else).line(workspace, host_of(&other.address), name),
            vec![
                tailscale_way(reach, on),
                way(
                    t.something_else.title(workspace),
                    Some(t.something_else.body(workspace, name)),
                    None,
                ),
            ],
        );
    }
    if refused {
        return says(
            t.not_taking.line(workspace),
            vec![way(
                t.not_taking.title(workspace),
                Some(t.not_taking.body.to_owned()),
                None,
            )],
        );
    }
    // The workspace as the worker was given it, and as it is now.
    let given = its(reach.tried.iter().map(|one| one.address.as_str())).local;
    let now = addresses.and_then(|addresses| its(addresses.iter().map(String::as_str)).local);
    let own = (reach.own.addresses.iter())
        .map(String::as_str)
        .find(|host| local(host));
    let place = own.map(network_of);
    let tailscale = tailscale_way(reach, on);
    // Moved: the workspace isn't at the local address it gave the worker any more, as a laptop that changed networks isn't.
    if let (Some(given), Some(now)) = (given, now)
        && given != now
    {
        return says(
            t.moved.line(workspace, given, now),
            vec![
                tailscale,
                way(
                    t.moved.title(workspace, &network_of(given)),
                    Some(t.moved.body(name)),
                    None,
                ),
            ],
        );
    }
    if let (Some(place), Some(given)) = (&place, given)
        && *place == network_of(given)
    {
        return says(
            t.firewall.line(workspace, place),
            vec![
                way(
                    t.firewall.title(workspace),
                    Some(t.firewall.body(workspace)),
                    None,
                ),
                tailscale,
            ],
        );
    }
    says(
        match &place {
            None => t.no_local_network(reach.own.tailscale),
            Some(place) => t.another_network(place, reach.own.tailscale),
        },
        vec![
            tailscale,
            way(
                t.or_on_workspaces_network(workspace),
                given.map(|given| t.where_workspace_is(&network_of(given), workspace, given)),
                None,
            ),
        ],
    )
}

/// What is known of why a worker isn't connected: from the workspace, and from asking it over SSH.
#[derive(Clone, Debug, Default)]
pub struct AwayFacts {
    /// It has never connected to this workspace.
    pub never: bool,
    /// When it left, ISO 8601, where the workspace says.
    pub since: Option<String>,
    /// What asking it over SSH came to, where it was asked.
    pub found: Option<WorkerReachFound>,
    pub checking: bool,
    /// When it was last asked, ISO 8601.
    pub checked_at: Option<String>,
    /// Its workspace turns it away for the Althar it runs: the one of the two to update, where the workspace says.
    pub behind: Option<WorkspaceWorkerBehind>,
}

/// The facts the workspace gives of a worker that isn't connected: whether it ever has, since when it hasn't, and which
/// of the two to update where it turned the worker away for its release, where it names one this window knows. `seen` is
/// none at all where the workspace can't say, and says so (`Some(None)`) of one that never connected.
pub fn away_facts_of(worker: &WorkspaceWorker) -> AwayFacts {
    AwayFacts {
        never: worker.seen == Some(None),
        since: (worker.seen.iter().flatten()).find_map(|seen| seen.left_at.clone()),
        behind: worker.behind.clone().filter(|behind| {
            matches!(
                behind,
                WorkspaceWorkerBehind::Worker | WorkspaceWorkerBehind::Workspace
            )
        }),
        ..AwayFacts::default()
    }
}

/// One its workspace turns away for the Althar it runs, by which of the two to update: what, and the update that lets it
/// in.
fn behind_view_of(on: Between, behind: &WorkspaceWorkerBehind) -> WorkerReachView {
    let t = words().app.connections.worker_reach.behind;
    let Between {
        name, workspace, ..
    } = on;
    let (title, line, fix) = if *behind == WorkspaceWorkerBehind::Worker {
        let t = t.worker;
        let body = t.body.to_owned();
        (
            t.title(name),
            t.line(workspace),
            way(t.way(name), Some(body), None),
        )
    } else {
        let t = t.workspace;
        (
            t.title(workspace),
            t.line(name, workspace),
            way(t.way(workspace), Some(t.body(name)), None),
        )
    };
    WorkerReachView {
        title,
        line: Some(line),
        tone: Some(WorkerReachTone::Failed),
        ways: vec![fix],
        ..WorkerReachView::default()
    }
}

/// Why a worker isn't connected, as the strip at the head of its view says it, from what it found where Althar could ask
/// it, else from what the workspace knows: that it never connected, or since when it has been offline.
pub fn away_view_of(on: Between, facts: &AwayFacts, now: Timestamp) -> WorkerReachView {
    let t = words().app.connections.worker_reach;
    let Between {
        name, workspace, ..
    } = on;
    let found = facts.found.as_ref();
    let ways = || ways_back(workspace, on.addresses.unwrap_or_default(), name);
    let mut view = match (&facts.behind, found) {
        // Turned away for its release: it reaches its workspace, which says why; only another workspace's having it
        // since says more.
        (Some(behind), found) if !matches!(found, Some(WorkerReachFound::Elsewhere)) => {
            behind_view_of(on, behind)
        }
        (_, Some(WorkerReachFound::Reach { reach })) => reach_view_of(reach, on, facts.never),
        (_, Some(WorkerReachFound::Elsewhere)) => WorkerReachView {
            title: t.elsewhere.title(name),
            line: Some(t.elsewhere.line(workspace)),
            ways: vec![way(
                t.elsewhere.remove(name),
                Some(t.elsewhere.keeps(workspace)),
                None,
            )],
            ..WorkerReachView::default()
        },
        (_, Some(WorkerReachFound::Off)) => WorkerReachView {
            title: t.off.title(name),
            line: Some(t.off.line.to_owned()),
            ways: ways(),
            ..WorkerReachView::default()
        },
        (_, found) => {
            let unsaid = found.is_some();
            let (title, line) = if facts.never {
                (
                    t.not_connected.never(name, workspace),
                    t.not_connected.never_line(workspace, unsaid),
                )
            } else {
                (
                    match &facts.since {
                        None => t.not_connected.offline(name),
                        Some(since) => t.not_connected.offline_since(name, &clock(since, now)),
                    },
                    t.not_connected.offline_line(workspace, unsaid),
                )
            };
            // Nothing was found out, so no note of when it was asked.
            return WorkerReachView {
                title,
                line: Some(line),
                tone: Some(WorkerReachTone::Waiting),
                ways: ways(),
                checking: facts.checking,
                ..WorkerReachView::default()
            };
        }
    };
    view.checking = facts.checking;
    view.note = (facts.checked_at.as_ref()).map(|at| t.checked_at(&clock(at, now)));
    view
}

/// The line under Never connected or Offline, on its row: why in a few words, or since when.
pub fn away_line_of(workspace: &str, facts: &AwayFacts, now: Timestamp) -> Option<String> {
    let t = words().app.connections.worker_reach.row;
    if facts.found == Some(WorkerReachFound::Elsewhere) {
        return Some(t.elsewhere.to_owned());
    }
    let since = facts.since.as_ref().map(|since| clock(since, now));
    let then = |why: String| match &since {
        None => why,
        Some(since) => t.since_then(since, &why),
    };
    match &facts.behind {
        Some(WorkspaceWorkerBehind::Worker) => return Some(then(t.update_worker.to_owned())),
        Some(_) => return Some(then(t.update_workspace(workspace))),
        None => {}
    }
    let cant = matches!(&facts.found, Some(WorkerReachFound::Reach { reach }) if !reaches(reach));
    if facts.never {
        return Some(if cant {
            t.cant_reach(workspace)
        } else {
            t.never(workspace)
        });
    }
    if cant {
        return Some(then(t.cant_reach(workspace)));
    }
    since.map(|since: String| t.since(&since))
}

/// The code's way, once nothing has used it in a while: the ways a machine reaches its workspace, quiet, as nothing is
/// known wrong.
pub fn code_waited_of(workspace: &str, addresses: &[String]) -> WorkerReachView {
    let t = words().app.connections.worker_reach;
    WorkerReachView {
        title: t.code_waited.title.to_owned(),
        line: Some(t.code_waited.line(workspace)),
        tone: Some(WorkerReachTone::Waiting),
        ways: ways_back(workspace, addresses, t.the_machine),
        ..WorkerReachView::default()
    }
}

/// One that reaches its workspace, its workspace taking its certificate, yet hasn't connected a while after: its
/// service, most likely, isn't running, or can't start. What it says there, and starting it again.
pub fn unconnected_view_of(on: Between) -> WorkerReachView {
    let t = words().app.connections.worker_reach.unconnected;
    WorkerReachView {
        title: t.title(on.name, on.workspace),
        line: Some(t.line(on.workspace)),
        ways: vec![
            way(
                t.see,
                Some(t.on(on.name)),
                Some("journalctl --user -u althar-worker.service -n 30 --no-pager"),
            ),
            way(
                t.restart,
                Some(t.on(on.name)),
                Some("systemctl --user restart althar-worker.service"),
            ),
        ],
        ..WorkerReachView::default()
    }
}

/// A worker a code added that joined its workspace but hasn't connected: its worker port, not its enrollment's, is
/// blocked.
pub fn joined_view_of(on: Between) -> WorkerReachView {
    let t = words().app.connections.worker_reach.joined;
    let addresses = on.addresses.unwrap_or_default();
    let port = (addresses.first()).map(|address| {
        address
            .rsplit_once(':')
            .map_or(address.as_str(), |(_, port)| port)
    });
    let mut ways = vec![way(
        t.port(on.workspace),
        Some(t.port_body(on.workspace, port)),
        None,
    )];
    ways.extend(
        ways_back(on.workspace, addresses, on.name)
            .into_iter()
            .take(1),
    );
    ways.push(way(t.again, Some(t.again_body(on.workspace)), None));
    WorkerReachView {
        title: t.title(on.name, on.workspace),
        line: Some(t.line.to_owned()),
        ways,
        ..WorkerReachView::default()
    }
}
