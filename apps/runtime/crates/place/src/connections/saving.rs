//! Making a connection, or signing one in again: once its credential has said who it signs in as, the token goes to the
//! keychain and what it is for to the store, in that order, begun together and finished together.

use std::sync::Arc;

use althar_connectors::checks::access::{
    AccessNeed, AccessReason, AccessReport, AccessState, SignedInBy,
};
use althar_connectors::model::{Account, Product, Workspace};
use althar_connectors::products::address_of;
use althar_domain::kinds;
use althar_record::{Writing, fields, set};
use althar_rt_store::ActError;
use althar_web::Secret;

use super::adopting::{Adopting, adopt};
use super::checking::Asking;
use super::errors::{ConnectionError, OtherAccount, WouldLoseReach};
use super::kept::Kept;
use super::offered::CliTool;
use super::rows::{self, ConnectionInfo, Row, SameAs, State, record};
use super::sign_ins::Wanted;
use super::{By, Connections, hostname_of};

/// A token pasted, for a product at an instance of it; with a connection, to sign it in again.
#[derive(Clone, Debug)]
pub struct Pasted {
    /// The product.
    pub product: Product,
    /// The instance's address; none for the hosted service.
    pub web_url: Option<String>,
    /// The account's email, where its product wants one.
    pub user: Option<String>,
    /// The API key the token was made for, where its product wants one.
    pub key: Option<Secret>,
    /// The token.
    pub token: Secret,
    /// The connection to sign in again.
    pub connection_id: Option<String>,
}

/// Where gh's or glab's sign-in is taken from; with a connection, to sign it in again.
#[derive(Clone, Debug)]
pub struct TakenFrom {
    /// The product.
    pub product: Product,
    /// The instance's address.
    pub web_url: String,
    /// The connection to sign in again.
    pub connection_id: Option<String>,
}

/// A sign-in to keep.
pub(super) struct New {
    pub product: Product,
    pub web_url: String,
    pub auth: SignedInBy,
    /// The tool the token is a copy of its sign-in's; none where it was signed in otherwise.
    pub cli: Option<CliTool>,
    pub secret: Kept,
    /// Whom it must sign in as: signing a connection in again.
    pub same_as: Option<SameAs>,
    /// The connection it was read as, taking a tool's sign-in over for it: once that has moved on, nothing is kept
    /// (`MovedOn`).
    pub still: Option<Row>,
    /// Whether its person still wants it, where they can say they don't: a sign-in on its service's own page.
    pub wanted: Option<Arc<Wanted>>,
}

impl New {
    /// A copy of a tool's sign-in.
    pub fn of_cli(product: Product, web_url: String, tool: CliTool, token: Secret) -> Self {
        Self {
            product,
            web_url,
            auth: SignedInBy::Token,
            cli: Some(tool),
            secret: Kept::Token {
                token,
                user: None,
                key: None,
            },
            same_as: None,
            still: None,
            wanted: None,
        }
    }
}

/// A sign-in, once its service has said whose it is.
struct Vouched {
    new: New,
    /// The address as the product keeps it: a Jira Cloud site by its origin, whatever page of it was pasted.
    web_url: String,
    api_url: String,
    account: Account,
}

/// Who a connection signs in as, and where, where a sign-in reaches one workspace: mate in FNT.
fn who_in(login: &str, workspace: Option<&Workspace>) -> String {
    workspace.map_or_else(
        || login.to_owned(),
        |workspace| format!("{login} in {}", workspace.name),
    )
}

/// Text pasted, without the space around it.
fn trimmed(secret: &Secret) -> Secret {
    Secret::new(althar_kit::js::trim(secret.told()))
}

/// Paths as a sentence names them: a, b and 2 more.
fn listed(paths: &[String]) -> String {
    match paths {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] if first.len() <= 2 => format!("{} and {last}", first.join(", ")),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    }
}

