use std::{env, path::PathBuf};

/// The messages of the worker protocol, from the schema the worker itself is built from.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest")?)
        .join("../../../../packages/worker-protocol/proto");
    let schema = root.join("althar/worker/v1/control.proto");
    println!("cargo:rerun-if-changed={}", schema.display());
    let mut config = prost_build::Config::new();
    config.protoc_executable(protoc_bin_vendored::protoc_bin_path()?);
    config.compile_protos(&[schema], &[root])?;
    Ok(())
}
