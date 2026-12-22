//! The renderer's `shared/cards`: the cards a thread holds that the person answers (PORTING.md). Each is a view model of
//! what its card shows and sends; what draws them is the kit's (`IssueChanges`, `IssueDraft`, `PushRequest`, `RunCard`,
//! `Running`, `ConnectCard`).

pub mod changes_card;
pub mod draft_card;
pub mod holders;
pub mod push_request_of;
pub mod put_on_host;
#[cfg(feature = "views")]
pub mod put_on_host_view;
pub mod run_of;
