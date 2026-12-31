//! Android's key attestation of a phone's approval key (packages/runtime/src/api/clients/androidAttestation.ts), checked as
//! Google's guide says (developer.android.com/privacy-and-security/security-key-attestation): the chain the Keystore gave
//! with the key, leaf first, each certificate signed by the next, the last one Google's root; then what the leaf's
//! KeyDescription says of the key, read from what the secure hardware enforces. The workspace reads the key's policy from the
//! chain, never from the app: where it lives, that every signature needs the person's face, finger or screen lock, that it
//! was made there for this enrollment, by Althar's app, on a phone whose bootloader is locked and whose system verified.

use althar_record::fields;
use althar_record::json::Json;

use super::der::{self, Der, ENUMERATED, INTEGER, NULL, Read, Unread, there};
use super::x509::{Certificate, PublicKey};
use super::{ApprovalKeyProtection, Refused, Unlock};
use crate::encoded::hex;

/// Google's hardware attestation roots, pinned: their keys, as only the key is what a chain must end in. As listed on
/// 20 Dec 2026 under "Root certificates" in the guide above, and at https://android.googleapis.com/attestation/root. The RSA
/// root has the key of every RSA root Google has issued since 2016, so chains to the older ones end in it too. The ECDSA P-384
/// root (Key Attestation CA1, 2025) signs newer phones' chains. Google's third, an ML-DSA-87 root, signs chains of
/// post-quantum keys alone, never a P-256 key's.
pub const GOOGLE_ROOTS: [&[u8]; 2] = [
    include_bytes!("roots/google-rsa.der"),
    include_bytes!("roots/google-p384.der"),
];

/// The KeyDescription extension, on the key's own certificate alone.
const KEY_DESCRIPTION: &str = "1.3.6.1.4.1.11129.2.1.17";
/// A subject's serial number attribute, which names a chain's certificates where the phone's maker provisioned them.
const SERIAL_NUMBER: &str = "2.5.4.5";

/// The tags of an authorization list read here (the guide's schema, and KeyMint's Tag.aidl).
mod tag {
    pub const PURPOSE: u32 = 1;
    pub const ALGORITHM: u32 = 2;
    pub const KEY_SIZE: u32 = 3;
    pub const EC_CURVE: u32 = 10;
    pub const NO_AUTH_REQUIRED: u32 = 503;
    pub const USER_AUTH_TYPE: u32 = 504;
    pub const AUTH_TIMEOUT: u32 = 505;
    pub const UNLOCKED_DEVICE_REQUIRED: u32 = 509;
    pub const ORIGIN: u32 = 702;
    pub const ROOT_OF_TRUST: u32 = 704;
    pub const OS_VERSION: u32 = 705;
    pub const OS_PATCH_LEVEL: u32 = 706;
    pub const APPLICATION_ID: u32 = 709;
}

const SIGN: i64 = 2;
const EC: i64 = 3;
const P_256: i64 = 1;
const GENERATED: i64 = 0;
/// HardwareAuthenticatorType's bits: the screen lock's PIN, pattern or password, and a class 3 face or finger.
const PASSWORD: i64 = 1;
const BIOMETRIC: i64 = 2;
const VERIFIED: i64 = 0;
const SOFTWARE: i64 = 0;
const STRONGBOX: i64 = 2;

/// What the workspace expects of an approval key's attestation: Althar's app, signed as it is, and the roots it ends in.
#[derive(Clone, Debug)]
pub struct Expected {
    pub package: String,
    /// SHA-256 digests, in lower-case hexadecimal, of a certificate that signs the app; any, where none is given.
    pub signers: Vec<String>,
    /// Each root, a certificate's DER.
    pub roots: Vec<Vec<u8>>,
}

/// What a chain proved, and the serial numbers of its certificates, which Google's revocation list is keyed by.
#[derive(Clone, Debug)]
pub struct Attested {
    pub protection: ApprovalKeyProtection,
    pub unlock: Unlock,
    pub summary: Json,
    pub serials: Vec<String>,
}

