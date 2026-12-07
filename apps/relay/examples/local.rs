//! `cargo run -p althar-relay --example local -- <folder>`: everything a relay node needs to run on this machine,
//! made fresh in `<folder>`. A certificate authority and the link's certificate, a trust root and a pass-signing key,
//! a signed trust bundle that lasts a week, a pass for a new home with that home's relay key, and `relay.toml`.
//! Nothing here is for production: the keys sit in the folder beside the configuration.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use althar_relay::{canonical::canonical, keys, time::Clock, time::SystemClock};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use ring::{
    rand::{SecureRandom, SystemRandom},
    signature::{Ed25519KeyPair, KeyPair as _},
};
use serde_json::{Value, json};

const DOMAIN: &str = "relay.test";
const REGION: &str = "eu";

/// A fresh Ed25519 key: its seed and public key, both in unpadded base64url.
fn key() -> Result<(String, String), Box<dyn Error>> {
    let mut seed = [0u8; 32];
    SystemRandom::new()
        .fill(&mut seed)
        .map_err(|_| "no randomness")?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| "a key")?;
    Ok((
        keys::encode(&seed),
        keys::encode(pair.public_key().as_ref()),
    ))
}

fn sign(seed: &str, message: &[u8]) -> Result<String, Box<dyn Error>> {
    let seed = keys::decode(seed).ok_or("a seed")?;
    let pair = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| "a key")?;
    Ok(keys::encode(pair.sign(message).as_ref()))
}

fn signed(domain: &str, body: &Value, seed: &str) -> Result<String, Box<dyn Error>> {
    sign(seed, format!("{domain}{}", canonical(body)).as_bytes())
}

fn write(folder: &Path, name: &str, contents: impl AsRef<[u8]>) -> Result<PathBuf, Box<dyn Error>> {
    let path = folder.join(name);
    fs::write(&path, contents)?;
    Ok(path)
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("Usage: cargo run -p althar-relay --example local -- <folder>")?,
    );
    fs::create_dir_all(&folder)?;

    // The link's certificate, from an authority of its own that a home trusts for the test.
    let authority_key = KeyPair::generate()?;
    let mut authority = CertificateParams::new(Vec::<String>::new())?;
    authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    authority.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    authority
        .distinguished_name
        .push(DnType::CommonName, "Althar relay local CA");
    let authority_certificate = authority.self_signed(&authority_key)?;
    let link_key = KeyPair::generate()?;
    let link = CertificateParams::new(vec![format!("link.{REGION}.{DOMAIN}")])?
        .signed_by(&link_key, &Issuer::from_params(&authority, &authority_key))?;
    write(&folder, "ca.pem", authority_certificate.pem())?;
    write(&folder, "link.pem", link.pem())?;
    write(&folder, "link.key", link_key.serialize_pem())?;

    // Trust: a root, a pass-signing key it vouches for, and a bundle lasting a week.
    let now = SystemClock.now();
    let (root_seed, root_public) = key()?;
    let (signing_seed, signing_public) = key()?;
    let kid = keys::random_id("rk_").ok_or("no randomness")?;
    let bundle = json!({
        "v": 1,
        "seq": 1,
        "issuedAt": now.to_string(),
        "expiresAt": now.add_millis(7 * 24 * 3_600_000).to_string(),
        "keys": [{
            "kid": kid,
            "key": signing_public,
            "from": now.add_millis(-3_600_000).to_string(),
            "until": now.add_millis(30 * 24 * 3_600_000).to_string(),
        }],
        "revoked": {"homes": [], "serials": []},
    });
    let sig = signed("althar.relay-trust.v1\n", &bundle, &root_seed)?;
    write(
        &folder,
        "trust.json",
        json!({"bundle": bundle, "sig": sig}).to_string(),
    )?;

    // A home: its relay key, and a pass for it lasting 72 hours.
    let (home_seed, home_public) = key()?;
    let home = keys::random_id("home_").ok_or("no randomness")?;
    let pass = json!({
        "v": 1,
        "home": home,
        "key": home_public,
        "owner": {"kind": "person", "id": keys::random_id("act_").ok_or("no randomness")?},
        "regions": [REGION],
        "serial": "1",
        "issuedAt": now.to_string(),
        "notBefore": now.add_millis(-300_000).to_string(),
        "notAfter": now.add_millis(72 * 3_600_000).to_string(),
    });
    let sig = signed("althar.relay-pass.v1\n", &pass, &signing_seed)?;
    write(
        &folder,
        "home.json",
        serde_json::to_string_pretty(&json!({
            "pass": {"pass": pass, "kid": kid, "sig": sig},
            "relayKeySeed": home_seed,
            "linkName": format!("link.{REGION}.{DOMAIN}"),
            "homeName": format!("h-{}.{REGION}.{DOMAIN}", home.trim_start_matches("home_")),
        }))?,
    )?;

    let config = format!(
        r#"# A relay node on this machine, for trying it out. See apps/relay/README.md.
domain = "{DOMAIN}"
region = "{REGION}"
node = "{REGION}-1"
proxy_protocol = "off"

[listen]
public = "127.0.0.1:4443"
admin = "127.0.0.1:9090"

[tls]
certificate = "link.pem"
key = "link.key"

[trust]
root = "{root_public}"
state = "trust.json"

[log]
format = "text"
level = "info"
client_addresses = true
"#
    );
    let path = write(&folder, "relay.toml", config)?;
    println!("Wrote a node's configuration to {}.", path.display());
    println!(
        "Run it:   cargo run -p althar-relay -- --config {}",
        path.display()
    );
    println!("Check it: curl http://127.0.0.1:9090/readyz");
    println!(
        "A home's pass and relay key are in {}.",
        folder.join("home.json").display()
    );
    Ok(())
}
