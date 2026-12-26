//! How a thread-level part spaces itself against its neighbours (`rhythm.ts`). The web carries it on each part's root
//! as `data-rhythm`, and Thread and Turn read it; natively a part says it to the thread that lays it out, so the
//! spacing lives with the layout rather than in each host.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rhythm {
    /// Something you said: what you send in a row reads as one message.
    You,
    /// Finished work folded to a line; closed, what follows sits closer to it than to a block.
    Fold,
    /// A tool call's line: a run of them stacks tight.
    Tool,
    /// A tool call opened into a sheet: it stands apart from what came before, and the run goes on under it.
    Sheet,
    /// A command to run: a run of them reads as one block.
    Snippet,
    /// A call out of the codebase, to the web or an MCP server: a run of them stacks.
    External,
    /// A step's row, or a review: steps stack close together.
    Step,
    /// A line saying the work was steered.
    Steer,
    /// A quiet line recording a change: to the graph, or to where work runs. Several read as one list.
    Change,
    /// What was allowed without you: it sits by its step like a change, but ends its own list.
    Allowed,
    /// A task's trace over time.
    Mark,
    /// A quiet line standing for a round of its own, as a review does: closer to what came before than a round, and a
    /// run of them reads as one list.
    Line,
    /// A task's card, or the card that launches one.
    Card,
    /// What the turn at work is using, kept under it, as a session on this computer is: closer to it than a new turn.
    Live,
}

impl Rhythm {
    /// Its name, as `data-rhythm` spells it.
    pub fn name(self) -> &'static str {
        match self {
            Rhythm::You => "you",
            Rhythm::Fold => "fold",
            Rhythm::Tool => "tool",
            Rhythm::Sheet => "sheet",
            Rhythm::Snippet => "snippet",
            Rhythm::External => "external",
            Rhythm::Step => "step",
            Rhythm::Steer => "steer",
            Rhythm::Change => "change",
            Rhythm::Allowed => "allowed",
            Rhythm::Mark => "mark",
            Rhythm::Line => "line",
            Rhythm::Card => "card",
            Rhythm::Live => "live",
        }
    }
}
