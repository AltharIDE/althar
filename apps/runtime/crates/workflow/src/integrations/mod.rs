//! The connected services as the coordinator and a task's lead reach them past what Althar models of one (ADR-097; packages/
//! runtime/src/coordinator/tools/integrationTools.ts and integrationHostTools.ts): their own APIs, an issue's whole discussion,
//! its relations and its files, Linear's documents and projects, and a pull request's reviewers, threads and reviews. What each
//! tool is, its words and its input, is the catalog's.
//!
//! What only reads is answered at any time. What writes goes on the person's word alone, through
//! [`crate::errands::Errands::execute`]: once, its answer kept, and one whose answer was lost never sent again.

mod cleaning;
mod files;
mod hosts;
mod raw;
mod reviews;
mod sending;
mod trackers;

use std::sync::{Arc, OnceLock};

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::Product;
use althar_connectors::products::info_of;
use althar_connectors::service_api::ServiceApi;
use althar_git::Git;
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Ledger, fields};
use althar_rt_place::connections::{
    Adapters, ConnectionInfo, Connections, IssueRead, State, Unread,
};
use althar_rt_read::project;
use althar_rt_sessions::input::files::SentFiles;
use althar_rt_store::{Instance, Lane, ReadError, Reads};
use althar_tools::access::Access;
use althar_tools::failure::{Failure, Fault};
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call, Handlers};

use crate::drafts::Drafts;
use crate::errands::tools::ErrandTools;
use crate::failed::Failed;
use crate::pull_requests::places::Projects;

/// What the tools stand on.
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub connections: Connections,
    pub git: Git,
    /// What an agent wrote goes out as its drafts do, and a review its lead drafted is posted from its card.
    pub drafts: Drafts,
    /// Whose folder a file is read from.
    pub files: SentFiles,
    pub errands: ErrandTools,
    /// The runtime's words for what failed.
    pub says: fn(Failed) -> Fault,
}

/// The tools, once there is all they stand on: they are served before. Cloning it shares it.
#[derive(Clone, Default)]
pub struct IntegrationTools(Arc<OnceLock<Tools>>);

#[derive(Clone)]
struct Tools {
    projects: Projects,
    drafts: Drafts,
    files: SentFiles,
    errands: ErrandTools,
    says: fn(Failed) -> Fault,
}

/// A call as its tool takes it: who calls, and what it was given, as the record keeps it.
struct Asked {
    access: Access,
    given: Json,
}

impl Asked {
    fn text(&self, name: &str) -> Option<&str> {
        self.given.text_of(name)
    }

    fn number(&self, name: &str) -> Option<f64> {
        match self.given.get(name) {
            Some(Json::Number(number)) => Some(*number),
            _ => None,
        }
    }

    /// The texts of a list it was given; none where it wasn't.
    fn list(&self, name: &str) -> Vec<String> {
        let Some(Json::List(all)) = self.given.get(name) else {
            return Vec::new();
        };
        let texts = all.iter().filter_map(|one| match one {
            Json::Text(text) => Some(text.clone()),
            _ => None,
        });
        texts.collect()
    }

    /// The pull request it names, by its link or its number.
    fn pull_request(&self) -> Option<String> {
        match self.given.get("pull_request")? {
            Json::Text(text) => Some(text.clone()),
            number @ Json::Number(_) => Some(number.text()),
            _ => None,
        }
    }
}

/// Refused in the tool's own words.
fn refused(words: impl Into<String>) -> Failure {
    Failure::Refused(words.into())
}

/// A service that didn't answer what was asked, or refused it, in its own words.
fn host_failed(failed: ConnectorFailed) -> Failure {
    Failure::Failed(Fault::of("ConnectorFailed", &failed.message))
}

/// An issue that couldn't be read: its tracker's own words, or that none has it, where the TypeScript answers with nothing.
fn unread(unread: Unread, wanted: &str) -> Failure {
    match unread {
        Unread::Tracker(failed) => host_failed(failed),
        unread => refused(unread.refusal(wanted)),
    }
}

