//! The usage read's contract (ADR-062), as `usageSources.test.ts` has it: against a home, a token, a keychain and a
//! provider that are all made up, by a clock moved by hand.

use std::path::Path;

use althar_kit::clock::SteppedClock;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::Semaphore;

use super::*;

const TOKEN: &str = "made-up-for-a-test";
const REFRESH: &str = "made-up-and-never-read";
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone)]
struct Reply {
    status: u16,
    retry_after: Option<&'static str>,
    body: Option<Value>,
    dead: bool,
}

impl Default for Reply {
    fn default() -> Self {
        let window = |used, reset, seconds| json!({ "used_percent": used, "reset_at": reset, "limit_window_seconds": seconds });
        let limits = json!({
            "primary_window": window(42, 1_760_540_400, 18_000),
            "secondary_window": window(10, 1_761_000_000, 604_800),
        });
        Self {
            status: 200,
            retry_after: None,
            body: Some(json!({ "rate_limit": limits })),
            dead: false,
        }
    }
}

impl Reply {
    fn status(status: u16) -> Self {
        Self {
            status,
            body: None,
            ..Self::default()
        }
    }

    fn waits(retry_after: &'static str) -> Self {
        Self {
            retry_after: Some(retry_after),
            ..Self::status(429)
        }
    }

    fn body(body: Value) -> Self {
        Self {
            body: Some(body),
            ..Self::default()
        }
    }

    fn dead() -> Self {
        Self {
            dead: true,
            ..Self::default()
        }
    }
}

struct Seen {
    url: String,
    headers: Vec<(String, String)>,
    token: String,
}

/// A provider, and a reader that asks it.
struct Asked {
    clock: SteppedClock,
    reader: UsageReader,
    reply: Arc<Mutex<Reply>>,
    seen: Arc<Mutex<Vec<Seen>>>,
    /// What an answer waits for.
    gate: Arc<Semaphore>,
    items: Arc<Mutex<Vec<String>>>,
}

impl Asked {
    fn new(reply: Reply) -> Self {
        Self::with(reply, None, |_| {})
    }

    /// With a keychain that has the usual item, and each endpoint changed.
    fn with(reply: Reply, item: Option<&'static str>, change: fn(&mut EndpointSource)) -> Self {
        let clock = SteppedClock::at(1_792_065_600_000);
        let background = Background::new(clock.shared());
        let reply = Arc::new(Mutex::new(reply));
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let gate = Arc::new(Semaphore::new(Semaphore::MAX_PERMITS));
        let items: Arc<Mutex<Vec<String>>> = Arc::default();
        let mut pairs = usage_pairs().to_vec();
        for source in pairs.iter_mut().flat_map(|pair| &mut pair.sources) {
            if let UsageSourceSpec::Endpoint(source) = source {
                change(source);
            }
        }
        let fetch: Fetch = {
            let (reply, seen, gate) = (Arc::clone(&reply), Arc::clone(&seen), Arc::clone(&gate));
            Arc::new(move |ask| {
                let gate = Arc::clone(&gate);
                locked(&seen).push(Seen {
                    url: ask.url.to_string(),
                    headers: ask.headers,
                    token: ask.token.told().to_owned(),
                });
                let reply = locked(&reply).clone();
                Box::pin(async move {
                    let _through = gate.acquire().await;
                    if reply.dead {
                        return Err(NoReply);
                    }
                    Ok(Answer {
                        status: reply.status,
                        retry_after: reply.retry_after.map(str::to_owned),
                        body: Box::pin(async move { reply.body }),
                    })
                })
            })
        };
        let keychain: KeychainRead = {
            let items = Arc::clone(&items);
            Arc::new(move |service| {
                let has = (service == "Claude Code-credentials").then_some(item);
                locked(&items).push(service);
                Box::pin(async move { has.flatten().map(Secret::new) })
            })
        };
        let policy = Policy {
            pairs,
            allowed: allowed_endpoints().to_vec(),
            fetch,
            keychain,
        };
        Self {
            reader: UsageReader::built(&background, policy),
            clock,
            reply,
            seen,
            gate,
            items,
        }
    }

    async fn codex(&self, home: &Path) -> Value {
        json!(self.reader.read("codex-chatgpt", &codex(home), false).await)
    }

    async fn codex_after_limit(&self, home: &Path) -> Value {
        json!(self.reader.read("codex-chatgpt", &codex(home), true).await)
    }