impl Vouched {
    /// The connection it renews: of the same account in the same workspace. In another, it is a connection beside it
    /// (ADR-059); one made before Althar kept workspaces is this one's, and learns it.
    fn existing(
        &self,
        connection: &rusqlite::Connection,
        device_id: &str,
    ) -> rusqlite::Result<Option<Row>> {
        let account = (
            self.new.product.as_str(),
            self.web_url.as_str(),
            self.account.id.as_str(),
        );
        let workspace = self.account.workspace.as_ref();
        rows::of_account(
            connection,
            device_id,
            account,
            workspace.map(|workspace| workspace.key.as_str()),
        )
    }

    fn cli(&self) -> &'static str {
        self.new.cli.map_or("none", CliTool::as_str)
    }

    /// Writes it as the connection `id`: made, or renewed where it is there.
    fn write(
        &self,
        writing: &Writing<'_>,
        id: &str,
        device_id: &str,
        by: &By,
        system_id: &str,
    ) -> Result<(), ConnectionError> {
        if let Some(still) = &self.new.still
            && writing.read(|connection| Ok::<_, ActError>(still.moved_on(connection)?))?
        {
            return Err(ConnectionError::MovedOn);
        }
        let (product, auth) = (self.new.product.as_str(), self.new.auth.as_str());
        let (account, at) = (&self.account, writing.timestamp()?);
        let workspace = account.workspace.as_ref();
        let key = || workspace.map(|workspace| workspace.key.clone());
        let name = workspace.map(|workspace| workspace.name.clone());
        let expires_at = self.new.secret.expires_at().map(str::to_owned);
        let from = self.new.cli.map(CliTool::as_str);
        let there = writing.read(|connection| Ok::<_, ActError>(rows::one(connection, id)?))?;
        if there.is_some() {
            let renewed = set!("connections";
                "state" => State::Ready.as_str().to_owned(),
                "api_url" => self.api_url.clone(),
                "auth" => auth.to_owned(),
                "cli" => self.cli().to_owned(),
                "account_login" => account.login.clone(),
                "account_name" => account.name.clone(),
                "expires_at" => expires_at,
                "updated_at" => at,
                "workspace_key" if key(),
                "workspace_name" if name,
            );
            let revision = writing.change(id, &renewed)?;
            let payload = fields! { "product" => product, "auth" => auth, "workspace" if key(), "cli" if from };
            let kind = "connection.renewed";
            return Ok(record(writing, id, revision, kind, payload, &by.actor_id)?);
        }
        writing.insert(&set!("connections";
            "id" => id.to_owned(),
            "device_id" => device_id.to_owned(),
            "product" => product.to_owned(),
            "web_url" => self.web_url.clone(),
            "api_url" => self.api_url.clone(),
            "account_id" => account.id.clone(),
            "account_login" => account.login.clone(),
            "account_name" => account.name.clone(),
            "auth" => auth.to_owned(),
            "cli" => self.cli().to_owned(),
            "credential_ref" => id.to_owned(),
            "expires_at" => expires_at,
            "state" => State::Ready.as_str().to_owned(),
            "created_at" => at.clone(),
            "updated_at" => at,
            "workspace_key" if key(),
            "workspace_name" if name,
        ))?;
        let payload = fields! {
            "product" => product,
            "webUrl" => self.web_url.clone(),
            "account" => account.login.clone(),
            "auth" => auth,
            "workspace" if key(),
            "cli" if from,
        };
        record(writing, id, 1, "connection.added", payload, &by.actor_id)?;
        let made = Adopting {
            id,
            product,
            web_url: &self.web_url,
            account_id: &account.id,
            workspace_key: workspace.map(|workspace| workspace.key.as_str()),
        };
        Ok(adopt(writing, &made, device_id, system_id)?)
    }
}

impl Connections {
    /// Adds a connection, or renews one for the same account, once its credential has said who it signs in as; to sign one
    /// in again, only for the account it was.
    pub(super) async fn save(&self, new: New, by: By) -> Result<ConnectionInfo, ConnectionError> {
        let vouched = self.vouched(new).await?;
        self.keeps_reach(&vouched).await?;
        let this = self.clone();
        let saving = async move {
            let (product, account) = (vouched.new.product, &vouched.account.id);
            let whose = format!("{product} {} {account}", vouched.web_url);
            let vouched = Arc::new(vouched);
            this.0
                .accounts
                .with_lock(&whose, this.put(vouched, by))
                .await
        };
        let id = self.finishing("Connections.save", saving).await?;
        self.forget(&id);
        Ok(self.row(&id).await?.info(self.connectors()))
    }

