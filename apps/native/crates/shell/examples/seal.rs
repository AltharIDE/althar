//! Seals or opens a secret with the system's keyring, as the app answers the runtime: for checking, against a real
//! keyring, that what Electron's `safeStorage` sealed opens here and what this seals opens there
//! (`scripts/moves/sealing.ts` checks both).
//!
//! ```sh
//! cargo run --release -p althar-shell --example seal -- seal "the token"   # prints the sealed value, in base64
//! cargo run --release -p althar-shell --example seal -- open djEx…         # prints the opened value
//! ```

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (kind, value, folder) = match args.as_slice() {
        [kind, value] => (kind, value, "."),
        // Where Electron keeps its data, whose `Local State` holds Windows' key.
        [kind, value, folder] => (kind, value, folder.as_str()),
        _ => {
            eprintln!("seal|open VALUE [FOLDER]");
            std::process::exit(2);
        }
    };
    let mut keyring = althar_shell::system::sealing::system_keyring(std::path::Path::new(folder));
    let sealed = althar_shell::system::sealing::answer(keyring.as_mut(), kind == "seal", value);
    match sealed.value {
        Some(value) => println!("{}", value.0),
        None => {
            eprintln!(
                "{:?} keyring={} unreadable={}",
                sealed.error, sealed.keyring, sealed.unreadable
            );
            std::process::exit(1);
        }
    }
}
