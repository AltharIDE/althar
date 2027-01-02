//! Signing accounts in inside Althar, with programs made up here in the agents' place (packages/runtime/tests/agents/
//! accounts/accountSignIns.test.ts, accountSignInsTwo.test.ts and signInHere.test.ts).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::registry::SignInWay;
use althar_agents::sign_in::OpenPage;
use althar_rt_place::agents::accounts::Accounts;
use althar_rt_place::agents::accounts::signing_in::{AccountSignIns, Changed, Stands};
use althar_rt_store::ReadError;
use serde_json::json;

use crate::accounts::copilot;
use crate::support::Ground;

const PAGE: &str = "https://auth.example/oauth?x=1";

/// Codex's app-server, whose sign-in is over once `go` is beside it.
const CODEX: &str = r#"#!/bin/sh
while read -r said; do
  case "$said" in
    *'"initialize"'*) echo '{"id":1,"result":{}}' ;;
    *login/start*'"chatgpt"'*) echo '{"id":2,"result":{"loginId":"made-up","authUrl":"https://auth.example/oauth?x=1"}}'
      (while [ ! -e "$HOME/go" ]; do sleep 0.02; done
      echo '{"method":"account/login/completed","params":{"loginId":"made-up","success":true}}') & ;;
    *login/start*) echo '{"id":2,"result":{"loginId":"made-up","userCode":"MADE-UP","verificationUrl":"https://auth.example/device"}}' ;;
    *account/read*) echo '{"id":3,"result":{"account":{"email":"dana@northwind.io","planType":"team"}}}' ;;
  esac
done
"#;

/// Claude Code's login: a page, a code it refuses, and then no more.
const CLAUDE: &str = r#"#!/bin/sh
echo $$ > "$HOME/pid"
echo "If the browser didn't open, visit: https://auth.example/oauth?x=1"
while read -r said; do
  case "$said" in
    wrong) echo 'Invalid code. Try again.' >&2 ;;
    *) echo 'Login was not completed.' >&2; exit 1 ;;
  esac
done
"#;

struct Signing {
    ground: Ground,
    accounts: Accounts,
    signing: AccountSignIns,
    opened: Arc<Mutex<Vec<String>>>,
    changed: Arc<Mutex<Vec<String>>>,
}

impl Signing {
    async fn new() -> Self {
        let files = json!({ "files": { "bin/codex": CODEX, "bin/claude": CLAUDE } });
        let ground = Ground::of(&files).await;
        let own = copilot(&ground);
        let accounts = Accounts::new(ground.base.clone(), Arc::new(own.clone()));
        let (opened, changed) = (Arc::default(), Arc::default());
        let open: OpenPage = {
            let opened: Arc<Mutex<Vec<String>>> = Arc::clone(&opened);
            Arc::new(move |page: &str| opened.lock().unwrap().push(page.to_owned()))
        };
        let tell: Changed = {
            let changed: Arc<Mutex<Vec<String>>> = Arc::clone(&changed);
            Arc::new(move |account| {
                changed.lock().unwrap().push(account.id);
                Box::pin(std::future::ready(()))
            })
        };
        let base = ground.base.clone();
        let processes = Processes::new(&base.background, base.computer.env.clone());
        let signing =
            AccountSignIns::new(base, accounts.clone(), own, &processes, Some(open), tell);
        Self {
            ground,
            accounts,
            signing,
            opened,
            changed,
        }
    }

    async fn usual(&self, agent_id: &str) -> String {
        self.accounts.of(agent_id).await.unwrap()[0].id.clone()
    }

    async fn start(&self, agent_id: &str, way: SignInWay) -> String {
        let id = self.usual(agent_id).await;
        self.signing.start(&id, way, None).await.unwrap().0
    }

    async fn until(&self, flow_id: &str, is: impl Fn(&Stands) -> bool) -> Stands {
        until(|| Some(self.signing.get(flow_id)).filter(&is)).await
    }
}