    /// Whose a sign-in is, as its service says, held to whom it must be.
    async fn vouched(&self, new: New) -> Result<Vouched, ConnectionError> {
        let connectors = self.connectors();
        let not_connected = || ConnectionError::NotConnected {
            product: new.product.as_str().to_owned(),
        };
        let offered = connectors.of(new.product);
        let info = offered.filter(|one| one.make.is_some()).map(|one| one.info);
        let info = info.ok_or_else(not_connected)?;
        let web_url = address_of(&info, &new.web_url);
        // Its API, where the address alone doesn't say it: a Jira Cloud site on its own domain has its API at its
        // atlassian.net one.
        let api_url = match info.api_at {
            Some(api_at) => api_at(connectors.fetch.as_ref(), &web_url).await,
            None => (info.api_for)(&web_url),
        };
        let credential = new.secret.credential(Some(new.product));
        let at = (api_url.as_str(), web_url.as_str());
        let account = self.account_with(new.product, at, credential).await;
        let account = account.ok_or_else(not_connected)??;
        if let Some(same_as) = &new.same_as {
            // Signed in again, it is the same account, and in the same workspace where the connection knows its own.
            let elsewhere = (same_as.workspace.as_ref())
                .zip(account.workspace.as_ref())
                .is_some_and(|(was, now)| was.key != now.key);
            if account.id != same_as.id || elsewhere {
                let login = who_in(&account.login, account.workspace.as_ref());
                let expected = who_in(&same_as.login, same_as.workspace.as_ref());
                return Err(OtherAccount { login, expected }.into());
            }
        }
        Ok(Vouched {
            new,
            web_url,
            api_url,
            account,
        })
    }

    async fn existing(&self, vouched: &Arc<Vouched>) -> Result<Option<Row>, ConnectionError> {
        let device_id = self.0.parts.instance.device_id.clone();
        let vouched = vouched.clone();
        let read = self.read(move |connection| Ok(vouched.existing(connection, &device_id)?));
        Ok(read.await?)
    }

    /// Puts a sign-in in its place: which connection it is now.
    async fn put(&self, vouched: Arc<Vouched>, by: By) -> Result<String, ConnectionError> {
        loop {
            let there = self.existing(&vouched).await?;
            let id = match &there {
                Some(row) => row.id.clone(),
                None => (self.0.parts.ledger.making()).id::<kinds::Connection>()?,
            };
            let putting = self.put_at(&id, there, &vouched, &by);
            // One disconnected meanwhile isn't brought back: this is another.
            if self.0.writing.with_lock(&id, putting).await? {
                return Ok(id);
            }
        }
    }

    /// Keeps its token and writes it as the connection `id`, while nothing else writes that one's credential; false where the
    /// one it renews is gone.
    async fn put_at(
        &self,
        id: &str,
        there: Option<Row>,
        vouched: &Arc<Vouched>,
        by: &By,
    ) -> Result<bool, ConnectionError> {
        let (parts, still) = (&self.0.parts, vouched.new.still.clone());
        let (renews, its) = (there.is_some(), id.to_owned());
        let stands = self.read(move |connection| {
            let gone = renews && rows::one(connection, &its)?.is_none();
            let moved_on = still.map(|still| still.moved_on(connection)).transpose()?;
            Ok((!gone, moved_on == Some(true)))
        });
        match stands.await? {
            (_, true) => return Err(ConnectionError::MovedOn),
            (false, _) => return Ok(false),
            _ => {}
        }
        self.stands()?;
        // Cancelled until here, it changes nothing; from here on it is saved, and a cancel waits for how it ends.
        if !(vouched.new.wanted.as_ref()).is_none_or(|wanted| wanted.saves()) {
            return Err(ConnectionError::Stopping);
        }
        let name = there.map_or_else(|| id.to_owned(), |row| row.credential_ref);
        self.keep(&name, &vouched.new.secret).await?;
        let (its, device_id, system_id) = (
            id.to_owned(),
            parts.instance.device_id.clone(),
            parts.instance.system_id.clone(),
        );
        let (kept, by) = (vouched.clone(), by.clone());
        let written = parts.ledger.write(by.cause.clone(), move |writing| {
            kept.write(writing, &its, &device_id, &by, &system_id)
        });
        let written = written.await;
        // One that wasn't made after all leaves no token behind.
        if written.is_err()
            && !renews
            && let Err(error) = parts.secrets.remove(&name).await
        {
            tracing::warn!(%error, "The token of a connection that wasn’t made couldn’t be let go of");
        }
        written.map(|()| true)
    }

