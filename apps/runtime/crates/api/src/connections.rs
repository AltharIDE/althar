//! Connections to code hosts and trackers, of the `connections` area (packages/runtime/src/api/connections.ts): listing
//! them, signing in, a pasted token, the CLI, checking and disconnecting; what connecting a service starts from, and which
//! product answers at an address. And what is read through one, of the `projects` and `plans` areas: its repositories, whose
//! a new one can be, where issues are filed, and the person's issues.

use std::sync::{Arc, PoisonError};

use althar_connectors::model::{CodeHost, Issue, Product};
use althar_connectors::products::Beside;
use althar_kit::errors::{ErrorCode, PersonRequiredWhy};
use althar_protocol::Caller;
use althar_record::Cause;
use althar_rt_place::connections::{
    By, ConnectionError, ConnectionInfo, Connections, Offered, Pasted, Place, SignInAt,
    SignInStart as Begun, SignInState as Stands, TakenFrom, WhyEnded,
};
use althar_rt_read::{feed, project, said_null};
use althar_rt_store::ReadError;
use althar_web::Secret;
use althar_wire::generated::{
    AccessLine, CancelSignInPayload, CheckConnectionPayload, CliSignIn, ClientRole,
    ConnectCliPayload, ConnectGuide, ConnectGuideEmail, ConnectGuideTokenPage, ConnectPlace,
    ConnectTokenPayload, ConnectionCheck, ConnectionList, ConnectionSummary,
    ConnectionSummaryAccount, ConnectionSummaryWorkspace, DisconnectPayload, FindServerPayload,
    FoundServer, GetConnectGuidePayload, GetSignInPayload, HeardConnectPlace,
    HeardConnectionSummary, HeardProductOption, HostReach, HostRepository, IssueList, IssueSummary,
    ListContainersPayload, ListHostRepositoriesPayload, ListIssuesPayload,
    ListRepositoryOwnersPayload, ProductOption, ProductOptionKeyCheck, ProductOptionTokenNeeds,
    ReadHostReachPayload, RepositoryOwner, SignInStart, SignInStartBrowser, SignInStartDevice,
    SignInState, SignInStateDone, SignInStateEnded, SignInStateEndedReason, SignInStateWaiting,
    StartSignInPayload, TrackerContainer,
};
use althar_wire::server::{Answered, Failure};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::commanded::Commanded;
use crate::errors::{coded, connection_failed};
use crate::{Asked, lane};

type Done<T> = Result<T, ConnectionError>;

/// What the connectors say, as the contract has it, or the contract as they do: one word, or a shape both write alike.
pub(crate) fn wired<T: DeserializeOwned>(said: impl Serialize) -> Done<T> {
    let read = serde_json::to_value(said).and_then(serde_json::from_value);
    read.map_err(|error| ReadError::unreadable("what a connection says", error).into())
}

fn summary(info: ConnectionInfo) -> Done<ConnectionSummary> {
    Ok(ConnectionSummary {
        product: wired(&info.product)?,
        id: info.id,
        name: info.name,
        web_url: info.web_url,
        account: ConnectionSummaryAccount {
            login: info.login,
            name: info.account_name,
            extra: Default::default(),
        },
        auth: wired(info.auth)?,
        state: wired(info.state.as_str())?,
        // Said as null where it reaches more than one, or that isn't known yet.
        extra: said_null("workspace", info.workspace.is_none()),
        workspace: info.workspace.map(|workspace| ConnectionSummaryWorkspace {
            key: workspace.key,
            name: workspace.name,
            extra: Default::default(),
        }),
    })
}

/// The connections as a client is told them. One of a product this build doesn't know, made by a later Althar, is left out:
/// no client could be told of it.
fn summaries(all: Vec<ConnectionInfo>) -> Done<Vec<HeardConnectionSummary>> {
    let known = |info: &ConnectionInfo| Product::from_text(&info.product).is_some();
    let listed = all.into_iter().filter(known).map(|info| {
        let summary = summary(info)?;
        Ok(HeardConnectionSummary::ConnectionSummary(summary))
    });
    listed.collect()
}

