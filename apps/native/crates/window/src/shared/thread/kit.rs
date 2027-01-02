//! What the thread's models name, as the kit names it: a tool's kind and how it stands, a model, a picture, a file.

use althar_kit::foundations as kit;
use althar_kit::primitives::ModelInfo as KitModel;
use althar_kit_reads::shell::{ImageRef, ImageStatus};
use althar_kit_thread::you::MessageAttachment as KitAttachment;
use gpui_kit::SharedString;
use serde::de::DeserializeOwned;

use super::blocks::Delivery;
use super::evidence::{EvidencePiece, EvidenceShot, Form};
use super::model::{PlanState, ToolKind, ToolState};
use crate::shared::items::handed::{Shot, ShotStatus};
use crate::shared::items::images::{AttachmentKind, MessageAttachment};
use crate::shared::models::catalog::ModelInfo;
use crate::shared::models::usage::UsageLine;

/// A value of the wire's as the kit has it, by the names both give it; none where the kit has no such name.
pub fn same<T: serde::de::DeserializeOwned>(value: &impl serde::Serialize) -> Option<T> {
    serde_json::from_value(serde_json::to_value(value).ok()?).ok()
}

/// A kit name by the name data gives it.
pub fn named<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
}

pub fn tool_kind(kind: ToolKind) -> kit::ToolKind {
    match kind {
        ToolKind::Read => kit::ToolKind::Read,
        ToolKind::List => kit::ToolKind::List,
        ToolKind::Search => kit::ToolKind::Search,
        ToolKind::Edit => kit::ToolKind::Edit,
        ToolKind::Create => kit::ToolKind::Create,
        ToolKind::Delete => kit::ToolKind::Delete,
        ToolKind::Move => kit::ToolKind::Move,
        ToolKind::Run => kit::ToolKind::Run,
        ToolKind::Think => kit::ToolKind::Think,
        ToolKind::Fetch => kit::ToolKind::Fetch,
        ToolKind::Mcp => kit::ToolKind::Mcp,
        ToolKind::Agent => kit::ToolKind::Agent,
        ToolKind::PullRequest => kit::ToolKind::PullRequest,
        ToolKind::Comment => kit::ToolKind::Comment,
        ToolKind::Push => kit::ToolKind::Push,
        ToolKind::Skill => kit::ToolKind::Skill,
        ToolKind::Other => kit::ToolKind::Other,
    }
}

pub fn tool_state(state: ToolState) -> kit::ToolState {
    match state {
        ToolState::Running => kit::ToolState::Running,
        ToolState::Done => kit::ToolState::Done,
        ToolState::Failed => kit::ToolState::Failed,
        ToolState::Declined => kit::ToolState::Declined,
        ToolState::Cancelled => kit::ToolState::Cancelled,
    }
}

pub fn plan_state(state: PlanState) -> kit::PlanState {
    match state {
        PlanState::Done => kit::PlanState::Done,
        PlanState::Running => kit::PlanState::Running,
        PlanState::Queued => kit::PlanState::Queued,
    }
}

pub fn delivery(delivery: Delivery) -> kit::Delivery {
    match delivery {
        Delivery::Delivered => kit::Delivery::Delivered,
        Delivery::Queued => kit::Delivery::Queued,
        Delivery::Interrupting => kit::Delivery::Interrupting,
        Delivery::NotSent => kit::Delivery::NotSent,
        Delivery::Held => kit::Delivery::Held,
    }
}

/// A model as the kit names one: its maker's mark by the name both give it.
pub fn model(model: &ModelInfo) -> KitModel {
    let shared = |text: &Option<String>| text.clone().map(SharedString::from);
    KitModel {
        id: model.id.clone().into(),
        name: model.name.clone().into(),
        short: model.short.clone().into(),
        mark: model.mark.and_then(|mark| brand(&format!("{mark:?}"))),
        runtime: model.runtime.clone().into(),
        context: None,
        note: shared(&model.note),
        via: shared(&model.via),
        route: shared(&model.route),
        efforts: model.efforts.iter().cloned().map(Into::into).collect(),
    }
}

/// What a task used of an account, as the kit lists it.
pub fn usage_line(line: UsageLine) -> kit::usage::UsageLine {
    kit::usage::UsageLine {
        id: line.id.into(),
        name: line.name.into(),
        mark: line.mark.and_then(|mark| brand(&format!("{mark:?}"))),
        // On a plan its share, read or not; paid per use, its dollars.
        took: line.by_plan.then_some(line.took),
        spent: line.spent,
        estimated: line.estimated,
        models: line.models.into_iter().map(Into::into).collect(),
        tokens: line.tokens,
        by_model: line.by_model.map(|models| {
            models
                .into_iter()
                .map(|(name, tokens)| kit::usage::ModelTokens {
                    name: name.into(),
                    tokens,
                })
                .collect()
        }),
        why: line.why.map(Into::into),
    }
}

/// The kit's brand of the same name as one of the window's (`GitHub`, `ClaudeCode`).
pub fn brand(name: &str) -> Option<kit::Brand> {
    kit::Brand::ALL
        .into_iter()
        .find(|brand| format!("{brand:?}") == name)
}

fn px(size: Option<f64>) -> Option<f32> {
    size.map(|size| size as f32)
}

/// A screenshot, as the kit draws it and opens it in the lightbox.
pub fn image(shot: &Shot) -> ImageRef {
    ImageRef {
        name: shot.name.clone().into(),
        meta: shot.meta.clone().map(Into::into),
        src: shot.src.clone().map(Into::into),
        original: shot.src.clone().map(Into::into),
        thumb: shot.thumb.clone().map(Into::into),
        width: px(shot.width),
        height: px(shot.height),
        status: shot.status.map(|status| match status {
            ShotStatus::Failed => ImageStatus::Failed,
        }),
        ..ImageRef::default()
    }
}

/// A screenshot of a report's evidence.
pub fn evidence_image(shot: &EvidenceShot) -> ImageRef {
    ImageRef {
        name: shot.name.clone().into(),
        alt: Some(shot.alt.clone().into()),
        animated: shot.animated,
        ..image(&shot.shot)
    }
}

/// What was sent with a message, as the kit's You draws it.
pub fn attachment(one: MessageAttachment) -> KitAttachment {
    KitAttachment {
        id: one.id.into(),
        kind: match one.kind {
            AttachmentKind::Image => kit::AttachmentKind::Image,
            AttachmentKind::File => kit::AttachmentKind::File,
            AttachmentKind::Folder => kit::AttachmentKind::Folder,
            AttachmentKind::Paste => kit::AttachmentKind::Paste,
        },
        name: one.name.into(),
        meta: Some(one.meta.into()),
        opens: Some(one.opens),
        alt: None,
        src: one.src.map(Into::into),
        original: one.original.map(Into::into),
        thumb: one.thumb.map(Into::into),
        width: px(one.width),
        height: px(one.height),
    }
}

/// A piece of a report's evidence, as the line of what was checked reads it.
pub fn checked(piece: &EvidencePiece) -> althar_kit_reads::checked::EvidencePiece {
    use althar_kit_reads::checked::PieceForm;
    althar_kit_reads::checked::EvidencePiece {
        id: piece.id.clone().into(),
        caption: piece.caption.clone(),
        form: match &piece.form {
            Form::Picture { .. } => PieceForm::Picture {},
            Form::Output {
                lines,
                command,
                exit,
                ..
            } => PieceForm::Output {
                command: command.clone(),
                exit: exit.map(|exit| exit as i64),
                lines: lines.clone(),
            },
            Form::Note { text } => PieceForm::Note { text: text.clone() },
        },
    }
}
