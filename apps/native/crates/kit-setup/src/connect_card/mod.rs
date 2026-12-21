//! `setup/ConnectCard`: the card of a walk in to a service, and the parts a step of it is made of.

#[allow(
    clippy::module_inception,
    reason = "the web's ConnectCard.tsx is in ConnectCard/, as the module and its file are named"
)]
mod connect_card;
mod connect_parts;

pub use connect_card::{
    ConnectCard, ConnectCardAlign, ConnectPager, ConnectWayOption, ConnectWays,
};
pub use connect_parts::{
    ConnectActions, ConnectAlign, ConnectCan, ConnectChecks, ConnectClip, ConnectCode,
    ConnectCodeText, ConnectFacts, ConnectFactsRow, ConnectField, ConnectFieldType, ConnectFound,
    ConnectFoundTone, ConnectPermission, ConnectPerms, ConnectPermsText, ConnectRun, ConnectSteps,
    ConnectStepsText, ConnectText, ConnectTone, ConnectWaiting,
};
