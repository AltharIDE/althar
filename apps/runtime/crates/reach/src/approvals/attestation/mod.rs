//! What a phone's attestation proves of its approval key (packages/runtime/src/api/clients/attestation.ts; ADR-119, "The
//! approval key on each phone"): where the key lives and what unlocks each signature. Each platform's is checked to its own
//! roots, pinned here so enrollment works offline: Android's key attestation to Google's ([`android`]), and Apple's App
//! Attest to Apple's ([`apple`]).

pub mod android;
pub mod apple;
pub(super) mod cbor;
mod der;
pub mod revocations;
mod x509;

use althar_kit::clock::{SharedClock, iso_of_millis};
use althar_record::fields;
use althar_record::json::Json;
use base64::Engine;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use der::Unread;
use revocations::Revocations;

pub use x509::PublicKey;

/// Where an approval key lives, as its attestation shows it. One in software is refused by each platform's own check, so none
/// is ever said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalKeyProtection {
    Strongbox,
    Tee,
    SecureEnclave,
}

impl ApprovalKeyProtection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Strongbox => "strongbox",
            Self::Tee => "tee",
            Self::SecureEnclave => "secure_enclave",
        }
    }
}

/// What unlocks each of its signatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unlock {
    Biometric,
    Passcode,
}

impl Unlock {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Biometric => "biometric",
            Self::Passcode => "passcode",
        }
    }
}

/// The phone's platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Ios,
    Android,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ios => "ios",
            Self::Android => "android",
        }
    }
}

/// Why an attestation isn't taken: it doesn't verify, or it shows a key the workspace doesn't take, as one in software, an
/// unlocked bootloader or a development build on a production workspace (`weak`); and in what words the log says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused {
    pub weak: bool,
    pub because: &'static str,
}

impl Refused {
    fn invalid(because: &'static str) -> Self {
        Self {
            weak: false,
            because,
        }
    }

    fn weak(because: &'static str) -> Self {
        Self {
            weak: true,
            because,
        }
    }

    /// `invalid`, or `weak`.
    pub fn why(&self) -> &'static str {
        if self.weak { "weak" } else { "invalid" }
    }
}

/// What the phone sent that doesn't read, as DER, CBOR or UTF-8, proves nothing.
impl From<Unread> for Refused {
    fn from(Unread(because): Unread) -> Self {
        Self::invalid(because)
    }
}

/// What a phone's attestation says of its approval key: where it lives, what unlocks it, and what was read, to keep.
#[derive(Clone, Debug)]
pub struct Attested {
    pub protection: ApprovalKeyProtection,
    pub unlock: Unlock,
    pub summary: Json,
}

/// What is checked: the attestation as the phone sent it, the key it attests (P-256, SubjectPublicKeyInfo in DER), the
/// enrollment's nonce it answers, each as base64url, and what the phone says unlocks the key.
#[derive(Clone, Copy, Debug)]
pub struct Given<'a> {
    pub platform: Platform,
    pub attestation: &'a [String],
    pub public_key: &'a str,
    pub nonce: &'a str,
    pub unlock: Option<Unlock>,
}

/// Althar's phone app, as each platform names it.
pub const ALTHAR_APPLE_APP_ID: &str = "59A9XM7G7P.dev.althar.mobile";
pub const ALTHAR_ANDROID_PACKAGE: &str = "dev.althar.mobile";

/// base64url as Node's own reader takes it: whatever its last bits, and padded or not.
pub(super) const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &URL_SAFE,
    GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The bytes of what a phone sent as base64url, where nothing depends on its being said one way.
pub(super) fn lenient(text: &str) -> Option<Vec<u8>> {
    LENIENT.decode(text).ok()
}

/// The bytes of base64url, as long as it is said the one way it can be.
pub(super) fn exact(text: &str) -> Option<Vec<u8>> {
    crate::encoded::bytes(text)
}

/// What checks a phone's attestation.
pub struct Verifier {
    android: android::Expected,
    apple: apple::Expected,
    revocations: Option<Revocations>,
    clock: SharedClock,
}

