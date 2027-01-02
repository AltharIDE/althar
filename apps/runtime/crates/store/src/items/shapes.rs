//! What each kind of item keeps (packages/runtime/src/store/threads/itemContent.ts, `SHAPES`). A field an older release
//! kept of another shape reads as absent, and a list goes without an entry of another shape; what a kind doesn't name is
//! kept as it is. The cards written whole from a record are the contract's ([`super::whole`]).

use super::shape::{Field, Shape, kept, must};

const TEXT: Shape = Shape::Text;
const FLAG: Shape = Shape::Flag;
const COUNT: Shape = Shape::Number;
const ANY: Shape = Shape::Any;
const THINGS: Shape = Shape::List(&Shape::Any);
const TEXTS: Shape = Shape::Each(&Shape::Text);
/// Text, or null.
const WORDS: Shape = Shape::AnyOf(&[Shape::Text, Shape::Null]);
/// A number, or null.
const NUMBER: Shape = Shape::AnyOf(&[Shape::Number, Shape::Null]);

/// A picture an item keeps, by its place in the artifact store; or why it wasn't kept.
const PICTURE: Shape = Shape::Kept(&[
    kept("artifactId", WORDS),
    kept("sha256", WORDS),
    kept("mediaType", TEXT),
    kept("bytes", COUNT),
    kept("width", NUMBER),
    kept("height", NUMBER),
    kept("name", WORDS),
    kept("why", Shape::Words(&["too_large", "unsupported", "unkept"])),
]);

/// A file an agent wrote whole, or pointed at, by its path.
const FILE: Shape = Shape::Kept(&[
    kept("path", TEXT),
    kept("how", Shape::Words(&["wrote", "linked"])),
    kept("mediaType", WORDS),
    kept("bytes", NUMBER),
    kept("title", WORDS),
]);

/// What was handed back with a message or a tool's result.
const PICTURES: Shape = Shape::Each(&PICTURE);
const FILES: Shape = Shape::Each(&FILE);

/// What the person said, as they sent it: with the links Althar unfurled, and what they sent with it, each read by its own
/// reader.
pub(super) const USER_MESSAGE: &[Field] = &[
    kept("text", TEXT),
    kept("sender", ANY),
    kept("brought", TEXT),
    kept("links", THINGS),
    kept("pictures", THINGS),
    kept("files", THINGS),
    kept("comments", THINGS),
];

/// What an agent said or thought, and whether it was its answer, where its agent says.
pub(super) const AGENT_TEXT: &[Field] = &[
    kept("text", TEXT),
    kept("answer", FLAG),
    kept("pictures", PICTURES),
    kept("files", FILES),
    kept("brought", TEXT),
];

/// A command's output, kept once it ended.
const OUTPUT: Shape = Shape::Kept(&[
    kept("artifactId", WORDS),
    kept("sha256", WORDS),
    kept("lines", COUNT),
    kept("bytes", COUNT),
    kept("dropped", COUNT),
    kept("error", WORDS),
]);

/// A tool call: what it is, how it stands, its command and paths but not what it wrote or got back (docs/architecture/07),
/// and what the thread says of it as it runs and once it ended.
pub(super) const TOOL_CALL: &[Field] = &[
    kept("title", TEXT),
    kept("kind", TEXT),
    kept("status", TEXT),
    kept("rawInput", ANY),
    kept(
        "locations",
        Shape::Each(&Shape::Kept(&[kept("path", TEXT), kept("line", NUMBER)])),
    ),
    kept("cut", TEXTS),
    kept(
        "skill",
        Shape::Kept(&[kept("names", TEXTS), kept("reported", FLAG)]),
    ),
    kept(
        "mcp",
        Shape::Kept(&[
            kept("server", TEXT),
            kept("tool", TEXT),
            kept("acts", FLAG),
            kept("did", TEXT),
            kept("words", TEXT),
            kept("link", TEXT),
        ]),
    ),
    kept(
        "server",
        Shape::Kept(&[
            kept("name", TEXT),
            kept("down", TEXT),
            kept("agentId", TEXT),
        ]),
    ),
    kept(
        "web",
        Shape::Kept(&[kept("action", TEXT), kept("query", TEXT), kept("url", TEXT)]),
    ),
    kept(
        "subAgent",
        Shape::Kept(&[
            kept("label", TEXT),
            kept("type", TEXT),
            kept("model", TEXT),
            kept("said", TEXT),
            kept("guessed", FLAG),
        ]),
    ),
    kept("parent", TEXT),
    kept("parentCall", TEXT),
    kept(
        "althar",
        Shape::Each(&Shape::Kept(&[
            kept("tool", TEXT),
            kept("input", ANY),
            kept("error", TEXT),
        ])),
    ),
    kept("output", Shape::AnyOf(&[OUTPUT, Shape::Null])),
    kept("exit", NUMBER),
    kept("diagnostic", ANY),
    kept("stopped", ANY),
    kept("pictures", PICTURES),
    kept("files", FILES),
];