/// Which connections a tool can use.
#[derive(Clone, Copy)]
enum Kind {
    Host,
    Tracker,
    Linear,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Tracker => "tracker",
            Self::Linear => "linear",
        }
    }

    fn has(self, product: Product) -> bool {
        let info = info_of(product);
        match self {
            Self::Host => info.host,
            Self::Tracker => info.tracker,
            Self::Linear => product == Product::Linear,
        }
    }
}

/// A connection found, with its API.
#[derive(Clone)]
struct Connected {
    connection_id: String,
    product: Product,
    adapters: Adapters,
    api: Arc<dyn ServiceApi>,
}

/// An issue, on the connection it was read through.
#[derive(Clone)]
struct IssueOn {
    on: Connected,
    issue: althar_connectors::model::Issue,
}

/// A connection as the tool that lists them says it.
fn info_said(one: &ConnectionInfo) -> Json {
    let workspace = one.workspace.as_ref();
    let workspace =
        workspace.map(|at| fields! { "key" => at.key.as_str(), "name" => at.name.as_str() });
    fields! {
        "id" => one.id.as_str(),
        "product" => one.product.as_str(),
        "name" => one.name.as_str(),
        "webUrl" => one.web_url.as_str(),
        "account" => fields! {
            "id" => one.account_id.as_str(),
            "login" => one.login.as_str(),
            "name" => one.account_name.as_deref(),
        },
        "auth" => one.auth.as_str(),
        "state" => one.state.as_str(),
        "workspace" => workspace,
    }
}

impl Tools {
    fn connections(&self) -> &Connections {
        &self.projects.connections
    }

    fn failed(&self, error: impl Into<Failed>) -> Failure {
        Failure::Failed((self.says)(error.into()))
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, Failure> {
        let read = self.projects.reads.run(Lane::Background, read).await;
        read.map_err(|error| self.failed(error))
    }

    async fn lists(self, _: Asked) -> Result<String, Failure> {
        let all = self.connections().list().await;
        let all = all.map_err(|error| self.failed(error))?;
        Ok(Json::List(all.iter().map(info_said).collect()).text())
    }

    /// The one ready connection meant by a name, or by none where there is only one: two workspaces never silently share an
    /// operation.
    async fn connected(&self, named: Option<&str>, kind: Kind) -> Result<Connected, Failure> {
        let all = self.connections().list().await;
        let all = all.map_err(|error| self.failed(error))?;
        // One of a product this build doesn't know, made by a later Althar, is passed over: nothing here can ask it.
        let of_kind = all.iter().filter_map(|one| {
            let product = Product::from_text(&one.product).filter(|product| kind.has(*product));
            product
                .filter(|_| one.state == State::Ready)
                .map(|product| (one, product))
        });
        let of_kind: Vec<(&ConnectionInfo, Product)> = of_kind.collect();
        let exact = of_kind
            .iter()
            .find(|(one, _)| Some(one.id.as_str()) == named);
        let key = named.map(|named| trim(named).to_lowercase());
        let is_named = |one: &ConnectionInfo| {
            let Some(key) = &key else { return true };
            let workspace = one.workspace.as_ref();
            let of =
                |pick: fn(&althar_connectors::model::Workspace) -> &String| workspace.map(pick);
            let names = [
                Some(&one.product),
                Some(&one.name),
                of(|at| &at.key),
                of(|at| &at.name),
            ];
            let mut names = names.into_iter().chain([Some(&one.web_url)]).flatten();
            names.any(|name| name.to_lowercase() == *key)
        };
        let mut matches = (of_kind.iter()).filter(|(one, _)| is_named(one));
        let found = match exact {
            Some(exact) => Some(exact),
            None => matches.next().filter(|_| matches.next().is_none()),
        };
        let Some((one, product)) = found else {
            return Err(refused(format!(
                "Name one connected {} with connection; list_integrations gives the IDs and workspaces.",
                kind.as_str()
            )));
        };
        self.reached(&one.id, *product).await
    }

    async fn reached(&self, connection_id: &str, product: Product) -> Result<Connected, Failure> {
        let adapters = self.connections().adapters(connection_id).await;
        let (_, adapters) = adapters.map_err(|error| self.failed(error))?;
        let api = adapters.api.clone();
        let no_api = || refused("This connection has no authenticated API transport.");
        Ok(Connected {
            connection_id: connection_id.to_owned(),
            product,
            api: api.ok_or_else(no_api)?,
            adapters,
        })
    }

    /// An issue as its tracker has it now, wherever it is.
    async fn issue_at(&self, asked: &Asked) -> Result<IssueOn, Failure> {
        let project = asked.access.project_id.clone();
        let bound = self.read(move |connection| project::tracker(connection, &project));
        let bound = bound.await?.map(|bound| bound.connection_id);
        let named = asked.text("issue").unwrap_or_default();
        let read =
            (self.connections()).read_issue(named, &asked.access.project_id, bound.as_deref());
        let IssueRead {
            connection_id,
            issue,
            ..
        } = read.await.map_err(|error| unread(error, named))?;
        Ok(IssueOn {
            on: self.connected(Some(&connection_id), Kind::Tracker).await?,
            issue,
        })
    }
}

impl IntegrationTools {
    /// The runtime has all of it.
    pub fn stand_on(&self, parts: Parts) {
        let tools = Tools {
            projects: Projects {
                ledger: parts.ledger,
                reads: parts.reads,
                instance: parts.instance,
                connections: parts.connections,
                git: parts.git,
            },
            drafts: parts.drafts,
            files: parts.files,
            errands: parts.errands,
            says: parts.says,
        };
        // The runtime makes one; a second would change nothing.
        let _ = self.0.set(tools);
    }

