//! A run over the port itself: gRPC and mutual TLS as a worker speaks them, its agents' tools carried to the server here, and what a
//! command serves there carried back (packages/worker-protocol/tests/agentRuns/{tools,previews}.test.ts).
#![allow(clippy::disallowed_methods, reason = "a test's own server")]

mod support;

use std::sync::Arc;

use althar_rt_workers::runs::commands::{Kind, Starts};
use althar_rt_workers::runs::process::Process;
use althar_rt_workers::runs::starts::{Opens, Placement};
use althar_worker::wire::agent_preview_request::Payload as Previews;
use althar_worker::wire::agent_tools_request::Payload as Tools;
use althar_worker::wire::agent_worker_frame::Payload as Says;
use althar_worker::wire::worker_control_service_client::WorkerControlServiceClient;
use althar_worker::wire::{
    AgentHomeFrame, AgentManagedRef, AgentPreviewRequest, AgentRunExit, AgentRunOutcome,
    AgentRunReady, AgentToolsRequest, AgentWorkerCapability, AgentWorkerFrame, AgentWorkerHello,
    agent_home_frame::Payload as Hears,
};
use support::{Home, Worker, id};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::transport::Channel;
use tonic::{Code, Streaming};

struct Agent {
    client: WorkerControlServiceClient<Channel>,
    says: mpsc::Sender<AgentWorkerFrame>,
    heard: Streaming<AgentHomeFrame>,
}

