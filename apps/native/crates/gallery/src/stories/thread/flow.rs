//! What the builders of the thread's flow share: how a story's nodes go into an element of the kit's CSS.

use althar_kit::css::El;
use althar_kit_thread::part::{Held, holding};
use gpui_kit::{App, Window};

use crate::tree::{Node, Props, html};

/// How a part of the flow is made from a story's props, as the element selectors read.
pub type MakePart = fn(&Props, &mut Window, &mut App) -> El;

/// The parts of the flow, by module and export: what a thread, a turn or a group holds as an element of its own tree,
/// so its spacing reads each part's class and rhythm.
const PARTS: &[(&str, &str, MakePart)] = &[
    #[cfg(feature = "coordinator")]
    (
        "src/coordinator/TaskCard/TaskCard.tsx",
        "TaskMark",
        crate::stories::coordinator::task_card::mark_part,
    ),
    (
        "src/thread/Markdown/Markdown.tsx",
        "Markdown",
        crate::stories::reads::markdown::part,
    ),
    (
        "src/thread/Thread/Thread.tsx",
        "Thread",
        super::thread::part,
    ),
    ("src/thread/Turn/Turn.tsx", "Turn", super::turn::part),
    (
        "src/thread/Gallery/Gallery.tsx",
        "Gallery",
        super::gallery::part,
    ),
    ("src/thread/Turn/Turn.tsx", "Prose", super::turn::prose_part),
    ("src/thread/Tool/Tool.tsx", "Tool", super::tool::part),
    ("src/thread/Tool/Tool.tsx", "ToolGroup", super::tool::group),
    (
        "src/thread/Arrived/Arrived.tsx",
        "Arrived",
        super::arrived::part,
    ),
    (
        "src/thread/AltharLine/AltharLine.tsx",
        "AltharLine",
        super::althar_line::part,
    ),
    (
        "src/thread/ModelMove/ModelMove.tsx",
        "ModelMove",
        super::model_move::part,
    ),
    (
        "src/thread/Relayed/Relayed.tsx",
        "Relayed",
        super::relayed::part,
    ),
    (
        "src/thread/SystemLine/SystemLine.tsx",
        "SystemLine",
        super::system_line::part,
    ),
    (
        "src/thread/ClearChat/ClearedLine.tsx",
        "ClearedLine",
        super::clear_chat::part,
    ),
    ("src/thread/You/You.tsx", "You", super::you::part),
    ("src/thread/Stuck/Stuck.tsx", "Stuck", super::stuck::part),
    (
        "src/thread/StepGraph/StepGraph.tsx",
        "StepGraph",
        super::step_graph::part,
    ),
    (
        "src/thread/ComputerUse/ComputerUse.tsx",
        "ComputerUse",
        super::computer_use::part,
    ),
    ("src/thread/Step/Step.tsx", "Step", super::step::part),
    (
        "src/thread/WorkedFor/WorkedFor.tsx",
        "WorkedFor",
        super::worked_for::part,
    ),
    (
        "src/thread/WorkedFor/WorkedFor.tsx",
        "WorkNow",
        super::worked_for::now_part,
    ),
    (
        "src/thread/Reasoning/Reasoning.tsx",
        "Reasoning",
        super::reasoning::part,
    ),
    (
        "src/thread/Reasoning/Reasoning.tsx",
        "Thinking",
        super::reasoning::thinking_part,
    ),
    (
        "src/thread/Terminal/Terminal.tsx",
        "Terminal",
        super::terminal::part,
    ),
    (
        "src/thread/Snippet/Snippet.tsx",
        "Snippet",
        super::snippet::part,
    ),
    ("src/thread/Plan/Plan.tsx", "Plan", super::plan::part),
    (
        "src/thread/McpAct/McpAct.tsx",
        "McpAct",
        super::mcp_act::part,
    ),
    (
        "src/thread/FailedLogs/FailedLogs.tsx",
        "FailedLogs",
        super::failed_logs::part,
    ),
    (
        "src/thread/ReviewLine/ReviewLine.tsx",
        "ReviewLine",
        super::review_line::part,
    ),
    ("src/thread/Round/Round.tsx", "Round", super::round::part),
    (
        "src/thread/CodeBlock/CodeBlock.tsx",
        "CodeBlock",
        super::code_block::part,
    ),
    (
        "src/thread/WorkLine/WorkLine.tsx",
        "WorkLine",
        super::work_line::part,
    ),
    (
        "src/thread/WorkLine/WorkLine.tsx",
        "WorkSaid",
        super::work_line::said_part,
    ),
    (
        "src/thread/WorkLine/WorkLine.tsx",
        "WorkNote",
        super::work_line::note_part,
    ),
    (
        "src/thread/WorkLine/WorkLine.tsx",
        "WorkShots",
        super::work_line::shots_part,
    ),
    (
        "src/thread/WorkStep/WorkStep.tsx",
        "WorkStep",
        super::work_step::part,
    ),
    (
        "src/thread/SubAgents/SubAgents.tsx",
        "SubAgents",
        super::sub_agents::part,
    ),
    (
        "src/thread/RateLimit/RateLimit.tsx",
        "RateLimit",
        super::rate_limit::part,
    ),
    ("src/thread/Shots/Shots.tsx", "Shots", super::shots::part),
    (
        "src/thread/Evidence/Evidence.tsx",
        "Evidence",
        super::evidence::part,
    ),
    (
        "src/thread/Inline/Inline.tsx",
        "FileRef",
        super::inline::file_ref,
    ),
    ("src/thread/Inline/Inline.tsx", "Cite", super::inline::cite),
    (
        "src/thread/Furniture/Furniture.tsx",
        "ThreadDivider",
        super::furniture::divider,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "Interrupted",
        super::furniture::interrupted,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "Restarted",
        super::furniture::restarted,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "LimitMoved",
        super::furniture::limit_moved,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "ThreadEmpty",
        super::furniture::empty,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "ModelSwap",
        super::furniture::swap,
    ),
    (
        "src/thread/Furniture/Furniture.tsx",
        "LeadLine",
        super::furniture::lead,
    ),
    (
        "src/thread/StartedTask/StartedTask.tsx",
        "StartedTask",
        super::started_task::part,
    ),
    (
        "src/thread/Graph/Graph.tsx",
        "GraphChanged",
        super::graph::changed,
    ),
    (
        "src/thread/Graph/Graph.tsx",
        "GraphProposal",
        super::graph::proposal,
    ),
    (
        "src/thread/Graph/Graph.tsx",
        "GraphStrip",
        super::graph::strip,
    ),
];

