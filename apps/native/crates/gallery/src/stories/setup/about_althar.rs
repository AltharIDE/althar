//! `setup/AboutAlthar`: the head of About Althar, and Help improve Althar.

use althar_kit_setup::{AboutHeader, HelpImprove};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use super::setting_parts::heading_level;
use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/AboutAlthar/AboutAlthar.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "AboutHeader", about_header);
    registry.component(MODULE, "HelpImprove", help_improve);
}

fn about_header(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut header = AboutHeader::new(props.id()).checking(props.bool("checking"));
    if let Some(version) = props.str("version") {
        header = header.version(version.to_owned());
    }
    if let Some(update) = props.node("update") {
        header = header.update(update);
    }
    if let Some(url) = props.str("website") {
        header = header.website(url.to_owned());
    }
    if let Some(url) = props.str("notes") {
        header = header.notes(url.to_owned());
    }
    if let Some(url) = props.str("community") {
        header = header.community(url.to_owned());
    }
    if let Some(heard) = props.handler("onNotes") {
        header = header.on_notes(move |_, _| heard.call(()));
    }
    if let Some(heard) = props.handler("onLicences") {
        header = header.on_licences(move |_, _| heard.call(()));
    }
    if let Some(heard) = props.handler("onReport") {
        header = header.on_report(move |_, _| heard.call(()));
    }
    if let Some(heard) = props.handler("onCheck") {
        header = header.on_check(move |_, _| heard.call(()));
    }
    header.into_any_element()
}

fn help_improve(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut help = HelpImprove::new(props.id(), props.bool("usage"), props.bool("crashes"))
        .do_not_track(props.bool("doNotTrack"));
    if let Some(level) = props.get::<u8>("headingLevel") {
        help = help.heading_level(heading_level(level));
    }
    if let Some(heard) = props.handler("onUsage") {
        help = help.on_usage(move |on, _, _| heard.call(on));
    }
    if let Some(heard) = props.handler("onCrashes") {
        help = help.on_crashes(move |on, _, _| heard.call(on));
    }
    help.into_any_element()
}
