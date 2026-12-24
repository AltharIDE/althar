//! How much of each thing the runtime takes, as the contract says it: a window refuses it before it is sent, and says so
//! of what a workspace refused.

/// What a size is said in.
pub const MB: u64 = 1024 * 1024;

/// Images in one message (`MESSAGE_IMAGES.count`).
pub const IMAGES: usize = 10;
/// Bytes in one image, as sent (`MESSAGE_IMAGES.bytes`).
pub const IMAGE_BYTES: u64 = 5 * MB;
/// Files and folders in one message (`MESSAGE_FILES.count`).
pub const FILES: usize = 10;
/// Bytes in one file, or in all of one folder's files (`MESSAGE_FILES.bytes`).
pub const FILE_BYTES: u64 = 50 * MB;
/// Bytes in all of one message's files and folders together (`MESSAGE_FILES.total`).
pub const FILES_BYTES: u64 = 100 * MB;
/// Files in one folder, at every depth (`MESSAGE_FILES.entries`).
pub const FOLDER_ENTRIES: u64 = 2000;
/// Characters in a goal (`GOAL_LENGTH`).
pub const GOAL: usize = 4_000;
