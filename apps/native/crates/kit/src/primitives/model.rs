//! `primitives/Model`: a model, its mark and its name, and how it is reached on hover ([`Model`]); models as a list in
//! words ([`ModelList`]); and text that names models by id, each drawn as its mark and name ([`WithModels`]).

use gpui_kit::{
    App, ElementId, IntoElement, RenderOnce, SharedString, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::{
    css::{El, Module, el},
    foundations::{Brand, BrandMark},
    primitives::{Tooltip, VisuallyHidden},
    text::inline::Inline,
};

/// A model as the consumer knows it, resolved from whatever runtime offers it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelInfo {
    pub id: SharedString,
    pub name: SharedString,
    /// The short name (Opus 5), for lines where the full name is noise.
    pub short: SharedString,
    /// The mark it is drawn with; without one, no mark.
    pub mark: Option<Brand>,
    /// The runtime that drives it, by id.
    pub runtime: SharedString,
    /// Context window, in thousands of tokens, where the runtime says.
    pub context: Option<f64>,
    pub note: Option<SharedString>,
    /// How it is reached, shown on hover: via Claude Code · work.
    pub via: Option<SharedString>,
    /// Where it runs, only where the same model is offered twice: beside the name in lists, never on a chip.
    pub route: Option<SharedString>,
    /// How hard it can think, by the runtime's names for its levels; none where it can't be told.
    pub efforts: Vec<SharedString>,
}

static STYLES: Module = Module::new("primitives/Model/Model.module.css");

/// A model: its mark and its name, and how it is reached on hover.
#[derive(IntoElement)]
pub struct Model {
    id: ElementId,
    model: ModelInfo,
    short: bool,
    strong: bool,
    inherits: bool,
    /// A class of the consumer's module, as `className` gives one.
    class: Option<(&'static Module, &'static str)>,
    style: StyleRefinement,
}

impl Model {
    pub fn new(id: impl Into<ElementId>, model: ModelInfo) -> Model {
        Model {
            id: id.into(),
            model,
            short: false,
            strong: false,
            inherits: false,
            class: None,
            style: StyleRefinement::default(),
        }
    }

    /// In the colour of where it stands, as the web's is under a `className` that sets one: the caller's element
    /// carries the colour and the weight, and the model keeps its own size and gap.
    pub fn inherits(mut self, inherits: bool) -> Model {
        self.inherits = inherits;
        self
    }

    /// The short name.
    pub fn short(mut self, short: bool) -> Model {
        self.short = short;
        self
    }

    /// Weighted, for where the model is who is speaking.
    pub fn strong(mut self, strong: bool) -> Model {
        self.strong = strong;
        self
    }

    /// A class of the consumer's module, which its selectors read as the web's `className` (`.name > span`).
    pub fn class(mut self, module: &'static Module, class: &'static str) -> Model {
        self.class = Some((module, class));
        self
    }

    /// The model as an element of the consumer's tree, so its selectors reach it: `<span class="model …">`, in a
    /// tooltip saying how it is reached where it says.
    pub fn el(self) -> El {
        let model = self.model;
        let mut label = el(&STYLES, "model")
            .tag("span")
            .when(self.strong, |label| label.class(&STYLES, "strong"))
            .when(self.inherits, |label| label.style("color", "inherit"))
            .refine(&self.style);
        if let Some((module, class)) = self.class {
            label = label.class(module, class);
        }
        // Named short, with no way it is reached to say: its whole name.
        let label = label
            .when(self.short && model.via.is_none(), |label| {
                label.attr("title", model.name.clone())
            })
            .when_some(model.mark, |label, mark| {
                label.child(El::new().tag("svg").styling(BrandMark::new(mark)))
            })
            .child(el(&STYLES, "name").tag("span").text(if self.short {
                model.short.clone()
            } else {
                model.name.clone()
            }))
            .when_some(
                model.route.clone().filter(|_| !self.short),
                |label, route| label.child(el(&STYLES, "route").tag("span").text(route)),
            )
            .when_some(model.via.clone(), |label, via| {
                // A `<span>` as its name is, which a rule that hides those hides too (the composer's picker, narrow).
                label.child(
                    El::new()
                        .tag("span")
                        .styling(VisuallyHidden::new(format!(", {via}"))),
                )
            });
        match model.via.clone() {
            None => label,
            Some(via) => {
                let tip: SharedString = match self.short {
                    true => format!("{}, {via}", model.name).into(),
                    false => via,
                };
                El::new().style("display", "contents").element(Tooltip::new(
                    self.id,
                    label.into_any_element(),
                    tip,
                ))
            }
        }
    }
}

