//! Which microphone dictation hears, whether the system lets it, and the speech model on disk, with Remove
//! (`SettingsPage.tsx`'s `DictationSection`).

use std::rc::Rc;

use althar_client::dictation::Permission;
use althar_kit::css::{Module, el};
use althar_kit_setup::{
    DictationModel, DictationPermission, DictationSettings, DictationSettingsProps,
    DictationSettingsText, Microphone, ModelState, SettingGroup,
};
use althar_words::words;
use gpui_kit::{AnyElement, IntoElement, ParentElement as _};

use super::dictation_settings::DictationSettingsModel;
use super::sections_view::failed;
use crate::host::Platform;
use crate::shared::dictation::text::bytes;

static STYLES: Module = Module::new("renderer/features/settings/setting/Settings.module.css");

/// `model` is none where this window can't dictate.
pub fn dictation_section(
    model: Option<&Rc<DictationSettingsModel>>,
    platform: Platform,
) -> AnyElement {
    let t = &words().app.settings.setting;
    let group = SettingGroup::new("dictation", t.dictation);
    let Some(model) = model else {
        return group
            .child(el(&STYLES, "quiet").tag("p").text(t.no_dictation))
            .into_any_element();
    };
    // Nothing is said of it while it is read.
    let Some(now) = model.standing() else {
        return group.into_any_element();
    };
    let on_disk = if now.model.ready {
        now.model.size
    } else {
        now.model.got
    };
    let shown = DictationModel {
        name: now.model_name.into(),
        state: match (now.downloading, now.model.ready, now.model.got) {
            (true, _, _) => ModelState::Downloading,
            (_, true, _) => ModelState::Present,
            (_, _, 0) => ModelState::Absent,
            _ => ModelState::Partial,
        },
        on_disk: bytes(on_disk).into(),
        size: bytes(now.model.size).into(),
        got: Some(bytes(now.model.got).into()),
    };
    let (there, heard) = model.microphones();
    let (choosing, opening, removing) = (model.clone(), model.clone(), model.clone());
    let mut settings = DictationSettings::new(
        "dictation-settings",
        DictationSettingsProps {
            microphones: (there.into_iter())
                .map(|one| Microphone {
                    id: one.id.into(),
                    label: one.label.into(),
                })
                .collect(),
            microphone: heard.map(Into::into),
            // Linux has no such permission to read.
            permission: (platform != Platform::Linux).then_some(match now.microphone {
                Permission::Granted => DictationPermission::Allowed,
                Permission::Ask => DictationPermission::Ask,
                Permission::Denied => DictationPermission::Denied,
            }),
            text: said(platform, &shown),
            model: shown,
            removing: model.removing(),
        },
    )
    .on_microphone(move |id, _, _| choosing.choose(id.as_deref()))
    .on_remove(move |_, _| removing.remove());
    if now.settings {
        settings = settings.on_open_settings(move |_, _| opening.open_settings());
    }
    group
        .child(settings)
        .children(failed("dictation-failed", model.failed(), t.remove_failed))
        .into_any_element()
}

/// The words for this system.
fn said(platform: Platform, model: &DictationModel) -> DictationSettingsText {
    let t = &words().app.conversation.dictation_text;
    let here = match platform {
        Platform::Windows => t.this_pc.to_owned(),
        Platform::Mac => t.this_mac.to_owned(),
        Platform::Linux => crate::shared::words::device().this.to_string(),
    };
    let windows = platform == Platform::Windows;
    DictationSettingsText {
        absent: Some(t.absent(&model.name, &here, &model.size).into()),
        partial: Some(
            t.partial(&model.name, &here, &model.on_disk, &model.size)
                .into(),
        ),
        denied: windows.then(|| t.windows_denied.into()),
        open_settings: windows.then(|| t.open_settings.into()),
    }
}