/// The agent's plan, as it last said it.
pub(super) const PLAN: &[Field] = &[kept(
    "entries",
    Shape::Each(&Shape::Kept(&[kept("content", TEXT), kept("status", TEXT)])),
)];

/// What a check printed, as the contract has it (`CheckLogShown`).
const LOG: Shape = Shape::Only(&[
    must("name", TEXT),
    must("url", WORDS),
    must("log", WORDS),
    must("missing", WORDS),
]);

/// Something the agent or Althar notes.
pub(super) const NOTICE: &[Field] = &[
    kept("source", Shape::Words(&["agent", "runtime"])),
    kept("severity", TEXT),
    kept("title", TEXT),
    kept("description", WORDS),
    kept(
        "copy",
        Shape::Kept(&[must("key", TEXT), kept("with", Shape::Every(&TEXT))]),
    ),
    kept("details", TEXT),
    kept(
        "links",
        Shape::Each(&Shape::Kept(&[
            must("label", TEXT),
            must("url", TEXT),
            kept("at", COUNT),
        ])),
    ),
    kept("logs", Shape::Each(&LOG)),
    kept("role", TEXT),
    kept("about", TEXT),
    kept(
        "compaction",
        Shape::Kept(&[
            kept("status", TEXT),
            kept("summary", TEXT),
            kept("error", TEXT),
        ]),
    ),
    kept(
        "task",
        Shape::Kept(&[
            must("taskId", TEXT),
            must("slug", TEXT),
            must("title", TEXT),
            must("threadId", TEXT),
        ]),
    ),
    kept(
        "errand",
        Shape::Kept(&[
            kept("id", TEXT),
            kept("quiet", FLAG),
            kept(
                "merges",
                Shape::Each(&Shape::Kept(&[
                    kept("label", TEXT),
                    kept("url", WORDS),
                    kept("task", WORDS),
                    kept("once", TEXT),
                ])),
            ),
        ]),
    ),
    kept(
        "step",
        Shape::Kept(&[
            kept("kind", TEXT),
            kept("name", TEXT),
            kept("branch", TEXT),
            kept("toward", WORDS),
            kept("by", TEXT),
            kept("waits", TEXT),
            kept("thread", TEXT),
            kept("attemptId", TEXT),
        ]),
    ),
    kept("offer", ANY),
    kept("brought", ANY),
    kept("failure", TEXT),
    kept("handover", FLAG),
    kept("lead", TEXT),
    kept(
        "skills",
        Shape::Each(&Shape::Kept(&[
            must("name", TEXT),
            must("path", TEXT),
            must("from", Shape::Words(&["person", "repository"])),
        ])),
    ),
    kept("hidden", FLAG),
    kept("situation", ANY),
    kept(
        "startFailed",
        Shape::Kept(&[
            kept("agentId", TEXT),
            kept("model", WORDS),
            kept("effort", WORDS),
        ]),
    ),
    kept("startedAgain", TEXT),
    kept("restarted", TEXT),
    kept("crashed", FLAG),
    kept("waitsForWorker", TEXT),
    kept("requestId", TEXT),
    kept(
        "fixing",
        Shape::Kept(&[kept("url", TEXT), kept("findings", THINGS)]),
    ),
];

/// A repository's own instructions its reviewer was given, as the contract has them (`ReviewInstructions`).
const INSTRUCTIONS: Shape = Shape::Only(&[
    must("repository", TEXT),
    must("path", TEXT),
    must("branch", TEXT),
    must("cut", FLAG),
]);

