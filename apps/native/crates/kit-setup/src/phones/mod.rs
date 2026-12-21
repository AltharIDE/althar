//! `setup/Phones`: the phones a workspace has paired, how each is listed and what it may approve, and pairing a new
//! one (a QR, the workspace's print, a code to paste).

mod pair_phone;
mod phone_approval;
mod phone_list;
mod print;
mod qr;

pub use pair_phone::{
    PairLayout, PairPhone, PairPhoneProps, PairPhoneState, minutes_left, qr, seed_of_code,
    workspace_print,
};
pub use phone_approval::{PhoneApproval, PhoneApprovalActions, StopApprovals, phone_approval_part};
pub use phone_list::{PairPhoneTile, PairedPhone, PhoneList, PhoneListProps, RemovePhone};
pub use print::{Dot, print_dots, print_seed, words_of};
pub use qr::{QrMatrix, qr_of, qr_path};
