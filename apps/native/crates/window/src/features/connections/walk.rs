//! Connecting a service, a step at a time (the renderer's `features/connections/useConnect.ts`; docs/architecture/06,
//! "Signing in"): the view model behind the card, which any place can host. It reads what connecting the service starts
//! from, offers the ways that can work here, and walks the one chosen: the service's own sign-in, opened in the browser
//! and waited on; gh's or glab's sign-in, copied; or a token made on a page opened filled in, noticed on the clipboard as
//! the window comes back or pasted, with the server's address first for a company's own. Then it asks the service what the
//! connection can do. The clipboard is read only while a step waits for a token, and only as the window comes back.
//!
//! What the renderer does as an effect of where the walk is (a lookup once an address rests, a sign-in started as its step
//! opens, a check asked) is done by [`Connect::settle`], after each change and as the screen draws. The host closes the
//! walk with [`Connect::close`], which stops what it left under way.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use althar_client::reads::{Watch, keys};
use althar_client::{Failed, Workspace, command_id, refusal_of};
use althar_contract::{
    AccessNeed, AccessReason, CancelSignInPayload, CheckConnectionPayload, ConnectCliPayload,
    ConnectGuide, ConnectTokenPayload, ConnectionCheck, ConnectionList, ConnectionSummary,
    FindServerPayload, FoundServer, FoundServerReason, GetConnectGuidePayload, GetSignInPayload,
    Lane, Product, ProductOption, ProductOptionTokenNeeds, Service, SignInStart, SignInState,
    StartSignInPayload, calls,
};
use althar_words::words;
use fancy_regex::Regex;

use super::ways::{StepKind, Way, WayKind, Ways, connections_in, products_of, token_way, ways_of};
use crate::host::Hosted;
use crate::model::{Scope, State, Task};

/// How often a sign-in under way, and a GitHub App waiting to be let in, are asked how they stand, in milliseconds.
const POLL: u64 = 1_500;
const INSTALL_POLL: u64 = 4_000;
/// How long the address typed rests before the server is asked about it.
const SETTLE: u64 = 600;

/// Where the walk is connecting: the product, its address, and where a token is made there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub product: Product,
    pub web_url: String,
    pub token_page: Option<String>,
}

/// A sign-in in the browser, under way: a code to type on a page, or a page to approve; or how it ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignIn {
    pub url: String,
    pub code: Option<String>,
    pub expires_at: Option<String>,
    pub ended: Option<String>,
    /// Where Althar's app is installed, where its absence is how the sign-in ended.
    pub install: Option<String>,
}

/// The connection made, and who it signs in as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub id: String,
    pub login: String,
}

/// What each step holds, and where the walk is. A way taken afresh starts it again.
#[derive(Clone, Default)]
struct Walk {
    /// A token's way to the instance a way without one (gh's sign-in, the browser's) connected, taken to put right what that
    /// sign-in can't do.
    detour: Option<Way>,
    at: usize,
    /// The address as typed; none until the person types, so a server a remote names fills it in.
    typed: Option<String>,
    found: Option<FoundServer>,
    finding: bool,
    key: String,
    key_error: Option<String>,
    token: String,
    saving: bool,
    token_error: Option<String>,
    email_error: Option<String>,
    clip: Option<String>,
    sign_in: Option<SignIn>,
    cli_busy: bool,
    cli_error: Option<String>,
    connection: Option<Made>,
    check: Option<ConnectionCheck>,
    check_error: Option<String>,
    refused: Option<String>,
}

#[derive(Default)]
struct Inner {
    guide: Option<Rc<ConnectGuide>>,
    guide_read: bool,
    chosen: Option<String>,
    /// The email a token goes with, as typed: kept from one way to another; none until the person types one, so the
    /// projects' own fills it in.
    email: Option<String>,
    walk: Walk,
    /// Each way taken, counted: an answer to anything asked on a way since left is dropped.
    taken_ways: u64,
    /// Each start of a sign-in, counted, and the one a sign-in was last started at.
    starts: u64,
    started_at: Option<u64>,
    /// The sign-in under way, by its flow.
    flow: Option<String>,
    /// The token last taken, so the clipboard doesn't offer it again.
    taken: Option<String>,
    /// Each check, counted, the round last asked, and whether its answer is still to come.
    rounds: u64,
    asked_round: Option<u64>,
    pending: bool,
    /// The address's lookup counted, whether the person pressed on before it answered, and the address it waits on.
    asked: u64,
    advance: bool,
    resting: Option<String>,
}