    /// Fails where a browser sign-in would replace a connection's that works, by another way in, and doesn't reach a
    /// repository of the projects' on its instance which that one reaches: an organisation that refuses Althar's app keeps
    /// the token it was connected with.
    async fn keeps_reach(&self, vouched: &Vouched) -> Result<(), ConnectionError> {
        let auth = vouched.new.auth;
        if auth == SignedInBy::Token {
            return Ok(());
        }
        let device_id = self.0.parts.instance.device_id.clone();
        let account = (
            vouched.new.product,
            vouched.web_url.clone(),
            vouched.account.clone(),
        );
        let existing = self.read(move |connection| {
            let (product, web_url, account) = &account;
            let whose = (product.as_str(), web_url.as_str(), account.id.as_str());
            let workspace = account.workspace.as_ref().map(|one| one.key.as_str());
            Ok(rows::of_account(connection, &device_id, whose, workspace)?)
        });
        match existing.await? {
            Some(row) if row.state == State::Ready && row.auth != auth => {
                match self.would_lose(&row, vouched).await {
                    Ok(Some(lost)) => Err(lost.into()),
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    async fn would_lose(
        &self,
        existing: &Row,
        fresh: &Vouched,
    ) -> Result<Option<WouldLoseReach>, ConnectionError> {
        let product = fresh.new.product;
        let repositories = self.repositories_at(product, &fresh.web_url).await?;
        if repositories.is_empty() {
            return Ok(None);
        }
        let asking = Asking {
            product,
            web_url: &fresh.web_url,
            api_url: &fresh.api_url,
            credential: fresh.new.secret.credential(Some(product)),
            auth: fresh.new.auth,
            repositories: repositories.clone(),
            pushes: None,
            scopes: None,
        };
        fn reach_in(report: &AccessReport) -> Option<(AccessState, Option<&AccessReason>)> {
            let line = (report.lines.iter()).find(|line| line.need == AccessNeed::Reach)?;
            Some((line.state, line.reason.as_ref()))
        }
        let now = self.access_of(asking.clone()).await;
        if reach_in(&now).is_some_and(|(state, _)| state == AccessState::Ok) {
            return Ok(None);
        }
        let before = self.current(&existing.id).await?;
        let was = Asking {
            web_url: &existing.web_url,
            api_url: &existing.api_url,
            credential: before.credential,
            auth: existing.auth,
            ..asking
        };
        let was = self.access_of(was).await;
        // Repository by repository where both checks say each; else by the whole, all reached before and not now.
        let lost: Vec<String> = match (&now.reached, &was.reached) {
            (Some(now), Some(was)) => {
                (was.iter().filter(|path| !now.contains(path)).cloned()).collect()
            }
            _ if reach_in(&was).is_some_and(|(state, _)| state == AccessState::Ok) => {
                repositories.iter().map(|path| path.join("/")).collect()
            }
            _ => Vec::new(),
        };
        if lost.is_empty() {
            return Ok(None);
        }
        let owned_by = |owner: &str| {
            let owner_of = |path: &String| path.split('/').next().map(str::to_lowercase);
            lost.iter()
                .any(|path| owner_of(path) == Some(owner.to_lowercase()))
        };
        Ok(Some(match reach_in(&now).and_then(|(_, reason)| reason) {
            Some(AccessReason::NotInstalled { owner, url }) if owned_by(owner) => WouldLoseReach {
                message: format!(
                    "Althar isn’t installed on {owner}, so your connection keeps the sign-in it had. Install it there, then try again."
                ),
                install: url.clone(),
            },
            _ => WouldLoseReach {
                message: format!(
                    "This sign-in can’t reach {}, which your connection reaches, so it keeps the sign-in it had.",
                    listed(&lost)
                ),
                install: None,
            },
        }))
    }

    /// The connection a sign-in signs in again.
    pub(super) async fn again_of(
        &self,
        connection_id: Option<&str>,
    ) -> Result<Option<Row>, ConnectionError> {
        match connection_id {
            Some(id) => Ok(Some(self.row(id).await?)),
            None => Ok(None),
        }
    }

    /// Connects with a pasted token; with a connection, signs it in again, keeping its address, email and key, for its own
    /// account.
    pub async fn connect_token(
        &self,
        pasted: Pasted,
        by: By,
    ) -> Result<ConnectionInfo, ConnectionError> {
        let trim = |text: &String| althar_kit::js::trim(text).to_owned();
        let token = trimmed(&pasted.token);
        let (user, key) = (
            pasted.user.as_ref().map(trim),
            pasted.key.as_ref().map(trimmed),
        );
        let connection_id = pasted.connection_id.as_deref();
        let Some(row) = self.again_of(connection_id).await? else {
            let hosted = self.connectors().of(pasted.product);
            let hosted = hosted.and_then(|one| one.info.hosted);
            let hosted = hosted.map(|hosted| hosted.web_url.to_owned());
            let new = New {
                product: pasted.product,
                web_url: pasted.web_url.or(hosted).unwrap_or_default(),
                auth: SignedInBy::Token,
                cli: None,
                secret: Kept::Token { token, user, key },
                same_as: None,
                still: None,
                wanted: None,
            };
            return self.save(new, by).await;
        };
        // Signing a connection in again: its address, and the email or key that went with its token, stay as they were.
        let (was_user, was_key) = match self.stored(&row).await {
            Ok(Kept::Token { user, key, .. }) => (user, key),
            _ => (None, None),
        };
        let product = row.known().ok_or_else(|| ConnectionError::NotConnected {
            product: row.product.clone(),
        })?;
        let new = New {
            product,
            web_url: row.web_url.clone(),
            auth: SignedInBy::Token,
            cli: None,
            secret: Kept::Token {
                token,
                user: user.or(was_user),
                key: key.or(was_key),
            },
            same_as: Some(row.same_as()),
            still: None,
            wanted: None,
        };
        self.save(new, by).await
    }

    /// Connects with gh's or glab's sign-in on this device, taking a copy of its token.
    pub async fn connect_cli(
        &self,
        from: TakenFrom,
        by: By,
    ) -> Result<ConnectionInfo, ConnectionError> {
        // Signing a connection in again: at its own instance, whatever address came with it.
        let again = self.again_of(from.connection_id.as_deref()).await?;
        let product = again.as_ref().and_then(Row::known).unwrap_or(from.product);
        let service = self.connectors().of(product).map(|one| one.info.service);
        let Some(tool) = service.and_then(super::guide::tool_of) else {
            return Err(ConnectionError::CliSignedOut {
                tool: CliTool::Gh,
                host: hostname_of(&from.web_url),
            });
        };
        // The address is checked before the tool is asked: its token goes nowhere else.
        let address = again
            .as_ref()
            .map_or(from.web_url, |row| row.web_url.clone());
        let Some(web_url) = self.cli_destination(product, &address).await? else {
            return Err(ConnectionError::CliElsewhere { tool, address });
        };
        let host = hostname_of(&web_url);
        let Some(token) = self.connectors().clis.token(tool, &host).await? else {
            return Err(ConnectionError::CliSignedOut { tool, host });
        };
        let new = New {
            same_as: again.as_ref().map(Row::same_as),
            ..New::of_cli(product, web_url, tool, token)
        };
        self.save(new, by).await
    }
}