async fn until<T>(mut there: impl FnMut() -> Option<T>) -> T {
    let looking = async {
        loop {
            if let Some(there) = there() {
                return there;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let found = tokio::time::timeout(Duration::from_secs(20), looking).await;
    found.expect("it comes to that")
}

fn settled(stands: &Stands) -> bool {
    !matches!(stands, Stands::Starting)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opens_the_page_and_says_who_signed_in() {
    let all = Signing::new().await;
    let flow = all.start("codex", SignInWay::Browser).await;
    let waiting = all.until(&flow, settled).await;
    let browser = Stands::Browser {
        link: Some(PAGE.to_owned()),
        paste: false,
        refused: None,
    };
    assert!(waiting == browser);
    assert_eq!(*all.opened.lock().unwrap(), [PAGE]);
    assert!(all.changed.lock().unwrap().is_empty());
    std::fs::write(format!("{}/home/go", all.ground.at()), "").unwrap();
    let done = |stands: &Stands| matches!(stands, Stands::Done { .. });
    let stands = all.until(&flow, done).await;
    let signed_in = Stands::Done {
        who: Some("dana@northwind.io".to_owned()),
        plan: Some("ChatGPT Team".to_owned()),
    };
    assert!(stands == signed_in);
    // Told before the window hears it is done.
    let usual = all.usual("codex").await;
    assert_eq!(*all.changed.lock().unwrap(), [usual]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signs_an_agent_in_one_account_at_a_time_and_leaves_anothers_alone() {
    let all = Signing::new().await;
    let claude = all.start("claude-code", SignInWay::Browser).await;
    let first = all.start("codex", SignInWay::Device).await;
    match all.until(&first, settled).await {
        Stands::Device {
            code,
            page,
            expires_at,
        } => {
            assert_eq!(
                (code.as_str(), page.as_str()),
                ("MADE-UP", "https://auth.example/device")
            );
            assert_eq!(expires_at, "2026-11-02T09:15:00.000Z");
        }
        _ => panic!("a code is shown"),
    }
    let second = all.start("codex", SignInWay::Browser).await;
    let left = Stands::Failed("This sign-in was left.".to_owned());
    assert!(all.signing.get(&first) == left);
    all.signing.paste(&first, "ignored");
    all.until(&second, settled).await;
    all.signing.cancel(&second);
    assert!(all.signing.get(&second) == left);
    assert!(all.signing.get(&claude) != left);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refuses_a_way_or_a_host_an_agent_has_none_for() {
    let all = Signing::new().await;
    for (agent, way, host) in [
        ("claude-code", SignInWay::Device, None),
        ("copilot", SignInWay::Browser, None),
        ("codex", SignInWay::Browser, Some("github.com")),
        (
            "copilot-direct",
            SignInWay::Browser,
            Some("http://no.example"),
        ),
        ("copilot-direct", SignInWay::Device, None),
    ] {
        let mut id = all.accounts.of(agent).await.unwrap();
        if id.is_empty() {
            let add = althar_rt_place::agents::accounts::Add {
                agent_id: agent.to_owned(),
                name: "Work".to_owned(),
                folder: None,
            };
            id.push(all.accounts.add(add).await.unwrap());
        }
        let refused = all.signing.start(&id[0].id, way, host).await.err().unwrap();
        let by = match refused {
            althar_rt_store::ActError::Read(ReadError::Refused { by, .. }) => by,
            other => panic!("{other}"),
        };
        assert_eq!(by, "NoSignInHere", "{agent}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn says_when_a_pasted_code_is_refused_and_takes_another() {
    let all = Signing::new().await;
    let flow = all.start("claude-code", SignInWay::Browser).await;
    let linked = |stands: &Stands| matches!(stands, Stands::Browser { link: Some(_), .. });
    let waiting = |refused: Option<&str>| Stands::Browser {
        link: Some(PAGE.to_owned()),
        paste: true,
        refused: refused.map(str::to_owned),
    };
    assert!(all.until(&flow, linked).await == waiting(None));
    all.signing.paste(&flow, "wrong");
    let refused = |stands: &Stands| {
        matches!(
            stands,
            Stands::Browser {
                refused: Some(_),
                ..
            }
        )
    };
    let stands = all.until(&flow, refused).await;
    assert!(stands == waiting(Some("Invalid code. Try again.")));
    all.signing.paste(&flow, "another");
    let failed = |stands: &Stands| matches!(stands, Stands::Failed(_));
    // The agent's own words go to the log.
    let stands = all.until(&flow, failed).await;
    assert!(stands == Stands::Failed("Couldn’t sign in.".to_owned()));
    assert!(all.changed.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stops_what_is_under_way_as_the_runtime_stops() {
    let all = Signing::new().await;
    all.start("claude-code", SignInWay::Browser).await;
    let pid = format!("{}/home/pid", all.ground.at());
    let written = || {
        std::fs::read_to_string(&pid)
            .ok()
            .filter(|pid| pid.ends_with('\n'))
    };
    let pid: u32 = until(written).await.trim().parse().unwrap();
    all.signing.close().await;
    let alive = || {
        let mut looked = std::process::Command::new("kill");
        looked.args(["-0", &pid.to_string()]);
        looked
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    until(|| (!alive()).then_some(())).await;
}