/// A story's own components that are parts of the flow and can't be read from their first render, by file and name.
const LOCAL_PARTS: &[(&str, &str, MakePart)] = &[(
    "src/thread/WorkedFor/WorkedFor.stories.tsx",
    "EditedRouter",
    super::worked_for::edited_router,
)];

/// `nodes` as what a part of the flow holds: each part of the flow as its element, anything else as it is drawn.
pub fn held(nodes: Vec<Node>, window: &mut Window, cx: &mut App) -> Vec<Held> {
    let mut all = Vec::new();
    for node in nodes {
        // A story's own component that renders parts of the flow (`<NeverMet />`: a call and the line under it):
        // what it rendered stands where it does, each part by itself, as React puts them in its parent.
        if let Some(element) = node.element()
            && let crate::data::ElementKind::Local(Some(renders)) = &element.kind
        {
            let inside = Node::flatten(renders, &node.scope().child(&*element.name));
            // One that reads what only the place it is drawn in gives (the thread's shell) is made here, as a part.
            // One that is several parts of the flow, and goes on by itself.
            if *element.name == *"PlayedTurn"
                && *node.scope().drawing().file == *super::played_turn::STORIES
                && let Some(props) = node.props()
            {
                all.extend(super::played_turn::played_turn(&props, window, cx));
                continue;
            }
            if let Some((_, _, make)) = LOCAL_PARTS.iter().find(|(file, name, _)| {
                *file == &*node.scope().drawing().file && *name == &*element.name
            }) && let Some(props) = node.props()
            {
                all.push(Held::El(make(&props, window, cx)));
                continue;
            }
            // One with a builder of its own (a harness that keeps state) is drawn by it, as ever.
            let built = crate::tree::registry()
                .local_of(&node.scope().drawing().file, &element.name)
                .is_some();
            if !built && inside.iter().any(is_part) {
                all.extend(held(inside, window, cx));
                continue;
            }
        }
        // A plain `<div>` round parts of the flow (`<div key={asked}><You/><Turn/></div>`) is an element of the flow
        // too: what it holds is read inside it, not in its place.
        if (node.element()).is_some_and(|element| element.is_html() && &*element.name == "div")
            && let Some(props) = node.props()
            && ["style", "id", "role", "className"]
                .iter()
                .all(|key| props.raw(key).is_none())
        {
            let inside = props.nodes("children");
            if inside.iter().any(is_part) {
                let mut block = column(inside, window, cx);
                // What its CSS reads from above (`[data-term='dark'] .snippet`).
                if let Some(term) = props.str("data-term") {
                    block = block.attr("data-term", term.to_owned());
                }
                all.push(Held::El(block));
                continue;
            }
        }
        let make = PARTS
            .iter()
            .find(|(module, export, _)| node.is(module, export))
            .map(|(_, _, make)| *make);
        all.push(match (make, node.props()) {
            (Some(make), Some(props)) => Held::El(make(&props, window, cx)),
            _ => Held::Any(gpui_kit::IntoElement::into_any_element(node)),
        });
    }
    all
}

