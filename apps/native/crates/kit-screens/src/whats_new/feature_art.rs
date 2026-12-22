//! `screens/WhatsNew/FeatureArt`: a feature's small picture on its tile in What's new, in the app's own marks and type:
//! the ask to use the computer's apps, a board pointed at and its next version, a goal, the agents' marks, a terminal,
//! and the tools work comes in from. Drawn only, never pressed.

use althar_kit::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark, Icon, IconName},
};
use althar_words::words;
use gpui_kit::ElementId;
use serde::Deserialize;

use super::{STYLES, sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FeatureArt {
    ComputerUse,
    Artifacts,
    Goals,
    Agents,
    Terminals,
    BringIn,
}

static BUTTON: Module = Module::new("primitives/Button/Button.module.css");

/// A picture of one of the kit's buttons: its look, with nothing to press and nothing said of it.
fn pictured_button(class: &'static str, label: &'static str) -> El {
    el(&BUTTON, class)
        .tag("button")
        .child(El::new().tag("span").text(label))
}

fn span(class: &'static str) -> El {
    el(&STYLES, class).tag("span")
}

fn icon(class: &'static str, name: IconName, size: f32) -> El {
    el(&STYLES, class)
        .tag("svg")
        .styling(Icon::new(name).size(size))
}

fn art(class: &'static str) -> El {
    el(&STYLES, class).attr("aria-hidden", "true")
}

pub(super) fn feature_art(of: FeatureArt, id: &ElementId) -> El {
    let t = &words().kit.screens.feature_art;
    match of {
        FeatureArt::ComputerUse => art("artAsk")
            .child(span("askIcon").element(Icon::new(IconName::Viewport).size(15.)))
            .child(
                span("askWords")
                    .child(El::new().tag("b").text(t.ask))
                    .child(El::new().tag("span").text(t.this_turn)),
            )
            .child(
                span("askWays")
                    .child(pictured_button("button small quiet", t.deny))
                    .child(pictured_button("button small signal", t.allow_once)),
            ),
        FeatureArt::Artifacts => {
            let line = |class| el(&STYLES, class).tag("i");
            art("artBoard")
                .id(sub(id, "board"))
                .child(
                    el(&STYLES, "board")
                        .child(line("boardHead"))
                        .child(line("boardLine"))
                        .child(line("boardPrice"))
                        .child(span("pin").text("1")),
                )
                .child(
                    el(&STYLES, "said")
                        .child(span("saidPin").text("1"))
                        .child(El::new().tag("span").text(t.comment)),
                )
                .child(icon("into", IconName::Arrow, 14.))
                .child(
                    el(&STYLES, "next")
                        .tag("code")
                        .child(span("was").text("v2"))
                        .child(span("now").text("v3")),
                )
        }
        FeatureArt::Goals => art("artGoal")
            .child(span("slash").text("/goal"))
            .text(format!(" {}", t.goal)),
        FeatureArt::Agents => {
            let marks = [
                Brand::ClaudeCode,
                Brand::Codex,
                Brand::OpenCode,
                Brand::GeminiCli,
                Brand::Cursor,
                Brand::GitHubCopilot,
            ];
            let marks =
                marks.map(|brand| span("markChip").element(BrandMark::new(brand).size(16.)));
            art("artMarks")
                .children(marks)
                .child(span("markChip").element(Icon::new(IconName::Plus).size(14.)))
        }
        FeatureArt::Terminals => art("artTerm")
            .tag("pre")
            .id(sub(id, "term"))
            .child(span("prompt").text("$"))
            .text(" bun run dev\n")
            .child(span("dim").text(format!(" {}", t.ready_on)))
            .text(" localhost:5173\n")
            .child(span("prompt").text("$"))
            .text(" ")
            .child(span("caret")),
        FeatureArt::BringIn => {
            let from = [
                Brand::Conductor,
                Brand::Orca,
                Brand::Paradev,
                Brand::Cursor,
                Brand::Codex,
            ];
            let from = from.map(|brand| {
                El::new()
                    .tag("svg")
                    .styling(BrandMark::new(brand).size(18.))
            });
            art("artFrom")
                .children(from)
                .child(icon("into", IconName::Arrow, 14.))
                .child(span("intoTask").text(t.tasks))
        }
    }
}
