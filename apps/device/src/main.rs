//! `althar-device --set <folder> [--cap <simulators>]`: answers on its pipes until its input ends.

use std::{path::PathBuf, process::ExitCode, sync::Arc};

use althar_device::{devices::Devices, ios::Ios, serve::serve};

const USAGE: &str = "Usage: althar-device --set <folder for its simulators> [--cap <how many run at once>]\n       althar-device --version";
/// One takes about 4 GB, so a Mac of 16 GB runs two beside the person's own work.
const CAP: usize = 2;

#[tokio::main]
async fn main() -> ExitCode {
    let mut set = None;
    let mut cap = Some(CAP);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--set" => set = args.next().map(PathBuf::from),
            "--cap" => {
                cap = args
                    .next()
                    .and_then(|cap| cap.parse().ok())
                    .filter(|cap| *cap > 0)
            }
            "--version" => {
                println!("althar-device {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            _ => cap = None,
        }
    }
    let (Some(set), Some(cap)) = (set.filter(|set| set.is_absolute()), cap) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    if let Err(error) = std::fs::create_dir_all(&set) {
        eprintln!("{}: {error}", set.display());
        return ExitCode::FAILURE;
    }
    // Two would shut down each other's simulators as they start.
    let one = std::fs::File::create(set.join(".althar-device.lock"));
    if let Err(error) = one
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|one| one.try_lock().map_err(|error| error.to_string()))
    {
        eprintln!("{}: another althar-device has it: {error}", set.display());
        return ExitCode::FAILURE;
    }
    let devices = Arc::new(Devices::new(Ios::new(set), cap));
    if let Err(error) = devices.clear().await {
        eprintln!("what ran before: {error}");
    }
    match serve(devices, tokio::io::stdin(), tokio::io::stdout()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