/// Whether a node is a part of the flow.
fn is_part(node: &Node) -> bool {
    PARTS
        .iter()
        .any(|(module, export, _)| node.is(module, export))
}

/// A plain block holding `nodes`, the parts of the flow among them as its own elements: what a story's frame holds
/// its story in, where the web's is a `div` whose children CSS reads one against the next.
pub fn column(nodes: Vec<Node>, window: &mut Window, cx: &mut App) -> El {
    holding(El::new(), held(nodes, window, cx))
}

static CODE: althar_kit::css::Module =
    althar_kit::css::Module::new("primitives/Code/Code.module.css");

/// The kit's `<Code>` among words, as the span of their line it is on the web (`<code class="code">`), so the line
/// breaks through it and reads as one; `None` for any other node.
fn code_span(node: &Node) -> Option<El> {
    if node.is("src/primitives/Code/Code.tsx", "Code") {
        return Some(
            althar_kit::css::el(&CODE, "code")
                .tag("code")
                .text(says(node)),
        );
    }
    // A bare `<code>` among words: a span too, in whatever its part's module says of `code`.
    let element = node.element()?;
    // Chromium's own style for the tag, as the gallery's HTML has it: `font-family: monospace`.
    (element.is_html() && &*element.name == "code").then(|| {
        El::new()
            .tag("code")
            .style("font-family", "monospace")
            .text(says(node))
    })
}

/// A story's own link among a line's words (`<a href>`), or a bare `<span>` of words with links among them: a span
/// of the line, as React renders it into the part, so the part's module styles it and it breaks with the words. The
/// link's host carries its role, named by its words.
fn link_span(node: &Node) -> Option<El> {
    use gpui_kit::{InteractiveElement as _, Role, StatefulInteractiveElement as _, div};
    let element = node.element().filter(|element| element.is_html())?;
    let bare = ["className", "style", "role", "onClick"]
        .iter()
        .all(|name| element.props.get(name).is_none());
    let href = element.props.get("href").and_then(|href| href.str());
    let mut span = match (&*element.name, href) {
        ("a", Some(href)) if bare => El::new()
            .tag("a")
            .attr("href", href.to_owned())
            .on(div().id(node.scope().id()).role(Role::Link))
            .observed(),
        ("span", None) if bare => El::new().tag("span"),
        _ => return None,
    };
    let mut linked = &*element.name == "a";
    for kid in node.props()?.nodes("children") {
        span = match kid.text() {
            Some(text) => span.text(text),
            None => {
                linked = true;
                span.child(link_span(&kid)?)
            }
        };
    }
    linked.then_some(span)
}

