//! What Copilot streams, one event at a time: server-sent events, whose bytes may come cut anywhere, with either end of
//! line, comments, and a value over several lines. An answer that isn't streamed is one event.

use althar_kit::js;
use futures_util::StreamExt as _;
use futures_util::stream::BoxStream;
use hyper::body::Bytes;
use serde_json::Value;

use super::super::Failed;
use super::super::decoder::Decoder;
use super::{CUT_OFF, CopilotResponse, UNREADABLE};
use crate::json::parse;
use althar_web::NoReply;

/// The most of an event that is held, in JavaScript's units.
const LONGEST: usize = 4_000_000;

pub(super) enum Events {
    /// It isn't a stream.
    Whole(Option<CopilotResponse>),
    Stream {
        body: BoxStream<'static, Result<Bytes, NoReply>>,
        decoder: Decoder,
        pending: String,
        /// Where in `pending` no event's end has been found yet.
        seen: usize,
        over: bool,
    },
}

impl Events {
    pub fn of(response: CopilotResponse) -> Result<Self, Failed> {
        let kind = response.content_type.as_deref().unwrap_or_default();
        if !kind.contains("text/event-stream") {
            return Ok(Self::Whole(Some(response)));
        }
        let empty = || Failed::new("GitHub Copilot returned an empty response stream.");
        Ok(Self::Stream {
            body: response.body.ok_or_else(empty)?,
            decoder: Decoder::default(),
            pending: String::new(),
            seen: 0,
            over: false,
        })
    }

    /// The next event, none once they are over.
    pub async fn next(&mut self) -> Result<Option<Value>, Failed> {
        let (body, decoder, pending, seen, over) = match self {
            Self::Whole(response) => {
                return match response.take() {
                    Some(response) => response.json().await.map(Some),
                    None => Ok(None),
                };
            }
            Self::Stream {
                body,
                decoder,
                pending,
                seen,
                over,
            } => (body, decoder, pending, seen, over),
        };
        loop {
            let from = *seen;
            if let Some(at) = pending.get(from..).and_then(|rest| rest.find("\n\n")) {
                let event: String = pending.drain(..from + at + 2).collect();
                *seen = 0;
                let lines = event
                    .split('\n')
                    .filter_map(|line| line.strip_prefix("data:"));
                let lines = lines.map(|line| line.trim_start_matches(js::is_space));
                let data = lines.collect::<Vec<_>>().join("\n");
                match data.as_str() {
                    "[DONE]" => {
                        *over = true;
                        pending.clear();
                        return Ok(None);
                    }
                    "" => continue,
                    data => {
                        let value = parse(data).map_err(|_| Failed::new(UNREADABLE))?;
                        return Ok(Some(value));
                    }
                }
            }
            if *over {
                return Ok(None);
            }
            // Its last end of line may be the first of two.
            *seen = pending.len() - usize::from(pending.ends_with('\n'));
            let text = match body.next().await {
                Some(chunk) => decoder.read(&chunk.map_err(|_| Failed::new(CUT_OFF))?),
                None => {
                    *over = true;
                    decoder.end()
                }
            };
            pending.extend(text.chars().filter(|c| *c != '\r'));
            if pending.len() > LONGEST && js::length(pending) > LONGEST {
                return Err(Failed::new(
                    "GitHub Copilot sent an oversized stream event.",
                ));
            }
        }
    }
}
