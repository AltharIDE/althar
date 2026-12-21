//! A project's repository, only on this computer, put on a code host from a finished task's card, where the person asked
//! for it: a new repository there, under the owner they choose, named as the project's repository is, private unless they
//! say; main pushed and followed. From then the project is on that host, and the task's card opens its pull request there
//! (the renderer's `shared/cards/PutOnHost.tsx`).
//!
//! A form the code host checks (the name may be taken there): busy until it answers, its error at the name.

use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{ReadKey, Workspace, command_id, refusal_of};
use althar_contract::{
    ConnectionList, ConnectionSummaryState, HeardConnectionSummary, Lane, Product,
    PublishRepositoryPayload, PublishRepositoryPayloadAt, PublishRepositoryPayloadAtProjectId,
    RepositoryOwner, Service, calls,
};
use althar_words::words;

use crate::model::{Scope, State};
use crate::shared::words::{Brand, product_brand};

/// What a repository is put on, as the task's card names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostConnection {
    pub id: String,
    pub name: String,
    pub product: Product,
    pub thing: String,
}

/// Where a refused publication is said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorAt {
    /// The name is taken there: at the name.
    Name,
    /// On the card.
    Card,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutError {
    pub at: ErrorAt,
    pub said: String,
}

#[derive(Clone)]
struct Form {
    owner_id: Option<String>,
    name: String,
    hidden: bool,
    busy: bool,
    error: Option<PutError>,
}

/// The project's repositories as the renderer keys them (`keys.repositories(projectId)`), for the feed's rules.
pub fn repositories_key(project_id: &str) -> ReadKey {
    ReadKey::new("repositories").and(project_id)
}

/// A repository put on a host.
pub struct PutOnHost {
    workspace: Rc<Workspace>,
    project_id: String,
    repository: String,
    connection: HostConnection,
    branch: String,
    owners: Watch<Vec<RepositoryOwner>>,
    form: State<Form>,
    on_done: Rc<dyn Fn()>,
    on_back: Rc<dyn Fn()>,
    scope: Scope,
}

impl PutOnHost {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace: Rc<Workspace>,
        scope: &Scope,
        project_id: &str,
        repository: &str,
        name: &str,
        branch: &str,
        connection: HostConnection,
        on_done: impl Fn() + 'static,
        on_back: impl Fn() + 'static,
    ) -> PutOnHost {
        let told = scope.clone();
        let owners =
            workspace
                .reads()
                .watch(&keys::repository_owners(&connection.id), true, move || {
                    told.changed()
                });
        PutOnHost {
            workspace,
            project_id: project_id.to_owned(),
            repository: repository.to_owned(),
            connection,
            branch: branch.to_owned(),
            owners,
            form: State::new(
                Form {
                    owner_id: None,
                    name: name.to_owned(),
                    hidden: true,
                    busy: false,
                    error: None,
                },
                scope,
            ),
            on_done: Rc::new(on_done),
            on_back: Rc::new(on_back),
            scope: scope.clone(),
        }
    }

    /// The card's title: where it goes, and what that host calls it.
    pub fn title(&self) -> String {
        words()
            .app
            .conversation
            .put_on_host
            .title(&self.connection.name, &self.connection.thing)
    }

    pub fn note(&self) -> String {
        words().app.conversation.put_on_host.note(&self.branch)
    }

    pub fn brand(&self) -> Brand {
        product_brand(self.connection.product)
    }

    /// The owners it may go under: none until the host says.
    pub fn owners(&self) -> Option<Vec<RepositoryOwner>> {
        self.owners.data().map(|owners| (*owners).clone())
    }

    /// The owner it goes under: the one chosen, else the first.
    pub fn owner(&self) -> Option<RepositoryOwner> {
        let owners = self.owners.data()?;
        let chosen = self.form.get().owner_id.clone();
        chosen
            .and_then(|id| owners.iter().find(|one| one.id == id).cloned())
            .or_else(|| owners.first().cloned())
    }

    pub fn choose_owner(&self, id: &str) {
        self.form.update(|form| form.owner_id = Some(id.to_owned()));
    }

    pub fn name(&self) -> String {
        self.form.get().name.clone()
    }

    pub fn set_name(&self, next: &str) {
        self.form.update(|form| {
            form.name = next.to_owned();
            if form
                .error
                .as_ref()
                .is_some_and(|error| error.at == ErrorAt::Name)
            {
                form.error = None;
            }
        });
    }

    pub fn private(&self) -> bool {
        self.form.get().hidden
    }

    pub fn set_private(&self, private: bool) {
        self.form.update(|form| form.hidden = private);
    }

    pub fn busy(&self) -> bool {
        self.form.get().busy
    }

    pub fn error(&self) -> Option<PutError> {
        self.form.get().error.clone()
    }

    /// Whether Create can be pressed: an owner, and a name.
    pub fn can_create(&self) -> bool {
        self.owner().is_some() && !self.name().trim().is_empty()
    }

    /// Back, which the form holds still while it is busy.
    pub fn back(&self) {
        if !self.busy() {
            (self.on_back)();
        }
    }

    /// Publishes it, and keeps the form busy until the host has answered.
    pub fn create(&self) {
        let (Some(owner), name) = (self.owner(), self.name()) else {
            return;
        };
        if name.trim().is_empty() || self.busy() {
            return;
        }
        self.form.update(|form| {
            form.busy = true;
            form.error = None;
        });
        let sent =
            self.workspace
                .calls()
                .call::<calls::PublishRepository>(PublishRepositoryPayload {
                    at: PublishRepositoryPayloadAt::ProjectId(
                        PublishRepositoryPayloadAtProjectId {
                            project_id: self.project_id.clone(),
                            repository_id: self.repository.clone(),
                            ..Default::default()
                        },
                    ),
                    command_id: command_id(),
                    connection_id: self.connection.id.clone(),
                    owner,
                    name: name.trim().to_owned(),
                    private: self.private(),
                    extra: Default::default(),
                });
        let (form, reads, project_id, done) = (
            self.form.clone(),
            self.workspace.reads().clone(),
            self.project_id.clone(),
            self.on_done.clone(),
        );
        self.scope.detach(async move {
            match sent.await {
                Ok(_) => {
                    // Its host is known now: the task and the project read again, and the card opens its pull request
                    // there.
                    reads.invalidate(
                        &repositories_key(&project_id),
                        Again::Shown,
                        Lane::Immediate,
                    );
                    for thread in reads.keys("thread", None) {
                        reads.invalidate(&thread, Again::Shown, Lane::Immediate);
                    }
                    done();
                }
                Err(failed) => {
                    let taken = refusal_of(failed.error())
                        .is_some_and(|refusal| refusal.is("PublishRefused", &["taken"]));
                    form.update(|form| {
                        form.error = Some(PutError {
                            at: if taken { ErrorAt::Name } else { ErrorAt::Card },
                            said: failed.words(),
                        });
                        form.busy = false;
                    });
                }
            }
        });
    }
}