/// What a step reported: its summary, a review's verdict and findings, what a lead built and showed.
pub(super) const STEP_RESULT: &[Field] = &[
    kept("step", TEXT),
    kept("attemptId", TEXT),
    kept("round", COUNT),
    kept("summary", TEXT),
    kept("title", TEXT),
    kept("verdict", WORDS),
    kept("findings", THINGS),
    kept("change", ANY),
    kept("built", ANY),
    kept("evidence", THINGS),
    kept("unverified", ANY),
    kept("descriptions", Shape::Every(&ANY)),
    kept("keptViews", ANY),
    kept("gallery", ANY),
    kept(
        "afterMerge",
        Shape::Kept(&[kept("url", TEXT), kept("words", TEXT), kept("kept", FLAG)]),
    ),
    kept("instructions", Shape::Each(&INSTRUCTIONS)),
    kept("agentId", WORDS),
    kept("model", WORDS),
];

/// A task in the coordinator's thread, by its task.
pub(super) const TASK: &[Field] = &[kept("taskId", TEXT)];

/// Something heard from outside: a comment, a review, checks, a merge.
pub(super) const ARRIVAL: &[Field] = &[
    kept("source", TEXT),
    kept("kind", TEXT),
    kept("from", WORDS),
    kept("where", TEXT),
    kept("text", WORDS),
    kept("verdict", WORDS),
    kept("path", WORDS),
    kept("line", NUMBER),
    kept("passed", NUMBER),
    kept("failed", NUMBER),
    kept("failing", THINGS),
    kept("optional", THINGS),
    kept("logs", THINGS),
    kept("url", WORDS),
    kept("outsider", FLAG),
    kept(
        "bot",
        Shape::Kept(&[
            kept("login", TEXT),
            kept("name", TEXT),
            kept("trusted", FLAG),
        ]),
    ),
];

/// A question an agent asked, by its call, where its answer is kept.
pub(super) const QUESTION: &[Field] = &[
    kept("attentionId", TEXT),
    kept("message", TEXT),
    kept("toolCallId", WORDS),
    kept("fields", THINGS),
];

/// How a run ended.
const RUN_ENDED: Shape = Shape::Kept(&[
    kept("at", TEXT),
    kept("code", NUMBER),
    kept("stopped", FLAG),
    kept("last", WORDS),
]);

/// How a setup ended.
const SETUP_ENDED: Shape = Shape::Kept(&[
    kept("at", TEXT),
    kept("code", NUMBER),
    kept("stopped", FLAG),
    kept("last", WORDS),
    kept("timedOut", FLAG),
    kept("missing", TEXTS),
]);

const RUN_REF: Shape = Shape::Kept(&[kept("kind", TEXT), kept("which", TEXT)]);

/// A run of the project Althar started.
pub(super) const RUN: &[Field] = &[
    kept("launchId", TEXT),
    kept("taskId", WORDS),
    kept("runnableId", WORDS),
    kept("name", WORDS),
    kept("where", TEXT),
    kept("branch", WORDS),
    kept("ref", Shape::AnyOf(&[RUN_REF, Shape::Null])),
    kept("command", TEXT),
    kept("url", WORDS),
    kept("shown", TEXT),
    kept("startedAt", TEXT),
    kept("ended", Shape::AnyOf(&[RUN_ENDED, Shape::Null])),
];

/// Althar setting up a worktree.
pub(super) const SETUP: &[Field] = &[
    kept("repository", TEXT),
    kept("command", TEXT),
    kept("kept", FLAG),
    kept("startedAt", TEXT),
    kept("cloned", TEXTS),
    kept("copied", TEXTS),
    kept("ended", Shape::AnyOf(&[SETUP_ENDED, Shape::Null])),
];

/// Pictures a lead showed, each with its caption, and where they came from, where not the lead's own tool.
pub(super) const SHOWN: &[Field] = &[kept("pictures", THINGS), kept("source", TEXT)];

/// A version of a canvas an agent published or opened.
pub(super) const CANVAS: &[Field] = &[
    kept("canvasId", TEXT),
    kept("name", TEXT),
    kept("title", TEXT),
    kept("canvasKind", TEXT),
    kept("entry", TEXT),
    kept("version", COUNT),
    kept("note", WORDS),
    kept("action", TEXT),
    kept("open", FLAG),
];

/// An artifact in the thread that started it, by its chat's task and thread.
pub(super) const ARTIFACT: &[Field] = &[
    kept("taskId", TEXT),
    kept("threadId", TEXT),
    kept("projectId", TEXT),
    kept("title", TEXT),
    kept("version", NUMBER),
];