fn option(offered: &Offered) -> Done<ProductOption> {
    let info = &offered.info;
    let checks = info.token.key_checks.iter();
    Ok(ProductOption {
        product: wired(info.product)?,
        service: wired(info.service)?,
        name: info.name.to_owned(),
        host: info.host,
        tracker: info.tracker,
        hosted_url: info.hosted.map(|hosted| hosted.web_url.to_owned()),
        self_hosted: info.self_hosted,
        workspaces: Some(info.workspaces),
        browser_sign_in: false,
        token_needs: info.token.needs.map(|needs| match needs {
            Beside::Email => ProductOptionTokenNeeds::Email,
            Beside::Key => ProductOptionTokenNeeds::Key,
        }),
        token_prefixes: (info.token.prefixes.iter())
            .map(|&it| it.to_owned())
            .collect(),
        token_help_for_key: info.token.help_for_key.map(str::to_owned),
        key_checks: checks
            .map(|check| ProductOptionKeyCheck {
                pattern: check.pattern.to_owned(),
                says: check.says.to_owned(),
                extra: Default::default(),
            })
            .collect(),
        extra: Default::default(),
    })
}

fn place(place: Place) -> Done<ConnectPlace> {
    Ok(ConnectPlace {
        product: wired(place.product)?,
        web_url: place.web_url,
        project: place.project,
        remote: place.remote,
        repositories: place.repositories,
        extra: Default::default(),
    })
}

/// Whose a command on a connection is, and what its writes are caused by.
fn by<P>(asked: &Commanded<P>) -> By {
    let cause: Cause = asked.cause();
    By {
        actor_id: asked.caller.identity.actor_id.clone(),
        cause: Some(cause),
    }
}

/// `ListConnections`: the connections here, what there is to connect, and where the projects' code is.
pub async fn list_connections((services, caller, ()): Asked<()>) -> Answered<ConnectionList> {
    let listed = async {
        let cursor = services
            .queries
            .read(lane(&caller), |connection, _| feed::cursor(connection))
            .await?;
        let all = &services.connections;
        let connections = summaries(all.list().await?)?;
        let connectors = all.connectors();
        let made = connectors.products.iter().filter(|one| one.make.is_some());
        let products = made.map(|offered| {
            let option = ProductOption {
                browser_sign_in: connectors.browser_sign_in(&offered.info),
                ..option(offered)?
            };
            Ok(HeardProductOption::ProductOption(option))
        });
        let products = products.collect::<Done<_>>()?;
        let places = all.places().await?.into_iter();
        let places = places.map(|one| Ok(HeardConnectPlace::ConnectPlace(place(one)?)));
        Ok(ConnectionList {
            cursor,
            connections,
            products,
            places: places.collect::<Done<_>>()?,
            extra: Default::default(),
        })
    };
    listed.await.map_err(connection_failed(caller.rules.tag))
}

/// Refuses a socket a sign-in it didn't start: it sets its workspace's code hosts and trackers up, as the person's own
/// window does, but follows and ends only its own.
fn its_own(caller: &Caller, flow_id: &str) -> Answered<()> {
    let began = caller.began.lock().unwrap_or_else(PoisonError::into_inner);
    if caller.identity.role != ClientRole::Socket || began.contains(flow_id) {
        return Ok(());
    }
    let why = PersonRequiredWhy::Socket;
    Err(Failure::Fail(coded(&ErrorCode::PersonRequired { why })))
}

/// `StartSignIn`.
pub async fn start_sign_in(asked: Commanded<StartSignInPayload>) -> Answered<SignInStart> {
    let given = &asked.payload;
    let started = async {
        let at = SignInAt {
            product: wired(given.product)?,
            web_url: given.web_url.clone(),
            connection_id: given.connection_id.clone(),
        };
        let actor_id = asked.caller.identity.actor_id.clone();
        asked.services.connections.start_sign_in(at, actor_id).await
    };
    let started = started.await;
    let started = started.map_err(connection_failed(asked.caller.rules.tag))?;
    let flow_id = started.flow_id;
    let began = &asked.caller.began;
    let mut began = began.lock().unwrap_or_else(PoisonError::into_inner);
    began.insert(flow_id.clone());
    Ok(match started.start {
        Begun::Device {
            user_code,
            verification_uri,
            expires_at,
        } => SignInStart::Device(SignInStartDevice {
            flow_id,
            kind: Default::default(),
            user_code,
            verification_uri,
            expires_at,
            extra: Default::default(),
        }),
        Begun::Browser { url } => SignInStart::Browser(SignInStartBrowser {
            flow_id,
            kind: Default::default(),
            url,
            extra: Default::default(),
        }),
    })
}

