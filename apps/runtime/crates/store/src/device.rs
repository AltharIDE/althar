//! What this computer is called in the words the runtime writes for people (packages/runtime/src/store/words/device.ts):
//! a Mac, a PC with Windows, or a computer with Linux.

/// this Mac, this PC, this computer
pub fn this_device() -> &'static str {
    if cfg!(target_os = "macos") {
        "this Mac"
    } else if cfg!(windows) {
        "this PC"
    } else {
        "this computer"
    }
}
