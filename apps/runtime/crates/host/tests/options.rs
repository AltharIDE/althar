//! What the host is asked, read as the TypeScript reads it: its vectors (apps/host/tests/vectors/optionsVectors.test.ts).

#![cfg(unix)]

use std::collections::HashMap;

use althar_rt_host::config::options::parse_options;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Vector {
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
    options: Option<Value>,
    refused: Option<String>,
}

#[test]
fn each_is_read_as_the_typescript_reads_it() {
    let vectors: Vec<Vector> = serde_json::from_str(include_str!("vectors/options.json")).unwrap();
    assert!(vectors.len() > 2_000);
    let here = std::env::current_dir().unwrap();
    let here = here.to_str().unwrap();
    for vector in vectors {
        let said = parse_options(
            &vector.args,
            |name| vector.env.get(name).cloned(),
            "/home/host-owner",
        );
        match said {
            Ok(options) => {
                let options = serde_json::to_string(&options).unwrap();
                let options: Value = serde_json::from_str(&options.replace(here, "<cwd>")).unwrap();
                assert_eq!(Some(options), vector.options, "{:?}", vector.args);
            }
            Err(error) => {
                assert_eq!(error.exit_code(), 64);
                assert_eq!(
                    Some(error.message.as_ref()),
                    vector.refused.as_deref(),
                    "{:?}",
                    vector.args
                );
            }
        }
    }
}