/// `GetSignIn`.
pub async fn get_sign_in(
    (services, caller, payload): Asked<GetSignInPayload>,
) -> Answered<SignInState> {
    its_own(&caller, &payload.flow_id)?;
    let stands = services.connections.sign_in(&payload.flow_id);
    let stands = stands
        .map_err(|error| connection_failed(caller.rules.tag)(ConnectionError::from(error)))?;
    Ok(match stands {
        Stands::Waiting => SignInState::Waiting(SignInStateWaiting::default()),
        Stands::Done { connection_id } => SignInState::Done(SignInStateDone {
            connection_id,
            state: Default::default(),
            extra: Default::default(),
        }),
        Stands::Ended {
            reason,
            message,
            install,
        } => SignInState::Ended(SignInStateEnded {
            state: Default::default(),
            reason: match reason {
                WhyEnded::Denied => SignInStateEndedReason::Denied,
                WhyEnded::Expired => SignInStateEndedReason::Expired,
                WhyEnded::Failed => SignInStateEndedReason::Failed,
            },
            message,
            install,
            extra: Default::default(),
        }),
    })
}

/// `CancelSignIn`. One already being saved is saved: it is over once that is, and `GetSignIn` says how it ended.
pub async fn cancel_sign_in(asked: Commanded<CancelSignInPayload>) -> Answered<()> {
    let flow_id = &asked.payload.flow_id;
    its_own(&asked.caller, flow_id)?;
    asked.services.connections.cancel_sign_in(flow_id).await;
    Ok(())
}

/// `ConnectToken`: what was pasted goes to the keychain, and to its service, alone.
pub async fn connect_token(asked: Commanded<ConnectTokenPayload>) -> Answered<ConnectionSummary> {
    let given = &asked.payload;
    let connected = async {
        let pasted = Pasted {
            product: wired(given.product)?,
            web_url: given.web_url.clone(),
            user: given.user.clone(),
            key: given.key.as_deref().map(Secret::new),
            token: Secret::new(given.token.as_str()),
            connection_id: given.connection_id.clone(),
        };
        let connections = &asked.services.connections;
        summary(connections.connect_token(pasted, by(&asked)).await?)
    };
    let connected = connected.await;
    connected.map_err(connection_failed(asked.caller.rules.tag))
}

/// `ConnectCli`.
pub async fn connect_cli(asked: Commanded<ConnectCliPayload>) -> Answered<ConnectionSummary> {
    let given = &asked.payload;
    let connected = async {
        let from = TakenFrom {
            product: wired(given.product)?,
            web_url: given.web_url.clone(),
            connection_id: given.connection_id.clone(),
        };
        let connections = &asked.services.connections;
        summary(connections.connect_cli(from, by(&asked)).await?)
    };
    let connected = connected.await;
    connected.map_err(connection_failed(asked.caller.rules.tag))
}

/// `Disconnect`.
pub async fn disconnect(asked: Commanded<DisconnectPayload>) -> Answered<()> {
    let id = &asked.payload.connection_id;
    let removed = asked.services.connections.remove(id, by(&asked)).await;
    removed.map_err(connection_failed(asked.caller.rules.tag))
}