    fn says(&self, reply: Reply) {
        *locked(&self.reply) = reply;
    }

    fn calls(&self) -> usize {
        locked(&self.seen).len()
    }

    fn time_in(&self, wait: Duration) -> String {
        let at =
            self.clock.shared().now_millis() + i64::try_from(wait.as_millis()).expect("a wait");
        dates::iso(at).expect("a time")
    }
}

fn home_with(auth: &Value) -> TempDir {
    let home = tempfile::tempdir().expect("a home");
    std::fs::write(home.path().join("auth.json"), auth.to_string()).expect("a sign-in");
    home
}

fn home() -> TempDir {
    let tokens = json!({ "access_token": TOKEN, "refresh_token": REFRESH, "account_id": "acct-1" });
    home_with(&json!({ "tokens": tokens }))
}

fn account(agent: &str, provider: &str, home: &Path) -> UsageAccount {
    UsageAccount {
        agent: agent.to_owned(),
        provider: provider.to_owned(),
        home: home.to_string_lossy().into_owned(),
        named: true,
        agent_version: None,
    }
}

fn codex(home: &Path) -> UsageAccount {
    account("codex", "openai", home)
}

fn fresh(read: &Value) -> bool {
    read["kind"] == "usage" && read["stale"] == false
}

fn stale(read: &Value) -> bool {
    read["kind"] == "usage" && read["stale"] == true
}

#[tokio::test]
async fn asks_the_one_address_with_the_accounts_token_and_reads_its_windows() {
    let (asked, home) = (Asked::new(Reply::default()), home());
    let read = asked.codex(home.path()).await;
    let seen = locked(&asked.seen);
    let [one] = seen.as_slice() else {
        panic!("one call, not {}", seen.len());
    };
    assert_eq!(one.url, "https://chatgpt.com/backend-api/wham/usage");
    assert_eq!(one.token, TOKEN);
    let headers = [
        ("Accept", "application/json"),
        ("OpenAI-Beta", "codex-1"),
        ("originator", "Codex Desktop"),
        ("ChatGPT-Account-Id", "acct-1"),
        ("User-Agent", "codex-cli"),
    ];
    let sent: Vec<(&str, &str)> = one.headers.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(sent, headers);
    assert!(fresh(&read), "{read}");
    assert_eq!(read["usage"]["source"], "endpoint");
    assert_eq!(read["usage"]["windows"][0]["kind"], "five_hour");
    assert_eq!(read["usage"]["windows"][1]["kind"], "weekly");
}

#[tokio::test]
async fn asks_an_account_once_a_minute_and_goes_past_a_good_reading_after_a_limit() {
    let (asked, home) = (Asked::new(Reply::default()), home());
    assert!(fresh(&asked.codex(home.path()).await));
    asked.clock.advance(MINUTE - Duration::from_millis(1)).await;
    assert!(stale(&asked.codex(home.path()).await));
    assert_eq!(asked.calls(), 1);
    assert!(fresh(&asked.codex_after_limit(home.path()).await));
    assert_eq!(asked.calls(), 2);
    asked.clock.advance(MINUTE).await;
    assert!(fresh(&asked.codex(home.path()).await));
    // Another account is its own.
    assert!(fresh(&asked.codex(self::home().path()).await));
    assert_eq!(asked.calls(), 4);
    // The provider's own wait holds, whatever limit was reached.
    asked.says(Reply::waits("3600"));
    let waits = asked.codex_after_limit(home.path()).await;
    assert_eq!(waits["waiting"]["retryAfter"], "3600");
    assert!(stale(&asked.codex_after_limit(home.path()).await));
    assert_eq!(asked.calls(), 5);
}

