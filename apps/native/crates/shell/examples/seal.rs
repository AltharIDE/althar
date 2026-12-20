//! Seals or opens a secret with the system's keyring, as the app answers the runtime: for checking, against a real
//! keyring, that what Electron's `safeStorage` sealed opens here and what this seals opens there.
//!
//! ```sh
//! cargo run --release -p althar-shell --example seal -- seal "the token"   # prints the sealed value, in base64
//! cargo run --release -p althar-shell --example seal -- open djEx…         # prints the opened value
//! ```

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kind, value] = args.as_slice() else {
        eprintln!("seal|open VALUE");
        std::process::exit(2);
    };
    let mut keyring = althar_shell::system::sealing::system_keyring(std::path::Path::new("."));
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
