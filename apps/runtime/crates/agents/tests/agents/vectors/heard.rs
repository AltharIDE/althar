//! Whole conversations again: the agent's lines, said as it said them to the TypeScript client, and what this one says
//! back and makes of them, both byte for byte.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{Connector, Transport};
use althar_agents::json::stringify;
use althar_agents::processes::{ProcessExit, Processes};
use althar_agents::system::Variables;
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use serde::Deserialize as _;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream};
use tokio::sync::oneshot;

use super::cases;
use crate::driven::{Case, heard};

/// Longer than any conversation takes: one out of step would wait for ever.
const LONGEST: Duration = Duration::from_secs(20);

/// The agent's end: says its lines, each once Althar has said all it had said before it, and what Althar said that it
/// had not.
async fn replayed(
    crossed: Vec<String>,
    reads: DuplexStream,
    mut says: DuplexStream,
    gone: oneshot::Sender<ProcessExit>,
) -> Option<String> {
    let mut lines = BufReader::new(reads).lines();
    for line in crossed {
        if let Some(line) = line.strip_prefix('<') {
            if says
                .write_all(format!("{line}\n").as_bytes())
                .await
                .is_err()
            {
                return Some(format!("it closed before the agent said {line}"));
            }
            continue;
        }
        let expected = line.trim_start_matches('>');
        match lines.next_line().await {
            Ok(Some(said)) if said == expected => {}
            said => return Some(format!("TypeScript: {expected}\n  Rust:       {said:?}")),
        }
    }
    // It has gone once it has said all it said, as the fake agent exits.
    drop(says);
    let _ = gone.send(ProcessExit {
        code: Some(3),
        ..ProcessExit::default()
    });
    match lines.next_line().await {
        Ok(None) | Err(_) => None,
        said => Some(format!("TypeScript: nothing more\n  Rust:       {said:?}")),
    }
}

#[tokio::test]
async fn it_says_and_hears_what_the_typescript_client_does() {
    let mut cases = cases(include_str!("../../vectors/heard.json"));
    // A file's address in a prompt is written as this system has its paths.
    cases.retain(|case| cfg!(unix) || !super::text(case, "name").starts_with("pictures and files"));
    let background = Background::new(SystemClock::shared());
    let connector = Connector::new(&Processes::new(&background, Variables::none()));
    let mut differ = Vec::new();
    for case in &cases {
        let input = &case["input"];
        let crossed: Vec<String> = Vec::deserialize(&input["crossed"]).expect("lines");
        let (input_end, agent_reads) = tokio::io::duplex(1 << 20);
        let (agent_says, output_end) = tokio::io::duplex(1 << 20);
        let wrong = Arc::new(Mutex::new(None));
        let (gone, exited) = oneshot::channel();
        let kept = wrong.clone();
        let peer = async move {
            let said = replayed(crossed, agent_reads, agent_says, gone).await;
            *kept.lock().expect("held by no one") = said;
        };
        let case_of = Case::deserialize(input).expect("a case");
        let transport = Transport::Remote {
            input: Box::new(input_end),
            output: Box::new(output_end),
            exited: Box::pin(async { exited.await.unwrap_or_default() }),
            stop: Box::pin(async {}),
            expected_version: case_of.expected_version.clone(),
        };
        let both = async { tokio::join!(heard(case_of, &connector, transport), peer).0 };
        let made = tokio::time::timeout(LONGEST, both).await;
        let made = made.unwrap_or_else(|_| Value::from("it went on for ever"));
        if let Some(wrong) = wrong.lock().expect("held by no one").take() {
            differ.push(format!("{}\n  {wrong}", case["name"]));
        }
        for part in ["info", "failed", "steps", "asked", "between"] {
            let (one, other) = (&case["output"][part], &made[part]);
            if stringify(one) != stringify(other) {
                differ.push(format!(
                    "{}, {part}\n  TypeScript: {}\n  Rust:       {}",
                    case["name"],
                    stringify(one),
                    stringify(other)
                ));
            }
        }
    }
    connector.close().await;
    assert!(cases.len() > 60, "{} cases", cases.len());
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}