/// One of a line's nodes, made: words, a part of the flow that sits in the line (whose own CSS places it there), what
/// else sits in it as an inline box, or a block.
pub enum Piece {
    Text(gpui_kit::SharedString),
    Part(Box<El>),
    Inline(Node),
    Block(Node),
}

/// `nodes` as the pieces of a line, each part of the flow among them made as its element.
pub fn pieces(nodes: Vec<Node>, window: &mut Window, cx: &mut App) -> Vec<Piece> {
    nodes
        .into_iter()
        .map(|node| {
            if let Some(text) = node.text() {
                return Piece::Text(text);
            }
            if let Some(code) = code_span(&node).or_else(|| link_span(&node)) {
                return Piece::Part(Box::new(code));
            }
            let make = PARTS
                .iter()
                .find(|(module, export, _)| node.is(module, export))
                .map(|(_, _, make)| *make);
            match (make, node.props()) {
                (Some(make), Some(props)) => Piece::Part(Box::new(make(&props, window, cx))),
                _ => match node.element() {
                    Some(element) if html::inline_level(element, node.scope()) => {
                        Piece::Inline(node)
                    }
                    _ => Piece::Block(node),
                },
            }
        })
        .collect()
}

/// `pieces` as `el`'s children, as React renders them into it: words as words, a part as an element of its tree,
/// what else sits in a line as an inline box, and anything else as a block.
pub fn put(el: El, pieces: Vec<Piece>) -> El {
    pieces.into_iter().fold(el, |el, piece| match piece {
        Piece::Text(text) => el.text(text),
        Piece::Part(part) => el.child(*part),
        Piece::Inline(node) => el.inline(node),
        Piece::Block(node) => el.element(node),
    })
}

/// `nodes` as `el`'s children, the parts of the flow among them made as elements of its tree ([`pieces`], [`put`]).
pub fn fill_parts(el: El, nodes: Vec<Node>, window: &mut Window, cx: &mut App) -> El {
    put(el, pieces(nodes, window, cx))
}

/// `nodes` as `el`'s children, where no window is at hand to make a part of the flow with: words as words, what
/// sits in a line of them as an inline box, and anything else as a block.
pub fn fill(mut el: El, nodes: Vec<Node>) -> El {
    for node in nodes {
        if let Some(code) = code_span(&node).or_else(|| link_span(&node)) {
            el = el.child(code);
            continue;
        }
        el = match (node.text(), node.element()) {
            (Some(text), _) => el.text(text),
            (None, Some(element)) if html::inline_level(element, node.scope()) => el.inline(node),
            _ => el.element(node),
        };
    }
    el
}

/// What a node says, as a button that holds it is named by it: its words, or what the words under it join to.
pub fn says(node: &Node) -> gpui_kit::SharedString {
    fn gather(value: &crate::data::Value, into: &mut Vec<String>) {
        match value {
            crate::data::Value::String(text) => into.push(text.to_string()),
            crate::data::Value::Number(number) => into.push(format!("{number}")),
            crate::data::Value::Array(values) => {
                values.iter().for_each(|value| gather(value, into))
            }
            // A change's size says its lines added and removed.
            crate::data::Value::Element(element) if &*element.name == "Delta" => {
                let count = |key: &str| match element.props.get(key) {
                    Some(crate::data::Value::Number(count)) => *count,
                    _ => 0.,
                };
                into.push(format!("+{} −{}", count("add"), count("del")));
            }
            crate::data::Value::Element(element) => {
                if let Some(children) = element.props.get("children") {
                    gather(children, into);
                }
            }
            _ => {}
        }
    }
    let mut words = Vec::new();
    if let Some(value) = node.value() {
        gather(value, &mut words);
    }
    words.join(" ").into()
}