impl Styled for Model {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Model {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}

/// The literals a list of `count` names is joined with, in the words' locale: "A, B and C" gives `["", ", ", " and ",
/// ""]`.
fn joins(count: usize) -> Vec<String> {
    const MARK: &str = "\u{0}";
    let marks = vec![MARK; count];
    althar_words::EN_GB
        .list(&marks, althar_words::ListType::Conjunction)
        .split(MARK)
        .map(str::to_owned)
        .collect()
}

/// Models as a list in words, A and B, A, B and C: each once, by id, with its mark beside its own name.
#[derive(IntoElement)]
pub struct ModelList {
    id: ElementId,
    models: Vec<ModelInfo>,
    short: bool,
    strong: bool,
    inherits: bool,
}

impl ModelList {
    pub fn new(id: impl Into<ElementId>, models: Vec<ModelInfo>) -> ModelList {
        ModelList {
            id: id.into(),
            models,
            short: false,
            strong: false,
            inherits: false,
        }
    }

    /// Each model in the colour of where the list stands ([`Model::inherits`]).
    pub fn inherits(mut self, inherits: bool) -> ModelList {
        self.inherits = inherits;
        self
    }

    pub fn short(mut self, short: bool) -> ModelList {
        self.short = short;
        self
    }

    pub fn strong(mut self, strong: bool) -> ModelList {
        self.strong = strong;
        self
    }
}

/// One part of a list of models in words: a model's chip, or the words that join it to the next.
pub enum ModelListPart {
    Model(Box<Model>),
    Words(SharedString),
}

impl ModelList {
    /// Its parts in order, each model once, by id: for a consumer whose own line they join, as the web's `<span>` of
    /// them does in its paragraph (`Led by A · reviewed by B and C`). Empty where it has no model.
    pub fn parts(self) -> Vec<ModelListPart> {
        let mut once: Vec<ModelInfo> = Vec::new();
        for model in self.models {
            if !once.iter().any(|other| other.id == model.id) {
                once.push(model);
            }
        }
        if once.is_empty() {
            return Vec::new();
        }
        let joins = joins(once.len());
        let mut parts = Vec::new();
        for (index, model) in once.into_iter().enumerate() {
            if !joins[index].is_empty() {
                parts.push(ModelListPart::Words(joins[index].clone().into()));
            }
            parts.push(ModelListPart::Model(Box::new(
                Model::new((self.id.clone(), format!("{index}")), model)
                    .short(self.short)
                    .strong(self.strong)
                    .inherits(self.inherits),
            )));
        }
        if let Some(last) = joins.last().filter(|last| !last.is_empty()) {
            parts.push(ModelListPart::Words(last.clone().into()));
        }
        parts
    }

    /// The list as a span of its caller's line, as the web's is: its words are the line's words, and each model
    /// is a box in the line, in a span of the caller's class, in that span's colour and weight
    /// ([`Model::inherits`]). The line breaks around a model as around a word.
    pub fn among(self, module: &'static Module, class: &'static str) -> El {
        self.inherits(true)
            .parts()
            .into_iter()
            .fold(El::new().tag("span"), |span, part| match part {
                ModelListPart::Words(words) => span.text(words),
                ModelListPart::Model(model) => {
                    span.child(el(module, class).tag("span").inline(*model))
                }
            })
    }

    /// Its words and chips at the end of `line`, a line of other words: a list among words wraps with them, as the
    /// web's `<span>` of them does in the line it is in: a chip is a box in the line, on the words' baseline, and
    /// the line breaks around it as it does around a word. Nothing where there are no models.
    pub fn join(self, line: Inline) -> Inline {
        self.parts()
            .into_iter()
            .fold(line, |line, part| match part {
                ModelListPart::Words(words) => line.text(words),
                ModelListPart::Model(model) => line.atom(*model),
            })
    }
}

impl RenderOnce for ModelList {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if self.models.is_empty() {
            return div().into_any_element();
        }
        self.join(Inline::new()).into_any_element()
    }
}