/// One authorization list, its values by tag.
struct Authorizations<'a>(Vec<(u32, Der<'a>)>);

impl<'a> Authorizations<'a> {
    fn read(list: Option<&Der<'a>>) -> Read<Self> {
        let mut read: Vec<(u32, Der<'a>)> = Vec::new();
        for entry in there(list)?.sequence()? {
            // Each is `[tag] EXPLICIT`, and none comes twice: a second one could say otherwise of the same thing.
            if entry.class != der::CONTEXT || !entry.constructed {
                return Err(Unread("An authorization that is not tagged"));
            }
            if read.iter().any(|(tag, _)| *tag == entry.tag) {
                return Err(Unread("An authorization comes twice"));
            }
            read.push((entry.tag, entry.only()?));
        }
        Ok(Self(read))
    }

    fn get(&self, tag: u32) -> Option<&Der<'a>> {
        self.0
            .iter()
            .find(|(there, _)| *there == tag)
            .map(|(_, value)| value)
    }

    fn integer(&self, tag: u32) -> Read<Option<i64>> {
        self.get(tag)
            .map(|value| value.integer(INTEGER))
            .transpose()
    }

    /// Whether it says something that says nothing more than that it is so.
    fn has(&self, tag: u32) -> Read<bool> {
        Ok(self
            .get(tag)
            .map(|value| value.expect(NULL))
            .transpose()?
            .is_some())
    }
}

/// What a KeyDescription says, as read here.
struct Described<'a> {
    attestation_version: i64,
    /// Where the attestation was made, and where the key lives: 0 Software, 1 TrustedEnvironment, 2 StrongBox.
    levels: [i64; 2],
    key_mint_version: i64,
    challenge: &'a [u8],
    software: Authorizations<'a>,
    hardware: Authorizations<'a>,
}

impl<'a> Described<'a> {
    fn read(description: &Der<'a>) -> Read<Self> {
        // Its first eight fields, in every version since the first; a later one may add more after them.
        let fields = description.sequence()?;
        let integer = |at: usize, tag: u32| there(fields.get(at))?.integer(tag);
        Ok(Self {
            attestation_version: integer(0, INTEGER)?,
            levels: [integer(1, ENUMERATED)?, integer(3, ENUMERATED)?],
            key_mint_version: integer(2, INTEGER)?,
            challenge: there(fields.get(4))?.octets()?,
            software: Authorizations::read(fields.get(6))?,
            hardware: Authorizations::read(fields.get(7))?,
        })
    }
}

/// The app that asked for the key: its packages, and the digests of the certificates it is signed with.
fn application(named: &Der<'_>) -> Read<(Vec<String>, Vec<String>)> {
    let fields = der::read(named.octets()?)?.sequence()?;
    let package = |info: &Der<'_>| {
        let name = there(info.sequence()?.first())?.octets()?;
        let name = std::str::from_utf8(name).map_err(|_| Unread("Not UTF-8"))?;
        Ok(name.to_owned())
    };
    let packages = there(fields.first())?.set()?;
    let signers = there(fields.get(1))?.set()?;
    Ok((
        packages.iter().map(package).collect::<Read<_>>()?,
        (signers.iter())
            .map(|digest| digest.octets().map(hex))
            .collect::<Read<_>>()?,
    ))
}

