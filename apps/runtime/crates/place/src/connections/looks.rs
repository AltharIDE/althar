//! A second look at a sign-in a service refused: its token read afresh from the keychain, and the service asked who it signs
//! in as. Refused again, or gone from the keychain, the token is no good, and a tool's sign-in takes over where the token was
//! its copy; otherwise the connection needs its person to sign in again. What keeps Althar from telling, its keychain, the
//! service or the tool not answering, leaves the connection as it is; so does its person signing it in again, or removing
//! it, while Althar looked.

use std::time::Duration;

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::products::product_info;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_store::ActError;
use tokio::sync::watch;

use super::offered::CliTool;
use super::rows::{CopyOf, Row, State};
use super::saving::New;
use super::{By, ConnectionError, Connections, held, hostname_of};

/// How long after gh or glab says it has no sign-in it is asked once more.
const CLI_AGAIN: Duration = Duration::from_secs(1);

/// What a second look at a refused sign-in found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// It works: a tool's sign-in taking over, where the token was a copy of it, or the connection signed in again
    /// meanwhile.
    Works,
    /// It is no good, and the connection is out.
    Out,
    /// Althar couldn't tell.
    Unsure,
}

/// The last look at a connection's sign-in: how many there have been, and what it found, once it has.
pub(super) struct Looked {
    n: u64,
    found: watch::Receiver<Option<Look>>,
}

/// What gh or glab had for a connection whose copy of its sign-in stopped working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CliSaid {
    Taken,
    SignedOut,
    SameToken,
    OtherAccount,
    Refused,
    Moved,
    Unsure,
}

impl CliSaid {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Taken => "taken",
            Self::SignedOut => "signed_out",
            Self::SameToken => "same_token",
            Self::OtherAccount => "other_account",
            Self::Refused => "refused",
            Self::Moved => "moved",
            Self::Unsure => "unsure",
        }
    }
}

/// What a refusal said, for the record: the service's words and status, never a token.
fn said_of(failure: &ConnectorFailed) -> Json {
    fields! {
        "reason" => failure.reason.as_str(),
        "status" => failure.status.map(i64::from),
        "message" => failure.message.clone(),
    }
}

impl Connections {
    /// How many looks at a connection's sign-in have begun: a call notes it as it is made.
    pub(super) fn looks_begun(&self, connection_id: &str) -> u64 {
        held(&self.0.looks)
            .get(connection_id)
            .map_or(0, |last| last.n)
    }

    /// A service refused a connection's sign-in, on a call made after `seen` looks had begun: what one look finds. A refusal
    /// while a look is under way, or of a call made before the last look began, takes that look's answer, so calls refused
    /// together are looked at once. Looks are counted rather than timed, as a call and a look can begin in the same
    /// millisecond. The look runs on its own, so a call given up on doesn't cut it short for the others.
    pub(super) async fn confirm(
        &self,
        connection_id: &str,
        refused: &ConnectorFailed,
        seen: u64,
    ) -> Look {
        let mut finding = {
            let mut looks = held(&self.0.looks);
            let last = looks.get(connection_id);
            let under_way = |last: &&Looked| last.n > seen || last.found.borrow().is_none();
            match last.filter(under_way) {
                Some(last) => last.found.clone(),
                None => {
                    let n = last.map_or(0, |last| last.n) + 1;
                    let (found, finding) = watch::channel(None);
                    let looked = Looked {
                        n,
                        found: finding.clone(),
                    };
                    looks.insert(connection_id.to_owned(), looked);
                    self.begin_look(connection_id, refused, found);
                    finding
                }
            }
        };
        // Cut short as the runtime stops, it found nothing either way.
        let found = finding.wait_for(Option::is_some).await;
        found.ok().and_then(|found| *found).unwrap_or(Look::Unsure)
    }

    fn begin_look(
        &self,
        connection_id: &str,
        refused: &ConnectorFailed,
        found: watch::Sender<Option<Look>>,
    ) {
        let (this, id, refused) = (self.clone(), connection_id.to_owned(), refused.clone());
        let look = async move {
            let looked = this.look(&id, &refused).await.unwrap_or_else(|error| {
                tracing::warn!(connection_id = id, %error, "Althar couldn’t look again at a refused sign-in");
                Look::Unsure
            });
            found.send_replace(Some(looked));
        };
        let parts = &self.0.parts;
        parts
            .background
            .fork("Connections.look", &parts.scope, look);
    }

    async fn look(
        &self,
        connection_id: &str,
        refused: &ConnectorFailed,
    ) -> Result<Look, ConnectionError> {
        let row = self.row(connection_id).await?;
        let name = row.name(self.connectors());
        if row.state != State::Ready {
            return Ok(Look::Out);
        }
        let again = match self.asked_again(&row).await {
            Ok(()) => {
                tracing::info!(connection_id, refused = %refused, "{name} refused Althar’s sign-in once, and took it on a second look");
                return Ok(Look::Works);
            }
            Err(error) => error.refused_for(&row),
        };
        let Some(again) = again.unauthorized() else {
            tracing::warn!(connection_id, refused = %refused, %again, "Althar couldn’t tell whether {name} still takes its sign-in");
            return Ok(Look::Unsure);
        };
        let cli = self.take_cli(&row).await;
        Ok(match cli.map(|(_, said)| said) {
            Some(CliSaid::Taken | CliSaid::Moved) => Look::Works,
            Some(CliSaid::Unsure) => Look::Unsure,
            _ if self.signed_out(&row, refused, again, cli).await? => Look::Out,
            _ => Look::Works,
        })
    }