/// The code hosts Althar works with, in the order they're offered.
const CODE_HOSTS: [Service; 3] = [Service::Github, Service::Gitlab, Service::Bitbucket];

/// What a host calls a repository.
pub fn thing_on(service: Service) -> &'static str {
    let things = &words().app.conversation.put_on_host.things;
    if service == Service::Gitlab {
        things.project
    } else {
        things.repository
    }
}

/// The service a product is an edition of: Bitbucket for Bitbucket Cloud and Data Center alike.
// features/connections/ways once ported
pub fn service_of_product(product: Product) -> Service {
    match product {
        Product::Github => Service::Github,
        Product::Gitlab => Service::Gitlab,
        Product::BitbucketCloud | Product::BitbucketDc => Service::Bitbucket,
        Product::Linear => Service::Linear,
        Product::JiraCloud | Product::JiraDc => Service::Jira,
        Product::Trello => Service::Trello,
        Product::Clickup => Service::Clickup,
    }
}

// features/connections/ways once ported
fn service_name(service: Service) -> &'static str {
    match service {
        Service::Github => "GitHub",
        Service::Gitlab => "GitLab",
        Service::Bitbucket => "Bitbucket",
        Service::Linear => "Linear",
        Service::Jira => "Jira",
        Service::Trello => "Trello",
        Service::Clickup => "ClickUp",
    }
}

// features/connections/ways once ported
fn service_brand(service: Service) -> Brand {
    match service {
        Service::Github => Brand::GitHub,
        Service::Gitlab => Brand::GitLab,
        Service::Bitbucket => Brand::Bitbucket,
        Service::Linear => Brand::Linear,
        Service::Jira => Brand::Jira,
        Service::Trello => Brand::Trello,
        Service::Clickup => Brand::ClickUp,
    }
}

/// A code host a repository can be put on.
#[derive(Clone, Debug, PartialEq)]
pub struct HostChoice {
    pub id: String,
    pub name: String,
    pub brand: Brand,
    pub thing: &'static str,
    pub connected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostChoices {
    /// The connections that are ready and host code.
    pub ready: Vec<althar_contract::ConnectionSummary>,
    pub hosts: Vec<HostChoice>,
}

/// The code hosts a repository only on this computer can be put on: each one connected, by its connection, then each other
/// one, to connect first.
pub fn host_choices(list: Option<&ConnectionList>) -> HostChoices {
    let ready: Vec<_> = list
        .map(|list| list.connections.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|connection| match connection {
            HeardConnectionSummary::ConnectionSummary(connection)
                if connection.state == ConnectionSummaryState::Ready
                    && CODE_HOSTS.contains(&service_of_product(connection.product)) =>
            {
                Some(connection.clone())
            }
            _ => None,
        })
        .collect();
    let connected = ready.iter().map(|connection| {
        let service = service_of_product(connection.product);
        HostChoice {
            id: connection.id.clone(),
            name: connection.name.clone(),
            brand: product_brand(connection.product),
            thing: thing_on(service),
            connected: true,
        }
    });
    let others = CODE_HOSTS
        .iter()
        .filter(|service| {
            !ready
                .iter()
                .any(|connection| service_of_product(connection.product) == **service)
        })
        .map(|service| HostChoice {
            id: format!("{service}"),
            name: service_name(*service).to_owned(),
            brand: service_brand(*service),
            thing: thing_on(*service),
            connected: false,
        });
    let hosts = connected.chain(others).collect();
    HostChoices { ready, hosts }
}