pub struct Connect {
    pub service: Service,
    again_id: Option<String>,
    server: bool,
    workspace: Rc<Workspace>,
    host: Hosted,
    scope: Scope,
    list: Watch<ConnectionList>,
    inner: State<Inner>,
    me: Weak<Connect>,
    on_close: Box<dyn Fn()>,
    looking: RefCell<Option<Task>>,
    polling: RefCell<Option<Task>>,
    installing: RefCell<Option<Task>>,
}

/// Everything the card draws, as it stands.
#[derive(Clone)]
pub struct Shown {
    pub service: Service,
    /// The connection being signed in again.
    pub again: Option<ConnectionSummary>,
    /// What the walk starts from; none while it is read, or where it couldn't be.
    pub guide: Option<Rc<ConnectGuide>>,
    /// The ways are still being found.
    pub reading: bool,
    pub ways: Vec<Way>,
    /// A company's own server, offered under the ways.
    pub server_way: Option<Way>,
    /// The way chosen, and its step; none on the ways.
    pub way: Option<(Way, StepKind)>,
    /// Where the step is in its way.
    pub at: usize,
    pub instance: Option<Instance>,
    /// The product being connected, as the runtime offers it.
    pub option: Option<ProductOption>,
    /// The server's address, as typed, and what answered there.
    pub typed: String,
    pub found: Option<FoundServer>,
    pub finding: bool,
    pub key: String,
    pub key_error: Option<String>,
    pub token: String,
    pub email: String,
    pub saving: bool,
    pub token_error: Option<String>,
    /// The email it goes with is missing.
    pub email_error: Option<String>,
    /// A token seen on the clipboard as the window came back.
    pub clip: Option<String>,
    pub sign_in: Option<SignIn>,
    pub cli_busy: bool,
    pub cli_error: Option<String>,
    pub connection: Option<Made>,
    pub check: Option<ConnectionCheck>,
    pub check_error: Option<String>,
    /// The service didn't take what was given, in its words.
    pub refused: Option<String>,
}

/// How a walk opens: on a service, a connection to sign in again, or straight to a company's own server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opens {
    pub service: Service,
    pub again: Option<String>,
    pub server: bool,
}

impl Connect {
    /// `on_close` is told as it ends, connected.
    pub fn new(
        workspace: Rc<Workspace>,
        host: Hosted,
        opens: Opens,
        scope: &Scope,
        on_close: impl Fn() + 'static,
    ) -> Rc<Connect> {
        let told = scope.clone();
        let list = workspace
            .reads()
            .watch(&keys::connections(), true, move || told.changed());
        let connect = Rc::new_cyclic(|me| Connect {
            service: opens.service,
            again_id: opens.again,
            server: opens.server,
            list,
            inner: State::new(
                Inner {
                    chosen: opens.server.then(|| "server".to_owned()),
                    ..Inner::default()
                },
                scope,
            ),
            workspace,
            host,
            scope: scope.clone(),
            me: me.clone(),
            on_close: Box::new(on_close),
            looking: RefCell::new(None),
            polling: RefCell::new(None),
            installing: RefCell::new(None),
        });
        // What connecting starts from, read as the walk opens. Without it, the ways that need nothing found still work.
        let reading =
            connect
                .workspace
                .calls()
                .call::<calls::GetConnectGuide>(GetConnectGuidePayload {
                    service: opens.service,
                    extra: Default::default(),
                });
        let me = connect.me.clone();
        scope.detach(async move {
            let read = reading.await.ok().map(Rc::new);
            if let Some(connect) = me.upgrade() {
                connect.change(|inner| {
                    inner.guide = read;
                    inner.guide_read = true;
                });
            }
        });
        connect
    }

    /// Changes where the walk is, and does what that calls for.
    fn change<R>(&self, change: impl FnOnce(&mut Inner) -> R) -> R {
        let made = self.inner.update(change);
        self.settle();
        made
    }

    fn walk(&self, change: impl FnOnce(&mut Walk)) {
        self.change(|inner| change(&mut inner.walk));
    }

    fn again(&self, list: Option<&ConnectionList>) -> Option<ConnectionSummary> {
        let id = self.again_id.as_ref()?;
        connections_in(list?).find(|one| one.id == *id).cloned()
    }

