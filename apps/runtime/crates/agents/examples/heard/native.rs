//! A conversation with Althar's own agent, its model Copilot's, as `nativeLive.test.ts` has it.

use std::sync::{Arc, Mutex};

use althar_agents::connection::Connector;
use althar_agents::native::{
    Copilot, Credential, Failed, HttpCopilot, KeepsCredential, NativeOptions, NativeProcess,
    NativeProcesses, Natives,
};
use althar_agents::processes::Processes;
use althar_agents::secret::Secret;
use althar_agents::system::Variables;
use althar_agents::web::{Proxies, Web};
use althar_kit::machine::groups::StopReport;
use futures_util::future::{BoxFuture, FutureExt as _, ready};
use serde::Deserialize;
use serde_json::{Value, json};

use super::driven;

#[derive(Default, Deserialize)]
struct Options {
    #[serde(default)]
    env: Variables,
    skills: Option<String>,
    #[serde(default)]
    untrusted: bool,
    #[serde(default)]
    offline: bool,
}

#[derive(Deserialize)]
struct Asked {
    #[serde(default)]
    options: Options,
    case: driven::Case,
}

struct Account;

impl KeepsCredential for Account {
    fn current(&self) -> BoxFuture<'static, Result<Credential, Failed>> {
        let credential = Credential {
            host: "github.com".to_owned(),
            api: "https://api.githubcopilot.com".to_owned(),
            token: Secret::new("made-up-for-a-test"),
        };
        ready(Ok(credential)).boxed()
    }
}

#[derive(Default)]
struct Recorded(Mutex<(u32, Vec<Value>)>);

impl Recorded {
    fn says(&self, said: Value) {
        self.0.lock().expect("held by no one").1.push(said);
    }
}

impl NativeProcesses for Recorded {
    fn starting(&self, command: &str) -> BoxFuture<'static, Result<String, Failed>> {
        self.says(json!(["starting", command]));
        let mut kept = self.0.lock().expect("held by no one");
        kept.0 += 1;
        ready(Ok(format!("child-{}", kept.0))).boxed()
    }

    fn started(&self, id: &str, process: NativeProcess) -> BoxFuture<'static, Result<(), Failed>> {
        self.says(json!(["started", id, process.pid > 0]));
        ready(Ok(())).boxed()
    }

    fn stopped(
        &self,
        id: &str,
        report: Option<StopReport>,
    ) -> BoxFuture<'static, Result<(), Failed>> {
        self.says(json!([
            "stopped",
            id,
            report.map(|report| report.survivors)
        ]));
        ready(Ok(())).boxed()
    }
}

pub async fn answered(asked: Value, processes: &Processes) -> Value {
    let Asked { options, case } = Asked::deserialize(asked).expect("a conversation");
    let web = Web::new(Proxies::of(&Variables::of_this_process()));
    let natives = Natives::new(processes, &web);
    let recorded = Arc::new(Recorded::default());
    let copilot = Copilot::new(Arc::new(HttpCopilot::new(&web, "1.2.3", Arc::new(Account))));
    let options = NativeOptions {
        processes: Some(recorded.clone()),
        env: options.env,
        skills: options.skills,
        untrusted: options.untrusted,
        offline: options.offline,
    };
    let agent = natives.agent(Arc::new(copilot), options);
    let connector = Connector::new(processes);
    let heard = driven::heard(case, &connector, agent).await;
    connector.close().await;
    natives.close().await;
    let recorded = recorded.0.lock().expect("held by no one").1.clone();
    json!({ "heard": heard, "recorded": recorded })
}