/// Text that may name models by id, each id drawn as its mark and name.
#[derive(IntoElement)]
pub struct WithModels {
    id: ElementId,
    models: Vec<ModelInfo>,
    text: SharedString,
}

impl WithModels {
    pub fn new(
        id: impl Into<ElementId>,
        models: Vec<ModelInfo>,
        text: impl Into<SharedString>,
    ) -> WithModels {
        WithModels {
            id: id.into(),
            models,
            text: text.into(),
        }
    }
}

/// `text` cut at each model id it names, the longest first where ids overlap: the words between, and each model.
pub fn split_by_models<'a>(
    text: &'a str,
    models: &'a [ModelInfo],
) -> Vec<Result<&'a str, &'a ModelInfo>> {
    let mut ids: Vec<&ModelInfo> = models.iter().filter(|model| !model.id.is_empty()).collect();
    ids.sort_by_key(|model| std::cmp::Reverse(model.id.len()));
    let mut parts = Vec::new();
    let mut rest = text;
    'outer: while !rest.is_empty() {
        for at in 0..rest.len() {
            if !rest.is_char_boundary(at) {
                continue;
            }
            if let Some(model) = ids.iter().find(|model| rest[at..].starts_with(&*model.id)) {
                if at > 0 {
                    parts.push(Ok(&rest[..at]));
                }
                parts.push(Err(*model));
                rest = &rest[at + model.id.len()..];
                continue 'outer;
            }
        }
        parts.push(Ok(rest));
        break;
    }
    parts
}

impl RenderOnce for WithModels {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut inline = Inline::new();
        for (index, part) in split_by_models(&self.text, &self.models)
            .into_iter()
            .enumerate()
        {
            inline = match part {
                Ok(words) => inline.text(words.to_owned()),
                Err(model) => inline.atom(Model::new(
                    (self.id.clone(), format!("{index}")),
                    model.clone(),
                )),
            };
        }
        inline
    }
}

#[cfg(test)]
mod tests {
    use super::{ModelInfo, ModelList, ModelListPart, joins, split_by_models};

    #[test]
    fn a_list_is_joined_as_the_words_join_one() {
        assert_eq!(joins(1), ["", ""]);
        assert_eq!(joins(2), ["", " and ", ""]);
        assert_eq!(joins(3), ["", ", ", " and ", ""]);
    }

    #[test]
    fn a_list_gives_its_parts_each_model_once_with_the_words_between() {
        let model = |id: &str| ModelInfo {
            id: id.to_owned().into(),
            ..ModelInfo::default()
        };
        let list = ModelList::new("list", vec![model("a"), model("b"), model("a")]);
        let parts: Vec<String> = list
            .parts()
            .iter()
            .map(|part| match part {
                ModelListPart::Words(words) => words.to_string(),
                ModelListPart::Model(_) => "[model]".to_owned(),
            })
            .collect();
        assert_eq!(parts, ["[model]", " and ", "[model]"]);
        assert!(ModelList::new("none", Vec::new()).parts().is_empty());
    }

    #[test]
    fn text_is_cut_at_each_model_it_names_the_longest_first() {
        let model = |id: &str| ModelInfo {
            id: id.to_owned().into(),
            ..ModelInfo::default()
        };
        let models = [
            model("gpt-5.2"),
            model("gpt-5.2-codex"),
            model("claude-sonnet-5"),
        ];
        let parts = split_by_models("Ran on claude-sonnet-5, then gpt-5.2-codex led.", &models);
        let shown: Vec<String> = parts
            .iter()
            .map(|part| match part {
                Ok(words) => words.to_string(),
                Err(model) => format!("[{}]", model.id),
            })
            .collect();
        assert_eq!(
            shown,
            [
                "Ran on ",
                "[claude-sonnet-5]",
                ", then ",
                "[gpt-5.2-codex]",
                " led."
            ]
        );
    }
}