    pub fn shown(&self) -> Shown {
        let list = self.list.data();
        let list = list.as_deref();
        let again = self.again(list);
        self.inner.read(|inner| {
            let guide = inner.guide.as_deref();
            let Ways { ways, server } = list.map_or_else(Ways::default, |list| {
                ways_of(self.service, list, guide, again.as_ref())
            });
            let reading = !inner.guide_read || list.is_none();
            let walk = &inner.walk;
            let way = match (&walk.detour, inner.chosen.as_deref()) {
                (Some(detour), _) => Some(detour.clone()),
                // Jira's own server is a site like any other.
                (None, Some("server")) => server
                    .clone()
                    .or_else(|| ways.iter().find(|way| way.kind == WayKind::Site).cloned()),
                (None, Some(id)) => ways.iter().find(|way| way.id == id).cloned(),
                (None, None) if !reading && ways.len() == 1 => ways.first().cloned(),
                (None, None) => None,
            };
            let way = way.and_then(|way| {
                let step = *way.steps.get(walk.at)?;
                Some((way, step))
            });
            let instance = way.as_ref().and_then(|(way, _)| match &way.kind {
                WayKind::Server(_) | WayKind::Site => {
                    let answered = walk.found.as_ref()?;
                    Some(Instance {
                        product: answered.product?,
                        web_url: answered.web_url.clone(),
                        token_page: answered.token_page.clone(),
                    })
                }
                _ => {
                    let web_url = way.web_url.clone()?;
                    let page = guide.and_then(|guide| {
                        guide
                            .token_pages
                            .iter()
                            .find(|page| page.product == way.product && page.web_url == web_url)
                    });
                    Some(Instance {
                        product: way.product,
                        web_url,
                        token_page: page.map(|page| page.url.clone()),
                    })
                }
            });
            let product = instance
                .as_ref()
                .map(|instance| instance.product)
                .or(way.as_ref().map(|(way, _)| way.product));
            Shown {
                service: self.service,
                guide: inner.guide.clone(),
                reading,
                at: walk.at,
                option: list.and_then(|list| {
                    products_of(list)
                        .find(|one| Some(one.product) == product)
                        .cloned()
                }),
                // A server a remote names fills the address in, and is asked about as the step opens.
                typed: walk.typed.clone().unwrap_or_else(|| match &way {
                    Some((
                        Way {
                            kind: WayKind::Server(_),
                            web_url,
                            ..
                        },
                        _,
                    )) => web_url.clone().unwrap_or_default(),
                    _ => String::new(),
                }),
                found: walk.found.clone(),
                finding: walk.finding,
                key: walk.key.clone(),
                key_error: walk.key_error.clone(),
                token: walk.token.clone(),
                // The email a token goes with: as typed, else the projects' git's, once it is known.
                email: inner.email.clone().unwrap_or_else(|| {
                    guide
                        .and_then(|guide| guide.email.as_ref())
                        .map(|email| email.address.clone())
                        .unwrap_or_default()
                }),
                saving: walk.saving,
                token_error: walk.token_error.clone(),
                email_error: walk.email_error.clone(),
                clip: walk.clip.clone(),
                sign_in: walk.sign_in.clone(),
                cli_busy: walk.cli_busy,
                cli_error: walk.cli_error.clone(),
                connection: walk.connection.clone(),
                check: walk.check.clone(),
                check_error: walk.check_error.clone(),
                refused: walk.refused.clone(),
                again,
                ways,
                server_way: server,
                way,
                instance,
            }
        })
    }

    /// Does what where the walk is calls for, once: called after each change of its own, and as the screen draws, for what
    /// the list of connections brings.
    pub fn settle(&self) {
        let shown = self.shown();
        let step = shown.way.as_ref().map(|(_, step)| *step);
        self.rest(&shown, step);
        self.sign_in_as_needed(&shown, step);
        self.check_as_needed(&shown, step);
    }

    /* ---- where the walk is ---- */

    fn cancel_flow(&self) {
        self.polling.borrow_mut().take();
        let flow = {
            let mut flow = None;
            self.inner.update_if(|inner| {
                flow = inner.flow.take();
                false
            });
            flow
        };
        if let Some(flow_id) = flow {
            self.cancel(flow_id);
        }
    }

    fn cancel(&self, flow_id: String) {
        let cancelling = self
            .workspace
            .calls()
            .call::<calls::CancelSignIn>(CancelSignInPayload {
                command_id: command_id(),
                flow_id,
                ..Default::default()
            });
        self.scope.detach(async move {
            let _ = cancelling.await;
        });
    }