    /// Asks the service who the connection's token signs in as, as the keychain has it now.
    async fn asked_again(&self, row: &Row) -> Result<(), ConnectionError> {
        let credential = self.current(&row.id).await?.credential;
        let not_connected = || ConnectionError::NotConnected {
            product: row.product.clone(),
        };
        let product = row.known().ok_or_else(not_connected)?;
        let at = (row.api_url.as_str(), row.web_url.as_str());
        let account = self.account_with(product, at, credential).await;
        account.ok_or_else(not_connected)??;
        Ok(())
    }

    /// The tool whose sign-in a connection's token is a copy of. A GitHub connection made with gh before Althar noted where
    /// its token came from is known by the token, an OAuth app's, which no other way in gives it; one noted as signed in
    /// otherwise, a pasted token among them, never is.
    fn copied_from(row: &Row, token: Option<&althar_web::Secret>) -> Option<CliTool> {
        match row.cli {
            CopyOf::Tool(tool) => Some(tool),
            CopyOf::Nothing => None,
            CopyOf::Unnoted => {
                // The tokens only its command line makes, where they say so: gh's, of its OAuth app.
                let cli = product_info(&row.product)?.hosting?.cli?;
                let own = token?.told().starts_with(cli.tokens?);
                own.then(|| CliTool::from_text(cli.tool)).flatten()
            }
        }
    }

    /// A connection made with gh's or glab's sign-in takes the tool's again, its own copy having stopped working: the tool
    /// may have replaced its token since, signed in again or refreshed, or the service may have let an older one go. Asked
    /// for only where the tool's sign-in may go, and taken only for the connection's own account, and only while the
    /// connection is as Althar read it. A ready one takes only a token other than the one just refused; one already needing
    /// its person takes even the same, where it works, as one signed out by a refusal the service no longer makes. None for a
    /// connection signed in otherwise.
    pub(super) async fn take_cli(&self, row: &Row) -> Option<(CliTool, CliSaid)> {
        let kept = self.stored(row).await.ok();
        let token = kept.as_ref().and_then(|kept| kept.token());
        let tool = Self::copied_from(row, token)?;
        let said = self.taken_again(row, tool, token).await;
        let said = said.unwrap_or_else(|error| match &error {
            ConnectionError::MovedOn => CliSaid::Moved,
            ConnectionError::OtherAccount(_) => CliSaid::OtherAccount,
            error if error.unauthorized().is_some() => CliSaid::Refused,
            error => {
                tracing::warn!(connection_id = row.id, %error, "Althar couldn’t take {tool}’s sign-in again");
                CliSaid::Unsure
            }
        });
        Some((tool, said))
    }

    async fn taken_again(
        &self,
        row: &Row,
        tool: CliTool,
        kept: Option<&althar_web::Secret>,
    ) -> Result<CliSaid, ConnectionError> {
        let Some(product) = row.known() else {
            return Ok(CliSaid::SignedOut);
        };
        let Some(web_url) = self.cli_destination(product, &row.web_url).await? else {
            return Ok(CliSaid::SignedOut);
        };
        let clis = &self.connectors().clis;
        let host = hostname_of(&web_url);
        let mut token = clis.token(tool, &host).await?;
        if token.is_none() {
            // gh says it has no sign-in when it couldn't read its own keychain in time, as on a busy machine: it is asked
            // once more, a moment later.
            self.clock().sleep(CLI_AGAIN).await;
            token = clis.token(tool, &host).await?;
        }
        let Some(token) = token else {
            return Ok(CliSaid::SignedOut);
        };
        if row.state == State::Ready && kept == Some(&token) {
            return Ok(CliSaid::SameToken);
        }
        let taking = New {
            same_as: Some(row.same_as()),
            still: Some(row.clone()),
            wanted: None,
            ..New::of_cli(product, web_url, tool, token)
        };
        let by = By {
            actor_id: self.0.parts.instance.system_id.clone(),
            cause: None,
        };
        self.save(taking, by).await?;
        tracing::info!(
            "Took {tool}’s sign-in again for {} at {}",
            row.account_login,
            row.web_url
        );
        Ok(CliSaid::Taken)
    }

    /// A connection's sign-in is no good: it needs its person to sign in again. Its fact says why: the call that was refused,
    /// the second look that bore it out, and what gh or glab had, where the token was theirs. Only as Althar found it: one
    /// signed in again or removed meanwhile is left as it is now. Whether it was moved.
    async fn signed_out(
        &self,
        row: &Row,
        refused: &ConnectorFailed,
        again: &ConnectorFailed,
        cli: Option<(CliTool, CliSaid)>,
    ) -> Result<bool, ConnectionError> {
        let why = fields! {
            "refused" => said_of(refused),
            "again" => said_of(again),
            "cli" => cli.map(|(tool, said)| fields! { "tool" => tool.as_str(), "said" => said.as_str() }),
        };
        let (found, system_id) = (row.clone(), self.0.parts.instance.system_id.clone());
        let moved = self.0.parts.ledger.write(None, move |writing| {
            if writing.read(|connection| Ok::<_, ActError>(found.moved_on(connection)?))? {
                return Ok(false);
            }
            let kind = "connection.reauth_required";
            found.move_to(writing, State::ReauthRequired, kind, &system_id, why)?;
            Ok::<_, ActError>(true)
        });
        if !moved.await? {
            return Ok(false);
        }
        self.forget(&row.id);
        tracing::warn!(
            connection_id = row.id,
            %refused,
            %again,
            cli = cli.map(|(tool, said)| format!("{tool}: {}", said.as_str())),
            "{} needs signing in again",
            row.name(self.connectors())
        );
        Ok(true)
    }
}