/// `GetConnectGuide`.
pub async fn get_connect_guide(
    (services, caller, payload): Asked<GetConnectGuidePayload>,
) -> Answered<ConnectGuide> {
    let guided = async {
        let guide = services.connections.guide(wired(payload.service)?).await?;
        let clis = guide.clis.into_iter().map(|cli| {
            Ok(CliSignIn {
                product: wired(cli.product)?,
                web_url: cli.web_url,
                tool: wired(cli.tool.as_str())?,
                account: cli.account,
                scopes: cli.scopes,
                extra: Default::default(),
            })
        });
        let pages = guide.token_pages.into_iter().map(|page| {
            Ok(ConnectGuideTokenPage {
                product: wired(page.product)?,
                web_url: page.web_url,
                url: page.url,
                extra: Default::default(),
            })
        });
        Ok(ConnectGuide {
            service: payload.service,
            places: guide.places.into_iter().map(place).collect::<Done<_>>()?,
            clis: clis.collect::<Done<_>>()?,
            email: guide.email.map(|email| ConnectGuideEmail {
                address: email.address,
                project: email.project,
                extra: Default::default(),
            }),
            token_pages: pages.collect::<Done<_>>()?,
            extra: Default::default(),
        })
    };
    guided.await.map_err(connection_failed(caller.rules.tag))
}

/// `FindServer`.
pub async fn find_server(
    (services, caller, payload): Asked<FindServerPayload>,
) -> Answered<FoundServer> {
    let found = async {
        let connections = &services.connections;
        let service = wired(payload.service)?;
        let found = connections.find_server(service, &payload.web_url).await?;
        Ok(FoundServer {
            product: wired(found.product)?,
            web_url: found.web_url,
            reason: wired(found.reason)?,
            token_page: found.token_page,
            extra: Default::default(),
        })
    };
    found.await.map_err(connection_failed(caller.rules.tag))
}

/// `CheckConnection`.
pub async fn check_connection(
    (services, caller, payload): Asked<CheckConnectionPayload>,
) -> Answered<ConnectionCheck> {
    let checked = async {
        let project = payload.project.as_deref();
        let check = services
            .connections
            .check(&payload.connection_id, project, None);
        let check = check.await?;
        let lines = check.lines.into_iter().map(|line| {
            let asked: Vec<bool> = (line.repositories.iter().flatten())
                .map(|one| one.account_push == Some(None))
                .collect();
            let mut line: AccessLine = wired(line)?;
            // Whether the account may push where the host didn't say, said as null.
            for (one, unsaid) in line.repositories.iter_mut().flatten().zip(asked) {
                one.extra = said_null("accountPush", unsaid);
            }
            Ok(line)
        });
        Ok(ConnectionCheck {
            connection_id: check.connection_id,
            lines: lines.collect::<Done<_>>()?,
            expires_at: check.expires_at,
            renews: check.renews,
            settings: check.settings,
            extra: Default::default(),
        })
    };
    checked.await.map_err(connection_failed(caller.rules.tag))
}

/// A connection's code host; one that is a tracker alone isn't there for what is asked of a host.
async fn code_host(connections: &Connections, connection_id: &str) -> Done<Arc<dyn CodeHost>> {
    let (_, adapters) = connections.adapters(connection_id).await?;
    let none = || ReadError::not_found("connection", connection_id).into();
    adapters.host.ok_or_else(none)
}

/// `ListHostRepositories`: those a connection can reach, to choose one to clone.
pub async fn list_host_repositories(
    (services, caller, payload): Asked<ListHostRepositoriesPayload>,
) -> Answered<Vec<HostRepository>> {
    let listed = async {
        let host = code_host(&services.connections, &payload.connection_id).await?;
        wired(host.repositories().await?)
    };
    listed.await.map_err(connection_failed(caller.rules.tag))
}

/// `ReadHostReach`: a host that can't tell lists all it says it does.
pub async fn read_host_reach(
    (services, caller, payload): Asked<ReadHostReachPayload>,
) -> Answered<HostReach> {
    let reached = async {
        let host = code_host(&services.connections, &payload.connection_id).await?;
        match host.reach() {
            Some(reach) => wired(reach.await?),
            None => Ok(HostReach::default()),
        }
    };
    reached.await.map_err(connection_failed(caller.rules.tag))
}

/// `ListRepositoryOwners`: where a connection's account can make a repository.
pub async fn list_repository_owners(
    (services, caller, payload): Asked<ListRepositoryOwnersPayload>,
) -> Answered<Vec<RepositoryOwner>> {
    let listed = async {
        let host = code_host(&services.connections, &payload.connection_id).await?;
        wired(host.owners().await?)
    };
    listed.await.map_err(connection_failed(caller.rules.tag))
}