    /// Starts a way afresh, on `chosen`: nothing of another way carries over.
    fn start_over(&self, chosen: Option<Option<String>>, detour: Option<Way>, at: usize) {
        self.cancel_flow();
        self.change(|inner| {
            inner.taken_ways += 1;
            inner.starts += 1;
            inner.asked += 1;
            inner.advance = false;
            inner.resting = None;
            inner.rounds += 1;
            inner.walk = Walk {
                detour,
                at,
                ..Walk::default()
            };
            if let Some(chosen) = chosen {
                inner.chosen = chosen;
            }
        });
    }

    pub fn choose(&self, way: &str) {
        self.start_over(Some(Some(way.to_owned())), None, 0);
    }

    pub fn choose_server(&self) {
        self.choose("server");
    }

    /// Back to the ways.
    pub fn another_way(&self) {
        self.start_over(Some(None), None, 0);
    }

    fn go_to(&self, kind: StepKind) {
        let Some((way, _)) = self.shown().way else {
            return;
        };
        if let Some(at) = way.steps.iter().position(|step| *step == kind) {
            self.walk(|walk| walk.at = at);
        }
    }

    /// Runs what was asked, and does `then` with its answer.
    fn asking<A: 'static>(
        &self,
        asked: futures_lite::future::BoxedLocal<Result<A, Failed>>,
        then: impl FnOnce(&Connect, Result<A, Failed>) + 'static,
    ) {
        let me = self.me.clone();
        self.scope.detach(async move {
            let answer = asked.await;
            if let Some(connect) = me.upgrade() {
                then(&connect, answer);
            }
        });
    }

    /* ---- a server's address ---- */

    /// Asks about the address once it has rested.
    fn rest(&self, shown: &Shown, step: Option<StepKind>) {
        let typing = matches!(step, Some(StepKind::Server | StepKind::Site))
            && !shown.typed.trim().is_empty();
        let mut start = false;
        self.inner.update_if(|inner| {
            let resting = typing.then(|| shown.typed.clone());
            start = resting.is_some() && inner.resting != resting;
            inner.resting = resting;
            false
        });
        if !typing {
            self.looking.borrow_mut().take();
        } else if start {
            let (me, scope, typed) = (self.me.clone(), self.scope.clone(), shown.typed.clone());
            let waiting = self.scope.spawn(async move {
                scope.sleep(SETTLE).await;
                if let Some(connect) = me.upgrade() {
                    connect.find(&typed);
                }
            });
            *self.looking.borrow_mut() = Some(waiting);
        }
    }

    fn find(&self, typed: &str) {
        let ask = self.change(|inner| {
            inner.asked += 1;
            inner.walk.finding = true;
            inner.asked
        });
        let asked = self
            .workspace
            .calls()
            .call::<calls::FindServer>(FindServerPayload {
                service: self.service,
                web_url: typed.to_owned(),
                extra: Default::default(),
            });
        let typed = typed.to_owned();
        self.asking(asked, move |connect, answer| {
            if connect.inner.get().asked != ask {
                return;
            }
            connect.change(|inner| {
                inner.walk.finding = false;
                let advance = std::mem::take(&mut inner.advance);
                match answer {
                    Ok(found) => {
                        // Pressed on while it was asked: on, where it answered.
                        if advance && found.product.is_some() {
                            inner.walk.at += 1;
                        }
                        inner.walk.found = Some(found);
                    }
                    Err(failed) => {
                        inner.walk.found = Some(nothing_at(typed, FoundServerReason::Unreachable));
                        inner.walk.check_error = Some(failed.words());
                    }
                }
            });
        });
    }

    pub fn set_address(&self, typed: &str) {
        self.change(|inner| {
            inner.asked += 1;
            inner.advance = false;
            inner.walk.typed = Some(typed.to_owned());
            inner.walk.found = None;
            inner.walk.finding = false;
        });
    }

    pub fn confirm_address(&self) {
        let shown = self.shown();
        if shown
            .found
            .as_ref()
            .is_some_and(|found| found.product.is_some())
        {
            self.walk(|walk| walk.at += 1);
        } else if shown.typed.trim().is_empty() {
            self.walk(|walk| {
                walk.found = Some(nothing_at(String::new(), FoundServerReason::Invalid));
            });
        } else {
            // On as soon as the server answers: this lookup, or whichever replaces it.
            self.inner.update(|inner| inner.advance = true);
            self.find(&shown.typed);
        }
    }

    /* ---- Trello's key ---- */

    pub fn set_key(&self, key: &str) {
        self.walk(|walk| {
            key.clone_into(&mut walk.key);
            walk.key_error = None;
        });
    }

    pub fn confirm_key(&self) {
        let shown = self.shown();
        let key = shown.key.trim();
        let wrong = if key.is_empty() {
            Some(words().app.connections.walk.empty_key.to_owned())
        } else {
            shown
                .option
                .iter()
                .flat_map(|option| &option.key_checks)
                .find(|rule| {
                    Regex::new(&rule.pattern).is_ok_and(|rule| rule.is_match(key).unwrap_or(false))
                })
                .map(|rule| rule.says.clone())
        };
        self.walk(|walk| match wrong {
            Some(wrong) => walk.key_error = Some(wrong),
            None => walk.at += 1,
        });
    }

    /* ---- the token ---- */

    pub fn set_token(&self, token: &str) {
        self.walk(|walk| {
            token.clone_into(&mut walk.token);
            walk.token_error = None;
        });
    }

    pub fn set_email(&self, email: &str) {
        self.change(|inner| {
            inner.email = Some(email.to_owned());
            inner.walk.email_error = None;
        });
    }

    pub fn submit_token(&self) {
        let token = self.inner.get().walk.token.clone();
        self.send(&token);
    }

    /// Takes the token seen on the clipboard.
    pub fn take_clip(&self) {
        let clip = self.inner.get().walk.clip.clone();
        if let Some(clip) = clip {
            self.send(&clip);
        }
    }

    fn send(&self, given: &str) {
        let shown = self.shown();
        let token = given.trim().to_owned();
        let Some(instance) = shown.instance else {
            return;
        };
        let t = &words().app.connections.walk;
        let needs = shown.option.as_ref().and_then(|one| one.token_needs);
        let wants_email = needs == Some(ProductOptionTokenNeeds::Email) && shown.again.is_none();
        if token.is_empty() {
            return self.walk(|walk| walk.token_error = Some(t.empty_token.to_owned()));
        }
        let email = shown.email.trim().to_owned();
        if wants_email && email.is_empty() {
            return self.walk(|walk| walk.email_error = Some(t.empty_email.to_owned()));
        }
        self.walk(|walk| {
            walk.saving = true;
            walk.token_error = None;
            walk.email_error = None;
            walk.refused = None;
        });
        let key = shown.key.trim().to_owned();
        let asked = self
            .workspace
            .calls()
            .call::<calls::ConnectToken>(ConnectTokenPayload {
                command_id: command_id(),
                product: instance.product,
                token: token.clone(),
                web_url: shown.again.is_none().then_some(instance.web_url),
                connection_id: shown.again.map(|again| again.id),
                user: wants_email.then_some(email),
                key: (needs == Some(ProductOptionTokenNeeds::Key) && !key.is_empty())
                    .then_some(key),
                extra: Default::default(),
            });
        let mine = self.inner.get().taken_ways;
        self.asking(asked, move |connect, answer| {
            if connect.inner.get().taken_ways != mine {
                return;
            }
            match answer {
                Ok(made) => {
                    connect.inner.update(|inner| {
                        inner.taken = Some(token);
                        inner.walk.clip = None;
                        inner.walk.token.clear();
                        inner.walk.saving = false;
                    });
                    connect.made(&made);
                }
                // A token the service didn't take is said on the check, where its account would be; the field is empty for
                // the next.
                Err(failed) if unauthorized(&failed) => {
                    connect.inner.update(|inner| {
                        inner.walk.token.clear();
                        inner.walk.saving = false;
                        inner.walk.refused = Some(failed.words());
                        inner.walk.check = None;
                    });
                    connect.go_to(StepKind::Check);
                }
                Err(failed) => connect.walk(|walk| {
                    walk.saving = false;
                    walk.token_error = Some(failed.words());
                }),
            }
        });
    }

    /// Connected: what the connection can do is asked next.
    fn made(&self, made: &ConnectionSummary) {
        self.inner.update(|inner| {
            inner.rounds += 1;
            inner.walk.connection = Some(Made {
                id: made.id.clone(),
                login: made.account.login.clone(),
            });
            inner.walk.check = None;
            inner.walk.check_error = None;
        });
        self.go_to(StepKind::Check);
    }

    /// The window came back to the front: while a step waits for a token, the clipboard is read for one that looks like the
    /// service's.
    pub fn came_forward(&self) {
        let shown = self.shown();
        let prefixes = shown
            .option
            .map(|option| option.token_prefixes)
            .unwrap_or_default();
        let step = shown.way.map(|(_, step)| step);
        if !matches!(
            step,
            Some(StepKind::Make | StepKind::Allow | StepKind::Paste)
        ) || prefixes.is_empty()
        {
            return;
        }
        // The app is held while its window hears it is in front, and the clipboard is the app's to read: read once it lets go.
        let me = self.me.clone();
        self.scope.detach(async move {
            if let Some(me) = me.upgrade() {
                me.read_clipboard(prefixes);
            }
        });
    }

    /// Takes a token copied while the step waits for one.
    fn read_clipboard(&self, prefixes: Vec<String>) {
        let step = self.shown().way.map(|(_, step)| step);
        if !matches!(
            step,
            Some(StepKind::Make | StepKind::Allow | StepKind::Paste)
        ) {
            return;
        }
        let Some(seen) = self.host.clipboard_token() else {
            return;
        };
        if self.inner.get().taken.as_ref() == Some(&seen)
            || !prefixes.iter().any(|prefix| seen.starts_with(prefix))
        {
            return;
        }
        self.walk(|walk| walk.clip = Some(seen));
        if step != Some(StepKind::Paste) {
            self.go_to(StepKind::Paste);
        }
    }

    /// The paste step: this way's own; or, from a way without one (gh's sign-in, the browser's), a token's way to the same
    /// instance, which signs in in its place. A connection being signed in again stays the one.
    pub fn paste_myself(&self) {
        let shown = self.shown();
        let Some((way, _)) = shown.way else { return };
        if way.steps.contains(&StepKind::Paste) {
            return self.go_to(StepKind::Paste);
        }
        let (Some(instance), Some(list)) = (shown.instance, self.list.data()) else {
            return;
        };
        let products: Vec<_> = products_of(&list).collect();
        let next = token_way(instance.product, &instance.web_url, &products);
        let at = next
            .steps
            .iter()
            .position(|step| *step == StepKind::Paste)
            .unwrap_or(0);
        self.start_over(None, Some(next), at);
    }

    /// Opens a page in the person's browser.
    pub fn open(&self, url: &str) {
        self.host.open_page(url);
    }

    /// Opens a page that makes a token, and waits on the paste step for it.
    pub fn open_and_paste(&self, url: &str) {
        self.host.open_page(url);
        self.inner.update(|inner| {
            inner.walk.refused = None;
            inner.walk.check = None;
            inner.walk.connection = None;
        });
        self.paste_myself();
    }

    /* ---- gh's or glab's sign-in ---- */

    pub fn take_cli(&self) {
        let shown = self.shown();
        let Some((
            Way {
                kind: WayKind::Cli(cli),
                ..
            },
            _,
        )) = shown.way
        else {
            return;
        };
        self.walk(|walk| {
            walk.cli_busy = true;
            walk.cli_error = None;
        });
        let asked = self
            .workspace
            .calls()
            .call::<calls::ConnectCli>(ConnectCliPayload {
                command_id: command_id(),
                connection_id: shown.again.map(|again| again.id),
                product: cli.product,
                web_url: cli.web_url,
                extra: Default::default(),
            });
        let mine = self.inner.get().taken_ways;
        self.asking(asked, move |connect, answer| {
            if connect.inner.get().taken_ways != mine {
                return;
            }
            connect.inner.update(|inner| inner.walk.cli_busy = false);
            match answer {
                Ok(made) => connect.made(&made),
                Err(failed) => connect.walk(|walk| walk.cli_error = Some(failed.words())),
            }
        });
    }

    /* ---- the service's own sign-in, in the browser ---- */

    fn sign_in_as_needed(&self, shown: &Shown, step: Option<StepKind>) {
        if !matches!(step, Some(StepKind::Code | StepKind::Approve)) {
            // One left by stepping away is cancelled; so is one still starting.
            let left = self
                .inner
                .read(|inner| inner.flow.is_some() || inner.started_at == Some(inner.starts));
            if left {
                self.inner.update_if(|inner| {
                    inner.starts += 1;
                    false
                });
                self.cancel_flow();
            }
            return;
        }
        let Some((way, _)) = &shown.way else { return };
        let Some(web_url) = way.web_url.clone() else {
            return;
        };
        let mut start = None;
        self.inner.update_if(|inner| {
            if inner.walk.sign_in.is_none()
                && inner.flow.is_none()
                && inner.started_at != Some(inner.starts)
            {
                inner.started_at = Some(inner.starts);
                start = Some(inner.starts);
            }
            false
        });
        let Some(start) = start else { return };
        let asked = self
            .workspace
            .calls()
            .call::<calls::StartSignIn>(StartSignInPayload {
                command_id: command_id(),
                connection_id: shown.again.as_ref().map(|again| again.id.clone()),
                product: way.product,
                web_url: Some(web_url),
                extra: Default::default(),
            });
        self.asking(asked, move |connect, answer| {
            let still = connect.inner.get().starts == start;
            let (flow_id, sign_in) = match answer {
                Ok(SignInStart::Device(started)) => (
                    started.flow_id,
                    SignIn {
                        url: started.verification_uri,
                        code: Some(started.user_code),
                        expires_at: Some(started.expires_at),
                        ..SignIn::default()
                    },
                ),
                Ok(SignInStart::Browser(started)) => (
                    started.flow_id,
                    SignIn {
                        url: started.url,
                        ..SignIn::default()
                    },
                ),
                Err(failed) => {
                    if still {
                        connect.walk(|walk| {
                            walk.sign_in = Some(SignIn {
                                ended: Some(failed.words()),
                                ..SignIn::default()
                            });
                        });
                    }
                    return;
                }
            };
            // An answer to a start since stepped away from is cancelled, not shown.
            if !still {
                return connect.cancel(flow_id);
            }
            connect.host.open_page(&sign_in.url);
            connect.change(|inner| {
                inner.flow = Some(flow_id.clone());
                inner.walk.sign_in = Some(sign_in);
            });
            connect.poll(flow_id);
        });
    }

    /// A sign-in is asked how it stands until it ends.
    fn poll(&self, flow_id: String) {
        let (me, scope) = (self.me.clone(), self.scope.clone());
        let asking = self.scope.spawn(async move {
            loop {
                scope.sleep(POLL).await;
                let Some(connect) = me.upgrade() else { return };
                let asked = connect.workspace.calls().call_in::<calls::GetSignIn>(
                    GetSignInPayload {
                        flow_id: flow_id.clone(),
                        ..Default::default()
                    },
                    Lane::Immediate,
                );
                drop(connect);
                let answer = asked.await;
                let Some(connect) = me.upgrade() else { return };
                if connect.inner.get().flow.as_ref() != Some(&flow_id) {
                    return;
                }
                let (said, install) = match answer {
                    Ok(SignInState::Waiting(_)) => continue,
                    Ok(SignInState::Done(done)) => {
                        connect.change(|inner| {
                            inner.flow = None;
                            inner.rounds += 1;
                            inner.walk.connection = Some(Made {
                                id: done.connection_id,
                                login: String::new(),
                            });
                            inner.walk.check = None;
                            inner.walk.check_error = None;
                            inner.walk.at += 1;
                        });
                        return;
                    }
                    Ok(SignInState::Ended(ended)) => (ended.message, ended.install),
                    Err(failed) => (failed.words(), None),
                };
                connect.change(|inner| {
                    inner.flow = None;
                    if let Some(sign_in) = &mut inner.walk.sign_in {
                        sign_in.ended = Some(said);
                        sign_in.install = install;
                    }
                });
                return;
            }
        });
        *self.polling.borrow_mut() = Some(asking);
    }

    pub fn retry_sign_in(&self) {
        self.change(|inner| {
            inner.starts += 1;
            inner.walk.sign_in = None;
        });
    }

    /* ---- what it can do ---- */

    fn check_as_needed(&self, shown: &Shown, step: Option<StepKind>) {
        let installing = step == Some(StepKind::Install);
        let connection = shown
            .connection
            .as_ref()
            .filter(|_| installing || step == Some(StepKind::Check));
        // Waiting for GitHub's app to be let in: asked again, a little apart, until it is.
        if !installing || connection.is_none() {
            self.installing.borrow_mut().take();
        } else if self.installing.borrow().is_none() {
            let (me, scope) = (self.me.clone(), self.scope.clone());
            let asking = self.scope.spawn(async move {
                loop {
                    scope.sleep(INSTALL_POLL).await;
                    let Some(connect) = me.upgrade() else { return };
                    let made = connect
                        .inner
                        .read(|inner| (!inner.pending).then(|| inner.walk.connection.clone()));
                    if let Some(Some(made)) = made {
                        connect.ask(made.id, true);
                    }
                }
            });
            *self.installing.borrow_mut() = Some(asking);
        }
        // Asked as the check opens with a connection, and again when the person asks: until the service answers.
        let Some(connection) = connection else { return };
        if shown.check.is_none() && shown.check_error.is_none() && shown.refused.is_none() {
            let asked = self
                .inner
                .read(|inner| inner.asked_round == Some(inner.rounds));
            if !asked {
                self.ask(connection.id.clone(), installing);
            }
        }
    }

    fn ask(&self, connection_id: String, installing: bool) {
        let mut mine = 0;
        self.inner.update_if(|inner| {
            mine = inner.rounds;
            inner.asked_round = Some(mine);
            inner.pending = true;
            false
        });
        let asked = self
            .workspace
            .calls()
            .call::<calls::CheckConnection>(CheckConnectionPayload {
                connection_id,
                ..Default::default()
            });
        self.asking(asked, move |connect, answer| {
            if connect.inner.get().rounds != mine {
                return;
            }
            let check = match answer {
                Ok(check) => check,
                Err(failed) => {
                    connect.change(|inner| {
                        inner.pending = false;
                        inner.walk.check_error = Some(failed.words());
                    });
                    return;
                }
            };
            let line = |need: AccessNeed| check.lines.iter().find(|line| line.need == need);
            let account = line(AccessNeed::Account).and_then(|line| line.fact.clone());
            let kept_out = line(AccessNeed::Reach)
                .is_some_and(|line| matches!(line.reason, Some(AccessReason::NotInstalled(_))));
            connect.inner.update(|inner| {
                inner.pending = false;
                if let (Some(made), Some(account)) = (&mut inner.walk.connection, account) {
                    made.login = account;
                }
                inner.walk.check = Some(check);
            });
            // GitHub's app, not let in to the projects' owner yet: that is the next thing to do.
            if kept_out {
                connect.go_to(StepKind::Install);
            } else if installing {
                connect.go_to(StepKind::Check);
            }
        });
        // The list has the new connection.
        self.workspace
            .reads()
            .refetch(&keys::connections().key, Lane::Immediate);
    }

    pub fn check_again(&self) {
        self.change(|inner| {
            inner.rounds += 1;
            inner.walk.check = None;
            inner.walk.check_error = None;
        });
    }

    /* ---- stepping back, and the end ---- */

    /// A step back; false at the start, where the host goes back itself.
    pub fn back(&self) -> bool {
        let shown = self.shown();
        let Some((way, step)) = shown.way else {
            return false;
        };
        let previous = shown.at.checked_sub(1).map(|at| way.steps[at]);
        // A sign-in that finished, or gh's taken, isn't done twice: back from after it is back to the start.
        let start_over = matches!(
            previous,
            None | Some(StepKind::Code | StepKind::Approve | StepKind::Install | StepKind::Cli)
        );
        if !start_over {
            self.change(|inner| {
                if step == StepKind::Check {
                    // Whatever the service is still saying of this check is for a token being replaced.
                    inner.rounds += 1;
                    inner.pending = false;
                    inner.walk.check = None;
                    inner.walk.refused = None;
                    inner.walk.check_error = None;
                }
                inner.walk.at -= 1;
            });
            return true;
        }
        let (detour, chosen) = self
            .inner
            .read(|inner| (inner.walk.detour.is_some(), inner.chosen.clone()));
        // Back from a token's way taken in place of another's sign-in is that way again, from its start.
        if detour {
            self.start_over(None, None, 0);
            return true;
        }
        let choosing =
            chosen.is_some_and(|chosen| shown.ways.len() > 1 || chosen == "server") && !self.server;
        if choosing {
            self.another_way();
        }
        choosing
    }

    pub fn done(&self) {
        self.workspace
            .reads()
            .refetch(&keys::connections().key, Lane::Immediate);
        (self.on_close)();
    }

    /// The walk goes: what it left under way is stopped, and what is still to answer is dropped.
    pub fn close(&self) {
        self.inner.update_if(|inner| {
            inner.taken_ways += 1;
            inner.starts += 1;
            inner.asked += 1;
            inner.rounds += 1;
            false
        });
        self.cancel_flow();
        self.looking.borrow_mut().take();
        self.installing.borrow_mut().take();
    }
}

fn nothing_at(web_url: String, reason: FoundServerReason) -> FoundServer {
    FoundServer {
        product: None,
        reason: Some(reason),
        token_page: None,
        web_url,
        ..Default::default()
    }
}

/// The service didn't take the token (`refusedAs(failure, 'ConnectorFailed', 'unauthorized')`).
fn unauthorized(failed: &Failed) -> bool {
    refusal_of(failed.error())
        .is_some_and(|refused| refused.is("ConnectorFailed", &["unauthorized"]))
}