    /// What a call does over them.
    async fn done<F, Fut>(self, call: Call, does: F) -> Result<Answer, Failure>
    where
        F: FnOnce(Tools, Asked) -> Fut,
        Fut: Future<Output = Result<String, Failure>>,
    {
        let Some(tools) = self.0.get().cloned() else {
            return Err(refused("Althar is still starting. Call it again."));
        };
        // What an agent sent is JSON, so it reads as what the record keeps.
        let given = (call.input.as_ref()).and_then(|input| Json::parse(&written(input)).ok());
        let asked = Asked {
            access: call.access,
            given: given.unwrap_or(Json::Null),
        };
        Box::pin(does(tools, asked)).await.map(Answer::Text)
    }
}

/// The tools done here, with what each answers.
pub fn handlers<A>(tools: &IntegrationTools) -> Handlers<A> {
    use trackers::{Doing, Said};
    let mut handlers = Handlers::default();
    macro_rules! does {
        ($($key:literal => $does:expr),* $(,)?) => {$(
            let its = tools.clone();
            handlers = handlers.with($key, move |call| its.clone().done(call, $does));
        )*};
    }
    does! {
        "list_integrations" => Tools::lists,
        "code_host_api" => |tools, asked| tools.calls("code_host_api", Kind::Host, asked),
        "tracker_api" => |tools, asked| tools.calls("tracker_api", Kind::Tracker, asked),
        "read_issue_comments" => Tools::reads_comments,
        "list_linear_resource" => |tools, asked| tools.resource(Doing::List, asked),
        "read_linear_resource" => |tools, asked| tools.resource(Doing::Read, asked),
        "save_linear_resource" => |tools, asked| tools.resource(Doing::Save, asked),
        "read_issue_relations" => Tools::reads_relations,
        "change_issue_relation" => Tools::changes_relation,
        "edit_issue_comment" => |tools, asked| tools.says_on_issue(Said::Again, asked),
        "reply_to_issue_comment" => |tools, asked| tools.says_on_issue(Said::InReply, asked),
        "read_issue_attachments" => Tools::reads_attachments,
        "upload_issue_attachment" => Tools::uploads,
        "search_pull_requests" => Tools::searches,
        "request_pull_request_reviewers" => Tools::asks_reviewers,
        "resolve_review_thread" => Tools::resolves,
        "mark_pull_request_draft" => Tools::puts_in_draft,
        "post_review" => Tools::posts_review,
    }
    handlers
}
