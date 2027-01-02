//! How full the context of the agent on a conversation is, for its composer (the renderer's
//! `shared/models/contextMeter.tsx`): the kit's ring, from what the agent last said of it while it runs; nothing where it
//! hasn't said. Its detail has Compact, which has the agent sum up what it holds: it says it is compacting until the agent
//! says how full it is again. Under it, what the task, or the coordinator's day, used of each account.

use std::cell::RefCell;

use futures_lite::future::BoxedLocal;

use crate::model::{Scope, State, Task};

/// How long Compact stays off, at most, for an agent that never says how full it is after, in milliseconds.
pub const COMPACTING_AT_MOST: u64 = 120_000;

/// Tokens as the ring counts them: in thousands, to a tenth.
pub fn thousands(tokens: f64) -> f64 {
    (tokens / 100.0).round() / 10.0
}

/// A compaction asked for from the ring.
pub struct Compacting {
    /// How full it was when the person asked.
    asked: State<Option<f64>>,
    gone: RefCell<Option<Task>>,
}

impl Compacting {
    pub fn new(scope: &Scope) -> Compacting {
        Compacting {
            asked: State::new(None, scope),
            gone: RefCell::default(),
        }
    }

    /// Whether it is still under way: the agent hasn't said since how full it is.
    pub fn under_way(&self, used: f64) -> bool {
        *self.asked.get() == Some(used)
    }

    /// Asked with `used` tokens held: off again where `going` says it didn't go through.
    pub fn ask(&self, used: f64, going: BoxedLocal<bool>) {
        self.asked.set(Some(used));
        let (scope, asked) = (self.asked.scope().clone(), self.asked.downgrade());
        let ends = move || {
            if let Some(asked) = asked.upgrade() {
                asked.set(None);
            }
        };
        let late = {
            let (scope, ends) = (scope.clone(), ends.clone());
            scope.clone().spawn(async move {
                scope.sleep(COMPACTING_AT_MOST).await;
                ends();
            })
        };
        *self.gone.borrow_mut() = Some(late);
        scope.detach(async move {
            if !going.await {
                ends();
            }
        });
    }
}

#[cfg(feature = "views")]
pub use view::{Used, context_meter};

#[cfg(feature = "views")]
mod view {
    use std::rc::Rc;

    use althar_contract::{AccountUse, SessionSummary};
    use althar_kit_composer::context_ring::{ContextRing, ContextRingProps, ContextUsage};
    use futures_lite::future::BoxedLocal;

    use super::{Compacting, thousands};
    use crate::shared::models::model_names::ModelNames;
    use crate::shared::models::usage::usage_lines;
    use crate::shared::thread::kit;

    /// What the conversation used of each account, and whose it is, as the ring's panel heads it.
    pub struct Used<'a> {
        pub usage: Option<&'a [AccountUse]>,
        pub heading: &'static str,
    }

    pub fn context_meter(
        id: &'static str,
        session: Option<&SessionSummary>,
        names: &ModelNames,
        used: Used<'_>,
        compacting: &Rc<Compacting>,
        compact: impl Fn() -> BoxedLocal<bool> + 'static,
    ) -> Option<ContextRing> {
        let session = session?;
        let context = session.context.as_ref()?;
        let (holds, size) = (context.used.get(), context.size.get());
        if size <= 0.0 {
            return None;
        }
        let lines: Vec<_> = usage_lines(used.usage, names)
            .into_iter()
            .map(kit::usage_line)
            .collect();
        let asks = compacting.clone();
        Some(
            ContextRing::new(id, thousands(holds), thousands(size))
                .props(ContextRingProps {
                    used: thousands(holds),
                    total: thousands(size),
                    model: Some(kit::model(&names.model(
                        Some(&session.agent_id),
                        session.model.as_deref(),
                        session.account.as_deref(),
                    ))),
                    usage: (!lines.is_empty()).then(|| ContextUsage {
                        heading: used.heading.into(),
                        lines,
                    }),
                    compacting: compacting.under_way(holds),
                    ..ContextRingProps::default()
                })
                .on_compact(move |_, _| asks.ask(holds, compact())),
        )
    }
}
