//! Chromium's OSCrypt, as Electron's `safeStorage` seals with it, so what the Electron app sealed opens here and what
//! this app seals opens there (components/os_crypt in Chromium):
//!
//! - **Linux** `v11`: AES-128-CBC, PKCS#7, an IV of sixteen spaces, with a key made by PBKDF2-HMAC-SHA1 from a password
//!   the keyring keeps for the app (`saltysalt`, one round). `v10` is the same with Chromium's fixed password,
//!   `peanuts`: what it seals with where there is no keyring, which Althar never accepts.
//! - **macOS** `v10`: the same cipher, with the password the Keychain keeps for the app, and 1003 rounds.
//! - **Windows** `v10`: AES-256-GCM with a key the profile's `Local State` keeps sealed by DPAPI (`system::sealing`).
//!
//! Checked against what Electron 44 seals on Linux (the test below holds one), and both ways against a real keyring
//! (`tests/keyring.rs`).

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};

/// Chromium's salt, and its rounds on Linux and on a Mac.
const SALT: &[u8] = b"saltysalt";
pub const LINUX_ROUNDS: u32 = 1;
pub const MAC_ROUNDS: u32 = 1003;
const IV: [u8; 16] = [b' '; 16];

/// What a seal says of itself, by its first three bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Chromium's fixed key on Linux; the Keychain's on a Mac; DPAPI's on Windows.
    V10,
    /// A key from the keyring, on Linux.
    V11,
    /// The Secret portal's key for the app, in a Flatpak.
    V12,
    Other,
}

pub fn format_of(sealed: &[u8]) -> Format {
    match sealed.get(..3) {
        Some(b"v10") => Format::V10,
        Some(b"v11") => Format::V11,
        Some(b"v12") => Format::V12,
        _ => Format::Other,
    }
}

fn sha1(parts: &[&[u8]]) -> [u8; 20] {
    let mut hash = sha1_smol::Sha1::new();
    for part in parts {
        hash.update(part);
    }
    hash.digest().bytes()
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1(&[key]));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner_pad: Vec<u8> = block.iter().map(|byte| byte ^ 0x36).collect();
    let outer_pad: Vec<u8> = block.iter().map(|byte| byte ^ 0x5c).collect();
    let inner = sha1(&[&inner_pad, data]);
    sha1(&[&outer_pad, &inner])
}

/// The AES-128 key Chromium makes from a password: the first block of PBKDF2-HMAC-SHA1, cut to sixteen bytes.
pub fn key_from(password: &[u8], rounds: u32) -> [u8; 16] {
    let mut salted = SALT.to_vec();
    salted.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha1(password, &salted);
    let mut out = u;
    for _ in 1..rounds {
        u = hmac_sha1(password, &u);
        for (byte, more) in out.iter_mut().zip(u) {
            *byte ^= more;
        }
    }
    let mut key = [0u8; 16];
    key.copy_from_slice(&out[..16]);
    key
}

/// Seals `plain` with `key` under `tag` (`v10`, `v11`), as Chromium's `EncryptString` does.
pub fn seal(tag: &[u8; 3], key: &[u8; 16], plain: &[u8]) -> Vec<u8> {
    let cipher = Aes128::new(&Array::from(*key));
    let pad = 16 - plain.len() % 16;
    let mut padded = plain.to_vec();
    padded.extend(std::iter::repeat_n(pad as u8, pad));
    let mut sealed = tag.to_vec();
    let mut previous = IV;
    for chunk in padded.chunks(16) {
        let mut block = [0u8; 16];
        for (at, byte) in block.iter_mut().enumerate() {
            *byte = chunk[at] ^ previous[at];
        }
        let mut block = Array::from(block);
        cipher.encrypt_block(&mut block);
        previous.copy_from_slice(&block);
        sealed.extend_from_slice(&block);
    }
    sealed
}

/// Opens what `seal` sealed, after its three bytes of tag; nothing where the key doesn't open it.
pub fn open(key: &[u8; 16], sealed: &[u8]) -> Option<Vec<u8>> {
    let body = sealed.get(3..)?;
    if body.is_empty() || body.len() % 16 != 0 {
        return None;
    }
    let cipher = Aes128::new(&Array::from(*key));
    let mut plain = Vec::with_capacity(body.len());
    let mut previous = IV;
    for chunk in body.chunks(16) {
        let mut block = [0u8; 16];
        block.copy_from_slice(chunk);
        let mut opened = Array::from(block);
        cipher.decrypt_block(&mut opened);
        plain.extend(
            opened
                .iter()
                .zip(previous)
                .map(|(byte, before)| byte ^ before),
        );
        previous = block;
    }
    let pad = *plain.last()? as usize;
    if pad == 0
        || pad > 16
        || plain.len() < pad
        || !plain[plain.len() - pad..]
            .iter()
            .all(|&byte| byte as usize == pad)
    {
        return None;
    }
    plain.truncate(plain.len() - pad);
    Some(plain)
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    use super::*;

    #[test]
    fn opens_what_electron_sealed_on_linux_with_the_keyrings_password() {
        // Electron 44's safeStorage, as `Althar`, against gnome-keyring: the item it kept ("Chromium Safe Storage",
        // chrome_libsecret_os_crypt_password_v2, application=Althar) and what it sealed of "the token".
        let key = key_from(b"PDvhjyCm/eOIjoXCsEkfgQ==", LINUX_ROUNDS);
        let sealed = STANDARD.decode("djExRPOGOh0EeqrHbiN4HftxWQ==").unwrap();
        assert_eq!(format_of(&sealed), Format::V11);
        assert_eq!(open(&key, &sealed).as_deref(), Some(&b"the token"[..]));
        assert_eq!(seal(b"v11", &key, b"the token"), sealed);
        assert_eq!(open(&key_from(b"another", LINUX_ROUNDS), &sealed), None);
    }

    #[test]
    fn makes_keys_as_pbkdf2_hmac_sha1_does() {
        // RFC 6070's first and second vectors, cut to sixteen bytes.
        assert_eq!(
            key_from_salt(b"password", b"salt", 1),
            [
                0x0c, 0x60, 0xc8, 0x0f, 0x96, 0x1f, 0x0e, 0x71, 0xf3, 0xa9, 0xb5, 0x24, 0xaf, 0x60,
                0x12, 0x06
            ]
        );
        assert_eq!(
            key_from_salt(b"password", b"salt", 2),
            [
                0xea, 0x6c, 0x01, 0x4d, 0xc7, 0x2d, 0x6f, 0x8c, 0xcd, 0x1e, 0xd9, 0x2a, 0xce, 0x1d,
                0x41, 0xf0
            ]
        );
        // Sealed and opened again, of every length round a block.
        let key = key_from(b"peanuts", LINUX_ROUNDS);
        for length in 0..40 {
            let plain = vec![b'x'; length];
            assert_eq!(open(&key, &seal(b"v10", &key, &plain)), Some(plain));
        }
        assert_eq!(format_of(b"v12..."), Format::V12);
        assert_eq!(format_of(b"xx"), Format::Other);
    }

    fn key_from_salt(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 16] {
        let mut salted = salt.to_vec();
        salted.extend_from_slice(&1u32.to_be_bytes());
        let mut u = hmac_sha1(password, &salted);
        let mut out = u;
        for _ in 1..rounds {
            u = hmac_sha1(password, &u);
            for (byte, more) in out.iter_mut().zip(u) {
                *byte ^= more;
            }
        }
        out[..16].try_into().unwrap()
    }
}
