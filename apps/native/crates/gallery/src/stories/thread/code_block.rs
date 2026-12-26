//! `thread/CodeBlock`: `<CodeBlock code lang file? line? changed? highlight? onOpen?>`. The one story's `highlight` is
//! the host's: each line in the primary ink.

use althar_kit::css::El;
use althar_kit_thread::{code_block::CodeBlock, part::IntoEl as _};
use gpui_kit::{App, IntoElement, Window};

use crate::tree::{Props, Registry};

const CODE_BLOCK: &str = "src/thread/CodeBlock/CodeBlock.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(CODE_BLOCK, "CodeBlock", |props, window, cx| {
        part(props, window, cx).into_any_element()
    });
}

pub fn part(props: &Props, window: &mut Window, cx: &mut App) -> El {
    let mut block = CodeBlock::new(props.id(), props.text("code"), props.text("lang"))
        .changed(props.get("changed").unwrap_or_default());
    if let Some(file) = props.str("file") {
        block = block.file(file.to_owned());
    }
    if let Some(line) = props.get::<f64>("line") {
        block = block.line(line);
    }
    if let Some(open) = props.handler("onOpen") {
        block = block.on_open(move |_, _| open.call(()));
    }
    if let Some(open) = props
        .at("text")
        .and_then(|text| text.str("open").map(str::to_owned))
    {
        block = block.open_text(open);
    }
    // `(line) => <span style={{ color: 'var(--t-1)' }}>{line}</span>`, the story's host highlighter.
    if props
        .function("highlight")
        .is_some_and(|f| &*f.name == "highlight")
    {
        block = block.highlight(|line, _| {
            vec![
                El::new()
                    .tag("span")
                    .style("color", "var(--t-1)")
                    .text(line.to_owned()),
            ]
        });
    }
    block.into_el(window, cx)
}