/// A chain read, each certificate signed by the next and the last ending in a root given, with what its key's says of it.
fn chain<'a>(
    chain: &'a [Vec<u8>],
    roots: &[Vec<u8>],
    now: i64,
) -> Result<(Vec<Certificate<'a>>, Described<'a>), Refused> {
    let invalid = |because| Err(Refused::invalid(because));
    // The key's, its attestation key's, at least one authority's, and the root.
    if chain.len() < 3 {
        return invalid("The chain is too short");
    }
    let certificates = chain.iter().map(|one| Certificate::read(one));
    let certificates = certificates.collect::<Read<Vec<_>>>()?;
    let [leaf, between @ .., last] = certificates.as_slice() else {
        return invalid("The chain is too short");
    };
    let pins = roots.iter().map(|root| Certificate::read(root));
    let pins = pins.collect::<Read<Vec<_>>>()?;
    let pinned = pins.iter().any(|root| root.public_key == last.public_key);
    let root_key = PublicKey::read(last.public_key);
    if !pinned || !root_key.is_some_and(|key| last.signed_with(&key)) {
        return invalid("The chain does not end in a root of Google’s");
    }
    let signed = |pair: &[Certificate<'_>]| {
        PublicKey::read(pair[1].public_key).is_some_and(|issuer| pair[0].signed_with(&issuer))
    };
    if !certificates.windows(2).all(signed) {
        return invalid("The chain is broken");
    }
    // The phone's maker provisioned it where the certificate under the root names a serial number; else Google did, over the
    // network (Remote Key Provisioning). A maker's can't be replaced on the phone, so Google trusts them past their dates,
    // unless revoked; a provisioned one's dates are short on purpose, and are kept to. The key's own certificate's dates are
    // the phone's to write, so they say nothing (as Google's own verifier reads them).
    let factory = is_factory(&certificates);
    for certificate in between {
        if now < certificate.not_before {
            return invalid("A certificate of the chain is not valid yet");
        }
        if now > certificate.not_after && !factory {
            return invalid("A certificate of the chain has expired");
        }
    }
    // Only the first KeyDescription from the root down is the hardware's: one anywhere else is someone extending the chain.
    let above = &certificates[1..];
    let extension = leaf.extension(KEY_DESCRIPTION)?;
    let extended = above.iter().any(|one| one.has_extension(KEY_DESCRIPTION));
    let Some(extension) = extension.filter(|_| !extended) else {
        return invalid("The key’s certificate is not where its description is");
    };
    let description = Described::read(&extension)?;
    Ok((certificates, description))
}