#[tokio::test]
async fn a_failure_stays_said_with_the_last_windows_until_a_fresh_read() {
    let unreachable = |message| ("unreachable", message);
    let moved = || ("source_changed", said::UNKNOWN);
    for (reply, (fault, message)) in [
        (Reply::status(401), ("expired", "Sign-in expired.")),
        (Reply::status(403), ("expired", "Sign-in expired.")),
        (Reply::status(302), moved()),
        (Reply::body(json!({ "odd": true })), moved()),
        (Reply::status(200), moved()),
        (Reply::status(404), unreachable(said::PROVIDER_ERROR)),
        (Reply::status(500), unreachable(said::PROVIDER_ERROR)),
        (Reply::dead(), unreachable(said::NO_REPLY)),
    ] {
        let (asked, home) = (Asked::new(Reply::default()), home());
        let windows = asked.codex(home.path()).await["usage"].clone();
        asked.clock.advance(MINUTE).await;
        asked.says(reply);
        let failed = asked.codex(home.path()).await;
        let said = json!({ "kind": "fault", "fault": fault, "message": message, "last": windows });
        assert_eq!(failed, said);
        assert_eq!(asked.codex_after_limit(home.path()).await, said);
        assert_eq!(asked.calls(), 2);
        asked.clock.advance(MINUTE).await;
        asked.says(Reply::default());
        assert!(fresh(&asked.codex(home.path()).await));
    }
}

#[tokio::test]
async fn waits_as_long_as_it_is_asked_or_longer_each_time() {
    let (asked, home) = (Asked::new(Reply::default()), home());
    let first = asked.codex(home.path()).await;
    asked.clock.advance(MINUTE).await;
    asked.says(Reply::status(429));
    for minutes in [2, 4, 8, 15, 15] {
        let wait = MINUTE * minutes;
        let read = asked.codex(home.path()).await;
        assert_eq!(read["message"], said::RATE_LIMITED);
        assert_eq!(read["last"], first["usage"]);
        let until = asked.time_in(wait);
        assert_eq!(
            read["waiting"],
            json!({ "retryAfter": null, "until": until })
        );
        asked.clock.advance(wait - Duration::from_secs(1)).await;
        // Waiting, it isn't asked: the last windows, stamped with when they were, and nothing to log.
        let kept = asked.codex(home.path()).await;
        assert!(stale(&kept));
        assert_eq!(kept["usage"], first["usage"]);
        asked.clock.advance(Duration::from_secs(1)).await;
    }
    assert_eq!(asked.calls(), 6);
    let date = "Thu, 15 Oct 2026 14:00:00 GMT";
    for (header, seconds) in [("3600", 3600), ("1", 60), ("-5", 60), ("1e99", 24 * 3600)] {
        asked.says(Reply::waits(header));
        let read = asked.codex(home.path()).await;
        let wait = Duration::from_secs(seconds);
        assert_eq!(read["waiting"]["until"], asked.time_in(wait), "{header}");
        asked.clock.advance(wait).await;
    }
    let (asked, home) = (Asked::new(Reply::waits(date)), self::home());
    let read = asked.codex(home.path()).await;
    let waiting = json!({ "retryAfter": date, "until": "2026-10-15T14:00:00.000Z" });
    assert_eq!(read["waiting"], waiting);
    // With no windows yet, what it said, without the wait it already told of.
    let kept = asked.codex(home.path()).await;
    let said = json!({ "kind": "fault", "fault": "unreachable", "message": said::RATE_LIMITED });
    assert_eq!(kept, said);
}

#[tokio::test]
async fn readers_asking_together_are_one_call_that_outlasts_who_asked_first() {
    let (asked, home) = (Asked::new(Reply::default()), home());
    asked.gate.forget_permits(Semaphore::MAX_PERMITS);
    let first = asked.codex(home.path());
    let given_up = tokio::time::timeout(Duration::from_millis(50), first);
    given_up.await.expect_err("it waits for the provider");
    let together = futures_util::future::join_all((0..5).map(|_| asked.codex(home.path())));
    let answer = async {
        tokio::task::yield_now().await;
        asked.gate.add_permits(1);
    };
    let (reads, ()) = tokio::join!(together, answer);
    assert!(reads.iter().all(fresh), "{reads:?}");
    assert_eq!(asked.calls(), 1);
}

#[tokio::test]
async fn an_account_without_the_sign_in_has_no_plan_to_read() {
    let asked = Asked::new(Reply::default());
    let none = json!({ "kind": "none" });
    for auth in [
        json!({}),
        json!({ "tokens": {} }),
        json!({ "tokens": { "access_token": "" } }),
        json!({ "tokens": { "access_token": 5 } }),
    ] {
        let home = home_with(&auth);
        assert_eq!(asked.codex(home.path()).await, none);
        assert_eq!(asked.codex(home.path()).await, none);
    }
    let gone = home();
    std::fs::remove_file(gone.path().join("auth.json")).expect("no sign-in");
    assert_eq!(asked.codex(gone.path()).await, none);
    assert_eq!(asked.calls(), 0);
}

