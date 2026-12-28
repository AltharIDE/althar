//! When an agent is asked to compact its context (packages/runtime/src/sessions/briefs/compact.ts).

/// The agent's own command, sent bare as a turn of its own. Only agents whose adapters run it are asked (the registry's
/// `strategy.compacts`). Others can compact on their own.
pub const COMPACT: &str = "/compact";

/// The most tokens a lead's context takes before it is compacted, however large its window.
const LEAD_MOST: f64 = 200_000.0;

/// How full an agent's context is, in tokens, as it last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextUsed {
    pub used: u64,
    pub size: u64,
}

/// Whether a context is full enough to compact. The lead's token limit also covers large windows.
pub fn context_full(context: Option<ContextUsed>, lead: bool) -> bool {
    context.is_some_and(|context| {
        let most = context.size as f64 * 0.8;
        let most = if lead { most.min(LEAD_MOST) } else { most };
        context.size > 0 && context.used as f64 >= most
    })
}