/// Whether the phone's maker provisioned the chain, rather than Google over the network.
fn is_factory(certificates: &[Certificate<'_>]) -> bool {
    let under = certificates.iter().rev().nth(1);
    under.is_some_and(|one| one.subject_attributes.iter().any(|id| id == SERIAL_NUMBER))
}

/// Whether two SubjectPublicKeyInfos are one P-256 key, however each was written.
fn is_same_key(one: &[u8], other: &[u8]) -> bool {
    match (PublicKey::read(one), PublicKey::read(other)) {
        (Some(one), Some(other)) => one == other,
        _ => false,
    }
}

/// Checks a phone's chain for its approval key (`public_key`, SPKI DER) made for an enrollment (`nonce`'s bytes, its
/// attestation challenge): what it proves of the key, or why it isn't taken.
pub fn verify(
    given: &[Vec<u8>],
    public_key: &[u8],
    nonce: &[u8],
    now: i64,
    expected: &Expected,
) -> Result<Attested, Refused> {
    let invalid = |because| Err(Refused::invalid(because));
    let weak = |because| Err(Refused::weak(because));
    let (certificates, description) = chain(given, &expected.roots, now)?;
    if !is_same_key(certificates[0].public_key, public_key) {
        return invalid("The chain attests another key");
    }
    if description.challenge != nonce {
        return invalid("The chain answers another enrollment");
    }
    let (hardware, software) = (&description.hardware, &description.software);
    // The keystore names the app that asked for the key; the system, verified as it booted, vouches for it.
    let named = hardware
        .get(tag::APPLICATION_ID)
        .or_else(|| software.get(tag::APPLICATION_ID));
    let Some(named) = named else {
        return invalid("The chain names no app");
    };
    let (packages, signers) = application(named)?;
    if packages != [expected.package.as_str()] {
        return invalid("Another app made the key");
    }
    if !expected.signers.is_empty()
        && !signers
            .iter()
            .any(|signer| expected.signers.contains(signer))
    {
        return invalid("The app is not signed as Althar’s is");
    }
    let levels = description.levels;
    if levels
        .iter()
        .any(|level| !(SOFTWARE..=STRONGBOX).contains(level))
    {
        return invalid("An unknown security level");
    }
    if levels.contains(&SOFTWARE) {
        return weak("The key is in software");
    }
    // What the hardware enforces alone counts: a P-256 key that signs, made in it, never imported.
    let is_p256 = match hardware.integer(tag::EC_CURVE)? {
        Some(curve) => curve == P_256,
        None => hardware.integer(tag::KEY_SIZE)? == Some(256),
    };
    let purposes = match hardware.get(tag::PURPOSE) {
        Some(purposes) => (purposes.set()?.iter())
            .map(|purpose| purpose.integer(INTEGER))
            .collect::<Read<Vec<_>>>()?,
        None => Vec::new(),
    };
    if hardware.integer(tag::ALGORITHM)? != Some(EC) || !is_p256 || !purposes.contains(&SIGN) {
        return invalid("Not a P-256 signing key");
    }
    if hardware.integer(tag::ORIGIN)? != Some(GENERATED) {
        return weak("The key was not made in the hardware");
    }
    // Every signature needs the person: no key usable without them, and none for a while after an unlock.
    if hardware.has(tag::NO_AUTH_REQUIRED)? || software.has(tag::NO_AUTH_REQUIRED)? {
        return weak("The key needs no unlock");
    }
    let Some(types) = hardware.integer(tag::USER_AUTH_TYPE)? else {
        return weak("The hardware enforces no unlock");
    };
    if hardware
        .integer(tag::AUTH_TIMEOUT)?
        .is_some_and(|timeout| timeout > 0)
    {
        return weak("An unlock lasts for more than one signature");
    }
    // A key the screen lock unlocks is as strong as the screen lock, whether or not a face or finger also does.
    let unlock = if types & PASSWORD != 0 {
        Unlock::Passcode
    } else if types & BIOMETRIC != 0 {
        Unlock::Biometric
    } else {
        return weak("An unlock of an unknown kind");
    };
    let Some(root_of_trust) = hardware.get(tag::ROOT_OF_TRUST) else {
        return weak("The chain says nothing of how the phone booted");
    };
    let root_of_trust = root_of_trust.sequence()?;
    let is_locked = there(root_of_trust.get(1))?.boolean()?;
    if !is_locked || there(root_of_trust.get(2))?.integer(ENUMERATED)? != VERIFIED {
        return weak("The phone’s bootloader is unlocked, or its system unverified");
    }
    let protection = if levels == [STRONGBOX; 2] {
        ApprovalKeyProtection::Strongbox
    } else {
        ApprovalKeyProtection::Tee
    };
    let provisioning = if is_factory(&certificates) {
        "factory"
    } else {
        "remote"
    };
    let boot_key = hex(there(root_of_trust.first())?.octets()?);
    let unlocked = hardware.has(tag::UNLOCKED_DEVICE_REQUIRED)?
        || software.has(tag::UNLOCKED_DEVICE_REQUIRED)?;
    Ok(Attested {
        protection,
        unlock,
        serials: certificates.iter().map(|one| one.serial.clone()).collect(),
        summary: fields! {
            "platform" => "android",
            "attestationVersion" => description.attestation_version,
            "keyMintVersion" => description.key_mint_version,
            "securityLevel" => protection.as_str(),
            "provisioning" => provisioning,
            "verifiedBootKey" => boot_key,
            "osVersion" if hardware.integer(tag::OS_VERSION)?,
            "osPatchLevel" if hardware.integer(tag::OS_PATCH_LEVEL)?,
            "unlockedDeviceRequired" => unlocked,
            "package" => expected.package.as_str(),
            "signers" => Json::List(signers.into_iter().map(Json::from).collect()),
        },
    })
}