/// `ListContainers`: where a tracker's issues are filed.
pub async fn list_containers(
    (services, caller, payload): Asked<ListContainersPayload>,
) -> Answered<Vec<TrackerContainer>> {
    let listed = async {
        let id = &payload.connection_id;
        let mut trackers = services.connections.trackers().await?.into_iter();
        let found = trackers.find(|one| one.connection_id == *id);
        let found = found.ok_or_else(|| ReadError::not_found("connection", id))?;
        wired(found.tracker.containers().await?)
    };
    listed.await.map_err(connection_failed(caller.rules.tag))
}

fn listed((product, issue): (Product, Issue)) -> Done<IssueSummary> {
    Ok(IssueSummary {
        product: wired(product)?,
        r#ref: issue.reference,
        key: issue.key,
        title: issue.title,
        url: issue.url,
        status: wired(issue.status)?,
        priority: wired(issue.priority)?,
        container: issue.container,
        extra: Default::default(),
    })
}

/// `ListIssues`: the person's, for a project. One that isn't there draws on every tracker, as one bound to none does.
pub async fn list_issues(
    (services, caller, payload): Asked<ListIssuesPayload>,
) -> Answered<IssueList> {
    let issues = async {
        let id = payload.project_id;
        let project_id = id.clone();
        let bound =
            services.queries.read(lane(&caller), move |connection, _| {
                match project::tracker(connection, &project_id) {
                    Ok(tracker) => Ok(tracker.map(|tracker| tracker.connection_id)),
                    Err(ReadError::NotFound { .. }) => Ok(None),
                    Err(error) => Err(error),
                }
            });
        let bound = bound.await?;
        let issues = services.connections.my_issues(&id, bound.as_deref());
        let issues = issues.await?.into_iter().map(listed);
        Ok(IssueList {
            issues: issues.collect::<Done<_>>()?,
            extra: Default::default(),
        })
    };
    issues.await.map_err(connection_failed(caller.rules.tag))
}

#[cfg(test)]
mod tests {
    use althar_connectors::checks::access::SignedInBy;
    use althar_protocol::Headers;
    use althar_rt_place::connections::State;
    use althar_wire::generated::{ClientIdentity, calls};
    use althar_wire::rpc::Call;

    use super::*;

    fn caller(role: ClientRole) -> Caller {
        Caller {
            connection: "one".into(),
            identity: ClientIdentity {
                actor_id: "act_1".to_owned(),
                device_id: "dev_1".to_owned(),
                workspace_id: "home_1".to_owned(),
                role,
                extra: Default::default(),
            },
            rules: &calls::GetSignIn::RULES,
            admin_listener: true,
            command_line: false,
            headers: Headers::default(),
            background: false,
            approval: Default::default(),
            began: Arc::default(),
        }
    }

    #[test]
    fn one_of_a_product_this_build_doesnt_know_is_left_out_of_the_list() {
        let info = |id: &str, product: &str| ConnectionInfo {
            id: id.to_owned(),
            product: product.to_owned(),
            name: "GitHub".to_owned(),
            web_url: "https://github.com".to_owned(),
            account_id: "5".to_owned(),
            login: "you".to_owned(),
            account_name: None,
            auth: SignedInBy::Token,
            state: State::Ready,
            workspace: None,
        };
        let all = summaries(vec![info("one", "github"), info("two", "later")]).unwrap();
        let [HeardConnectionSummary::ConnectionSummary(one)] = all.as_slice() else {
            panic!("the known one alone")
        };
        assert_eq!(one.id, "one");
    }

    #[test]
    fn a_socket_follows_and_ends_only_the_sign_ins_it_started() {
        let (socket, other) = (caller(ClientRole::Socket), caller(ClientRole::Socket));
        socket.began.lock().unwrap().insert("flow".to_owned());
        assert!(its_own(&socket, "flow").is_ok());
        let Err(Failure::Fail(refused)) = its_own(&other, "flow") else {
            panic!("another socket's isn't its own")
        };
        assert_eq!(refused.reason, "PersonRequired");
        let words = "This workspace doesn’t take that from this connection yet.";
        assert_eq!(refused.message, words);
        // The person's own window follows any.
        assert!(its_own(&caller(ClientRole::Window), "flow").is_ok());
    }
}