impl Agent {
    async fn connect(home: &Home, worker: &Worker) -> Self {
        let mut client = WorkerControlServiceClient::new(home.channel(worker).await);
        let (says, frames) = mpsc::channel(8);
        let hello = AgentWorkerHello {
            worker_id: worker.id.clone(),
            version: 2,
            journal_id: id("wjn_", '6'),
            side_by_side: true,
            connection_id: id("wcn_", '7'),
            capabilities: vec![AgentWorkerCapability {
                project_id: id("proj_", '3'),
                provider_id: "codex".to_owned(),
                managed_commands: true,
                managed_preview: true,
                many_commands: true,
                folder_runs: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let payload = Some(Says::Hello(hello));
        says.send(AgentWorkerFrame { payload }).await.unwrap();
        let heard = client.run_agent(ReceiverStream::new(frames)).await.unwrap();
        let heard = heard.into_inner();
        Self {
            client,
            says,
            heard,
        }
    }

    async fn say(&self, payload: Says) {
        let payload = Some(payload);
        self.says.send(AgentWorkerFrame { payload }).await.unwrap();
    }

    async fn hear(&mut self) -> Hears {
        self.heard
            .message()
            .await
            .unwrap()
            .unwrap()
            .payload
            .unwrap()
    }

    /// Opens the folder the workspace asks for, with its tools at `port` there.
    async fn opens(&mut self, home: &Home, worker: &Worker, tools: Option<u16>) -> Process {
        assert!(matches!(self.hear().await, Hears::Hello(_)));
        let placement = Placement {
            project_id: id("proj_", '3'),
            provider_id: String::new(),
            folder_id: id("ws_", '4'),
        };
        let opens = Opens {
            keep: true,
            tool_port: tools,
            ..Opens::default()
        };
        let answers = async {
            let Hears::Start(start) = self.hear().await else {
                panic!("no start");
            };
            let ready = AgentRunReady {
                run_id: start.run_id,
                workspace_path: "/private/worker/task".to_owned(),
                tools_port: if start.tools { 4200 } else { 0 },
                ..Default::default()
            };
            self.say(Says::Ready(ready)).await;
        };
        let (process, ()) = tokio::join!(home.pool.start(&worker.id, &placement, opens), answers);
        process.unwrap()
    }
}

/// A server on this computer that answers what it is asked twice over, then ends.
async fn echoes() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut asked = Vec::new();
                socket.read_to_end(&mut asked).await.unwrap();
                socket.write_all(&asked).await.unwrap();
                socket.write_all(&asked).await.unwrap();
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_tools_reach_the_server_here_for_as_long_as_its_run_is_its_workers() {
    let home = Home::open().await;
    let worker = home.enrolled_for(&id("proj_", '3'));
    let mut agent = Agent::connect(&home, &worker).await;
    let process = agent.opens(&home, &worker, Some(echoes().await)).await;
    let mut client = agent.client.clone();
    let mut tools = async |payloads: Vec<Tools>| {
        let frames = payloads.into_iter().map(|payload| AgentToolsRequest {
            payload: Some(payload),
        });
        let frames = tokio_stream::iter(frames.collect::<Vec<_>>());
        let mut heard = client.agent_tools(frames).await?.into_inner();
        let mut said = Vec::new();
        while let Some(frame) = heard.message().await? {
            said.extend(frame.data);
        }
        Ok::<_, tonic::Status>(said)
    };
    let asks = || Tools::Data(vec![b'a'; 2048]);
    let run = || Tools::RunId(process.run_id.clone());
    let said = tools(vec![run(), asks(), asks()]).await.unwrap();
    assert_eq!(said, [b'a'; 8192]);
    for (asked, code) in [
        (
            vec![Tools::RunId(id("war_", '9')), asks()],
            Code::PermissionDenied,
        ),
        (vec![asks()], Code::InvalidArgument),
        (
            vec![run(), Tools::Data(vec![0; 2049])],
            Code::InvalidArgument,
        ),
        (Vec::new(), Code::InvalidArgument),
    ] {
        assert_eq!(tools(asked).await.unwrap_err().code(), code);
    }
    // One open as the run stops is cut.
    let (says, frames) = mpsc::channel(4);
    let payload = Some(run());
    says.send(AgentToolsRequest { payload }).await.unwrap();
    let mut open = agent.client.clone();
    let open = open.agent_tools(ReceiverStream::new(frames)).await.unwrap();
    let stops = process.stop();
    let confirms = async {
        while !matches!(agent.hear().await, Hears::Stop(_)) {}
        let exit = AgentRunExit {
            run_id: process.run_id.clone(),
            outcome: AgentRunOutcome::Stopped.into(),
            ..Default::default()
        };
        agent.say(Says::Exit(exit)).await;
    };
    let (stopped, ()) = tokio::join!(stops, confirms);
    stopped.unwrap();
    assert_eq!(
        open.into_inner().message().await.unwrap_err().code(),
        Code::PermissionDenied
    );
    assert!(tools(vec![run(), asks()]).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_command_serves_there_is_reached_by_one_ticket_until_it_stops() {
    let home = Home::open().await;
    let worker = home.enrolled_for(&id("proj_", '3'));
    let mut agent = Agent::connect(&home, &worker).await;
    let process = agent.opens(&home, &worker, None).await;
    let command = AgentManagedRef {
        run_id: process.run_id.clone(),
        command_id: id("proc_", '1'),
    };
    let starts = Starts {
        id: command.command_id.clone(),
        directory: String::new(),
        kind: Kind::Command("serve".to_owned()),
        hears: Arc::new(|_| {}),
    };
    let answers = async {
        assert!(matches!(agent.hear().await, Hears::ManagedStart(_)));
        agent.say(Says::ManagedReady(command.clone())).await;
    };
    let (served, ()) = tokio::join!(process.start(starts), answers);
    let served = served.unwrap();
    assert!(served.preview(0).await.is_err());
    let mut client = agent.client.clone();
    let opens = async {
        let Hears::PreviewOpen(asked) = agent.hear().await else {
            panic!("no preview");
        };
        assert_eq!((asked.port, asked.managed.as_ref()), (3000, Some(&command)));
        let ticket = || AgentPreviewRequest {
            payload: Some(Previews::TunnelId(asked.tunnel_id.clone())),
        };
        let (says, frames) = mpsc::channel(4);
        says.send(ticket()).await.unwrap();
        let heard = client
            .agent_preview(ReceiverStream::new(frames))
            .await
            .unwrap();
        (says, heard.into_inner(), ticket())
    };
    let (preview, (says, mut heard, ticket)) = tokio::join!(served.preview(3000), opens);
    let mut preview = preview.unwrap();
    preview.write_all(b"GET /").await.unwrap();
    assert_eq!(heard.message().await.unwrap().unwrap().data, b"GET /");
    let payload = Some(Previews::Data(b"200 OK".to_vec()));
    says.send(AgentPreviewRequest { payload }).await.unwrap();
    let mut answered = [0; 6];
    preview.read_exact(&mut answered).await.unwrap();
    assert_eq!(&answered, b"200 OK");
    // Its ticket is good once.
    let again = agent
        .client
        .clone()
        .agent_preview(tokio_stream::iter([ticket]))
        .await;
    let again = again.unwrap().into_inner().message().await;
    assert_eq!(again.unwrap_err().code(), Code::PermissionDenied);
    // The command stopped, what it served is over at both ends.
    let stop = served.clone();
    let stops = tokio::spawn(async move { stop.stop().await });
    assert!(matches!(agent.hear().await, Hears::ManagedStop(_)));
    assert_eq!(heard.message().await.unwrap_err().code(), Code::Cancelled);
    let mut rest = Vec::new();
    // Cut, or at its end: nothing more comes.
    let _ = preview.read_to_end(&mut rest).await;
    assert!(rest.is_empty());
    stops.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_the_person_removed_hears_so_in_place_of_a_hello() {
    let home = Home::open().await;
    let worker = home.enrolled_for(&id("proj_", '3'));
    home.ledger.revoke(&worker.id).unwrap();
    let mut agent = Agent::connect(&home, &worker).await;
    assert!(matches!(agent.hear().await, Hears::Removed(_)));
    assert!(agent.heard.message().await.unwrap().is_none());
    let stranger = home.signed_as(id("wrk_", 'f'));
    let mut agent = Agent::connect(&home, &stranger).await;
    let refused = agent.heard.message().await.unwrap_err();
    assert_eq!(refused.code(), Code::Unauthenticated);
}