#[tokio::test]
async fn a_source_is_only_the_accounts_own_and_only_on_the_allowlist() {
    let (asked, home) = (Asked::new(Reply::default()), home());
    let home = home.path();
    for (source, account) in [
        ("claude-oauth", codex(home)),
        ("nope", codex(home)),
        ("codex-chatgpt", account("claude-code", "anthropic", home)),
        ("codex-chatgpt", account("codex", "other", home)),
    ] {
        let read = json!(asked.reader.read(source, &account, false).await);
        let detail = "This account has no such usage source.";
        let refused = json!({
            "kind": "fault", "fault": "no_source", "message": said::UNKNOWN, "detail": detail
        });
        assert_eq!(read, refused);
    }
    let elsewhere = |source: &mut EndpointSource| source.url = "https://evil.example/x".to_owned();
    let changed = Asked::with(Reply::default(), None, elsewhere);
    let read = changed.codex(home).await;
    assert_eq!(read["fault"], "no_source");
    let detail = read["detail"].as_str().expect("why");
    assert!(
        detail.starts_with("The usage source is not allowed: "),
        "{detail}"
    );
    assert_eq!(asked.calls() + changed.calls(), 0);
}

#[tokio::test]
async fn claudes_sign_in_is_its_keychain_item_for_the_home_else_its_file() {
    const ITEM: &str = r#"{"claudeAiOauth":{"accessToken":"made-up-in-the-keychain"}}"#;
    let body = json!({ "five_hour": { "utilization": 37 } });
    let asked = Asked::with(Reply::body(body), Some(ITEM), |_| {});
    let home = tempfile::tempdir().expect("a home");
    let file = json!({ "claudeAiOauth": { "accessToken": TOKEN } }).to_string();
    std::fs::write(home.path().join(".credentials.json"), file).expect("a sign-in");
    let mut usual = account("claude-code", "anthropic", home.path());
    usual.named = false;
    usual.agent_version = Some("2.1.5".to_owned());
    let read = json!(asked.reader.read("claude-oauth", &usual, false).await);
    assert!(fresh(&read), "{read}");
    {
        let seen = locked(&asked.seen);
        assert_eq!(seen[0].url, "https://api.anthropic.com/api/oauth/usage");
        assert_eq!(seen[0].token, "made-up-in-the-keychain");
        for (name, value) in [
            ("anthropic-beta", "oauth-2025-04-20"),
            ("User-Agent", "claude-code/2.1.5"),
        ] {
            assert!(
                seen[0]
                    .headers
                    .contains(&(name.to_owned(), value.to_owned()))
            );
        }
    }
    // An account in a folder of its own has the item named for the folder, never the usual one, then the file in it.
    locked(&asked.items).clear();
    asked.clock.advance(MINUTE * 5).await;
    let own = account("claude-code", "anthropic", home.path());
    asked.reader.read("claude-oauth", &own, false).await;
    let items = locked(&asked.items);
    assert!(
        items
            .iter()
            .all(|item| item.starts_with("Claude Code-credentials-"))
    );
    assert!(!items.is_empty());
    assert_eq!(locked(&asked.seen)[1].token, TOKEN);
}

#[tokio::test]
async fn the_token_is_in_nothing_that_comes_out_and_the_home_is_left_as_it_was() {
    let home = home();
    let file = home.path().join("auth.json");
    let kept = || {
        let changed = file.metadata().and_then(|file| file.modified());
        (
            std::fs::read(&file).expect("the file"),
            changed.expect("a time"),
        )
    };
    let before = kept();
    for reply in [
        Reply::default(),
        Reply::status(401),
        Reply::status(429),
        Reply::status(500),
        Reply::body(json!({ "odd": TOKEN })),
        Reply::dead(),
    ] {
        let asked = Asked::new(reply);
        let read = asked
            .reader
            .read("codex-chatgpt", &codex(home.path()), false)
            .await;
        for said in [json!(read).to_string(), format!("{read:?}")] {
            assert!(!said.contains(TOKEN) && !said.contains(REFRESH), "{said}");
        }
    }
    assert_eq!(kept(), before);
    let files = std::fs::read_dir(home.path()).expect("the home").count();
    assert_eq!(files, 1);
}
