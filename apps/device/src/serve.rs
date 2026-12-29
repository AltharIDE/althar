//! The pipes: each line read is a request, done beside the others, and each answer a line written whole.

use std::sync::Arc;

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    sync::mpsc,
    task::JoinSet,
};

use crate::{
    devices::{Devices, Platform},
    wire::{Answer, Error, Outcome, Request},
};

/// Answers what is asked until the asker is gone, then shuts down what it started. An Althar that crashes closes its
/// end as one that quits does, so neither leaves a simulator running.
pub async fn serve<P: Platform>(
    devices: Arc<Devices<P>>,
    asked: impl AsyncRead + Unpin,
    mut answers: impl AsyncWrite + Unpin + Send + 'static,
) -> std::io::Result<()> {
    let (tell, mut told) = mpsc::unbounded_channel::<Answer>();
    let writing = tokio::spawn(async move {
        while let Some(answer) = told.recv().await {
            let mut line = serde_json::to_vec(&answer)?;
            line.push(b'\n');
            answers.write_all(&line).await?;
            answers.flush().await?;
        }
        Ok::<_, std::io::Error>(())
    });

    let mut lines = BufReader::new(asked).lines();
    let mut going = JoinSet::new();
    let read = loop {
        // Those done are let go of as they end, so a long session doesn't gather them.
        while going.try_join_next().is_some() {}
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Ok(None) => break Ok(()),
            Err(error) => break Err(error),
        };
        if line.trim().is_empty() {
            continue;
        }
        let tell = tell.clone();
        match serde_json::from_str::<Request>(&line) {
            Ok(Request { id, call }) => {
                let devices = devices.clone();
                going.spawn(async move {
                    let outcome = devices.answer(call).await.into();
                    // The asker may be gone, and then nobody waits for it.
                    let _ = tell.send(Answer {
                        id: Some(id),
                        outcome,
                    });
                });
            }
            Err(error) => {
                let id = serde_json::from_str::<Value>(&line)
                    .ok()
                    .and_then(|value| value["id"].as_u64());
                let outcome = Outcome::from(Err(Error::Unreadable(error.to_string())));
                let _ = tell.send(Answer { id, outcome });
            }
        }
    };
    // What was asked is finished first: a start cut short could leave a simulator that nothing here knows runs.
    while going.join_next().await.is_some() {}
    devices.close().await;
    drop(tell);
    // An asker that is gone can't be written to, which is no failure of ours.
    let _ = writing.await;
    read
}
