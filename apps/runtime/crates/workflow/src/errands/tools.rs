//! What an agent keeps, reads, holds, sets going and calls off of the person's errands (`errandTools`, packages/runtime/src/
//! connections/errands/errandTools.ts). What each tool is, its words and its input, is the catalog's.

use std::sync::Arc;

use althar_record::json::Json;
use althar_rt_store::ActError;
use althar_tools::access::Access;
use althar_tools::failure::{Failure, Fault};
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call, Handlers};

use super::Errands;
use super::taking::ToDo;
use crate::failed::Failed;

/// What a refusal says didn't happen, where the record failed.
const COULD_NOT: &str = "Althar could not keep or read the errand";

/// The errands as agents' tools reach them. Cloning it shares it.
#[derive(Clone)]
pub struct ErrandTools {
    pub errands: Arc<Errands>,
    /// The runtime's words for what failed.
    pub says: fn(Failed) -> Fault,
}

/// A call as its tool takes it: who calls, and what it was given.
struct Asked {
    access: Access,
    given: Json,
}

impl Asked {
    fn text(&self, name: &str) -> &str {
        self.given.text_of(name).unwrap_or_default()
    }
}

impl ErrandTools {
    /// Does what the person asked an agent for, once, on their word.
    pub async fn execute(&self, access: &Access, todo: ToDo) -> Result<String, Failure> {
        let done = Box::pin(self.errands.execute(access, todo)).await;
        done.map_err(|error| self.told(error))
    }

    fn told(&self, error: Failed) -> Failure {
        match error {
            Failed::Refused(words) => Failure::Refused(words.into_owned()),
            Failed::Act(ActError::Said { words, .. }) => Failure::Refused(words),
            other => (self.says)(other).refusal(COULD_NOT),
        }
    }

    async fn done<F, Fut>(self, call: Call, does: F) -> Result<Answer, Failure>
    where
        F: FnOnce(Arc<Errands>, Asked) -> Fut,
        Fut: Future<Output = Result<String, Failed>>,
    {
        // What an agent sent is JSON, so it reads as what the record keeps.
        let given = (call.input.as_ref()).and_then(|input| Json::parse(&written(input)).ok());
        let asked = Asked {
            access: call.access,
            given: given.unwrap_or(Json::Null),
        };
        let done = does(self.errands.clone(), asked).await;
        done.map(Answer::Text).map_err(|error| self.told(error))
    }
}

/// The tools done here, with what each answers.
pub fn handlers<A>(tools: &ErrandTools) -> Handlers<A> {
    let [keeps, reads, holds, resumes, cancels] = std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("keep_errand", move |call| {
            keeps.clone().done(call, |errands, asked| async move {
                let steps = match asked.given.get("steps") {
                    Some(Json::List(steps)) => steps.clone(),
                    _ => Vec::new(),
                };
                errands
                    .keep(&asked.access, asked.text("message"), steps)
                    .await
            })
        })
        .with("read_errands", move |call| {
            reads.clone().done(call, |errands, asked| async move {
                errands.list(&asked.access).await
            })
        })
        .with("pause_errand", move |call| {
            holds.clone().done(call, |errands, asked| async move {
                let reason = asked.given.text_of("reason");
                let reason = reason.unwrap_or("An objection needs the person’s word again.");
                errands
                    .hold(&asked.access, asked.text("errand"), reason)
                    .await
            })
        })
        .with("resume_errand", move |call| {
            resumes.clone().done(call, |errands, asked| async move {
                let (errand, message) = (asked.text("errand"), asked.text("message"));
                errands.resume(&asked.access, errand, message).await
            })
        })
        .with("cancel_errand", move |call| {
            cancels.clone().done(call, |errands, asked| async move {
                let (errand, message) = (asked.text("errand"), asked.text("message"));
                errands.cancel(&asked.access, errand, message).await
            })
        })
}