impl Verifier {
    /// The workspace's own, to Althar's phone app and the platforms' own roots. A development build of the iPhone app is taken only by a workspace that runs as `development`.
    /// Without `revocations`, Google's list of the keys it no longer vouches for isn't read.
    pub fn new(clock: SharedClock, development: bool, revocations: Option<Revocations>) -> Self {
        Self {
            android: android::Expected {
                package: ALTHAR_ANDROID_PACKAGE.to_owned(),
                signers: Vec::new(),
                roots: android::GOOGLE_ROOTS.map(<[u8]>::to_vec).to_vec(),
            },
            apple: apple::Expected {
                app_id: ALTHAR_APPLE_APP_ID.to_owned(),
                development,
                root: apple::APPLE_ROOT.to_vec(),
            },
            revocations,
            clock,
        }
    }

    /// One whose Android chains end in `root` alone, a certificate's DER, in Google's place: a harness's.
    pub fn pinning(mut self, root: Vec<u8>) -> Self {
        self.android.roots = vec![root];
        self
    }

    /// An enrollment is coming: what is read from the network beside the roots is read again where it is old, unwaited.
    pub fn freshen(&self) {
        if let Some(revocations) = &self.revocations {
            revocations.freshen();
        }
    }

    /// What an attestation proves of the approval key, or why it isn't taken, which the log says too.
    pub fn verify(&self, given: &Given<'_>) -> Result<Attested, Refused> {
        let checked = match given.platform {
            Platform::Android => self.android(given),
            Platform::Ios => self.apple(given),
        };
        checked.inspect_err(|refused| {
            tracing::warn!(
                platform = given.platform.as_str(),
                why = refused.why(),
                because = refused.because,
                "An approval key’s attestation was refused"
            );
        })
    }

    fn android(&self, given: &Given<'_>) -> Result<Attested, Refused> {
        let (public_key, nonce) = key_and_nonce(given)?;
        let parts = given.attestation.iter().map(|part| lenient(part));
        let chain = parts.collect::<Option<Vec<_>>>().ok_or(UNSAID)?;
        let now = self.clock.now_millis();
        let mut checked = android::verify(&chain, &public_key, &nonce, now, &self.android)?;
        // Google's list, as last read: a chain of a key Google no longer vouches for is no proof.
        let listed = self.revocations.as_ref();
        let listed = listed.map(|list| list.revoked(&checked.serials));
        let listed = listed.unwrap_or_default();
        if !listed.revoked.is_empty() {
            tracing::warn!(revoked = listed.revoked.join(", "), "Google revoked a key");
            return Err(Refused::invalid("Google revoked a key of its chain"));
        }
        let read_at = listed
            .read_at
            .map_or(Json::Null, |at| iso_of_millis(at).into());
        (checked.summary).set_before("revocationsReadAt", read_at, &[]);
        Ok(Attested {
            protection: checked.protection,
            unlock: checked.unlock,
            summary: checked.summary,
        })
    }

    fn apple(&self, given: &Given<'_>) -> Result<Attested, Refused> {
        let (public_key, nonce) = key_and_nonce(given)?;
        // The App Attest key's id, and its attestation object (contracts: `appAttestation`).
        let [key_id, object] = given.attestation else {
            return Err(Refused::invalid(
                "Not an App Attest key and its attestation",
            ));
        };
        let (key_id, object) = (
            lenient(key_id).ok_or(UNSAID)?,
            lenient(object).ok_or(UNSAID)?,
        );
        let client_data = apple::client_data(&public_key, &nonce);
        let now = self.clock.now_millis();
        let checked = apple::verify(&key_id, &object, &client_data, now, &self.apple)?;
        // App Attest vouches for the app alone: where the key is, and what unlocks it, is the app's word. Where the app says
        // nothing of what unlocks it, it is taken as the weaker, the passcode.
        Ok(Attested {
            protection: ApprovalKeyProtection::SecureEnclave,
            unlock: given.unlock.unwrap_or(Unlock::Passcode),
            summary: fields! {
                "platform" => "ios",
                "appAttest" => checked.environment,
                "credential" => checked.serial,
                "keyAttested" => false,
            },
        })
    }
}

const UNSAID: Refused = Refused {
    weak: false,
    because: "It is not base64url",
};

fn key_and_nonce(given: &Given<'_>) -> Result<(Vec<u8>, Vec<u8>), Refused> {
    (exact(given.public_key).zip(exact(given.nonce)))
        .ok_or(Refused::invalid("Not a key, or not a nonce"))
}

#[cfg(test)]
mod tests;
