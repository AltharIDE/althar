//! UUIDv7s as Effect makes them (`SecureRandom.uuidV7`, effect/src/internal/uuid.ts), byte for byte given the same
//! random bytes and the same clock: ordered by RFC 9562 §6.2's Method 1, a 42-bit counter in `rand_a` and the top 30
//! bits of `rand_b`, seeded from the random bytes each new millisecond, with the last 32 bits random. Ids are made of
//! them (`IdGenerator`), so the runtimes in TypeScript and in Rust make the same ids from the same seed and clock.

use std::error::Error;
use std::fmt::{self, Display};

/// The latest time a UUIDv7 can hold, 2^48 − 1 ms (in the year 10889): the ordering ends there.
const MAX_TIMESTAMP: i64 = (1 << 48) - 1;

/// The largest the counter can be, 2^42 − 1.
const MAX_COUNTER: u64 = (1 << 42) - 1;

/// Where random bytes come from.
pub trait Random {
    /// Fills `bytes` with random bytes, or says why it can't.
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable>;
}

impl<R: Random + ?Sized> Random for Box<R> {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        (**self).fill(bytes)
    }
}

impl<R: Random + ?Sized> Random for &mut R {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        (**self).fill(bytes)
    }
}

/// Random bytes couldn't be had: the platform's source failed, or a replayed one ran out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomUnavailable {
    /// Why.
    pub why: String,
}

impl Display for RandomUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no random bytes to be had: {}", self.why)
    }
}

impl Error for RandomUnavailable {}

/// The platform's secure randomness, as Effect's `SecureRandom.layerWebCrypto` reads the Web Crypto's.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsRandom;

impl Random for OsRandom {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        getrandom::fill(bytes).map_err(|error| RandomUnavailable {
            why: error.to_string(),
        })
    }
}

/// The bytes it is given, in order, for a test that replays what another made; once they run out, none.
#[derive(Clone, Debug, Default)]
pub struct ReplayRandom {
    bytes: Vec<u8>,
    at: usize,
}

impl ReplayRandom {
    /// Replays `bytes`.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            bytes: bytes.into(),
            at: 0,
        }
    }
}

impl Random for ReplayRandom {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        let end = self.at + bytes.len();
        let Some(next) = self.bytes.get(self.at..end) else {
            return Err(RandomUnavailable {
                why: format!(
                    "{} bytes replayed, and {} more asked for",
                    self.bytes.len(),
                    end - self.bytes.len().min(end)
                ),
            });
        };
        bytes.copy_from_slice(next);
        self.at = end;
        Ok(())
    }
}

/// Bytes from a seed, the same on every computer, for tests and the conformance harness: SplitMix64, each draw of
/// bytes taking as many 64-bit outputs as it needs, each written little-endian, and dropping what is left of the last.
/// The TypeScript draws the same in the domain's tests (packages/domain/tests/values/ids.test.ts).
#[derive(Clone, Debug)]
pub struct SeededRandom {
    state: u64,
}

impl SeededRandom {
    /// Bytes from `seed`.
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

impl Random for SeededRandom {
    fn fill(&mut self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
        for chunk in bytes.chunks_mut(8) {
            let next = self.next().to_le_bytes();
            chunk.copy_from_slice(&next[..chunk.len()]);
        }
        Ok(())
    }
}

/// The ordering of the UUIDv7s one generator makes (Effect's `makeV7Monotonic`): each sorts after the one before, as
/// bytes and as text. Within a millisecond the counter orders them; a clock that goes back keeps the last timestamp; a
/// counter that overflows moves the timestamp on by 1 ms, so it may run a little ahead of the clock.
#[derive(Clone, Debug)]
pub struct UuidV7 {
    last_timestamp: i64,
    counter: u64,
}

impl Default for UuidV7 {
    fn default() -> Self {
        Self::new()
    }
}

impl UuidV7 {
    /// A generator that has made none yet.
    pub const fn new() -> Self {
        Self {
            last_timestamp: -1,
            counter: 0,
        }
    }

    /// The next UUIDv7 at `now_millis`, made of the 16 random bytes `bytes`, as Effect's makes it of the same.
    pub fn next(&mut self, now_millis: i64, mut bytes: [u8; 16]) -> [u8; 16] {
        let timestamp = clamp(now_millis);
        if timestamp > self.last_timestamp {
            self.last_timestamp = timestamp;
            self.counter = seed(&bytes);
        } else if self.counter < MAX_COUNTER {
            // The clock stalled or moved back, so keep the last timestamp.
            self.counter += 1;
        } else {
            self.last_timestamp = (self.last_timestamp + 1).min(MAX_TIMESTAMP);
            self.counter = seed(&bytes);
        }
        let timestamp = self.last_timestamp.to_be_bytes();
        bytes[..6].copy_from_slice(&timestamp[2..]);
        let high = self.counter >> 30;
        let low = self.counter & ((1 << 30) - 1);
        bytes[6] = 0x70 | (high >> 8) as u8;
        bytes[7] = high as u8;
        bytes[8] = 0x80 | (low >> 24) as u8;
        bytes[9] = (low >> 16) as u8;
        bytes[10] = (low >> 8) as u8;
        bytes[11] = low as u8;
        bytes
    }

    #[cfg(test)]
    fn at(last_timestamp: i64, counter: u64) -> Self {
        Self {
            last_timestamp,
            counter,
        }
    }
}

/// A clock's time as a UUIDv7 holds it: none before the epoch, and none past its latest.
fn clamp(millis: i64) -> i64 {
    millis.clamp(0, MAX_TIMESTAMP)
}

/// The counter a new millisecond starts from, of the random bytes, with its top bit clear, so a millisecond has at least
/// 2^41 ids before it overflows.
fn seed(bytes: &[u8; 16]) -> u64 {
    let high = (u64::from(bytes[6] & 0x07) << 8) | u64::from(bytes[7]);
    let low = (u64::from(bytes[8] & 0x3f) << 24)
        | (u64::from(bytes[9]) << 16)
        | (u64::from(bytes[10]) << 8)
        | u64::from(bytes[11]);
    (high << 30) + low
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANDOM: [u8; 16] = [0xff; 16];

    #[test]
    fn seeds_its_counter_from_the_random_bytes_with_the_top_bit_clear() {
        assert_eq!(seed(&RANDOM), (1 << 41) - 1);
        assert_eq!(seed(&[0; 16]), 0);
    }

    #[test]
    fn moves_the_timestamp_on_where_its_counter_overflows() {
        let mut uuid = UuidV7::at(1_000, MAX_COUNTER);
        let next = uuid.next(1_000, [0; 16]);
        assert_eq!(uuid.last_timestamp, 1_001);
        assert_eq!(uuid.counter, 0);
        assert_eq!(&next[..6], &[0, 0, 0, 0, 0x03, 0xe9]);
        assert_eq!(&next[6..12], &[0x70, 0, 0x80, 0, 0, 0]);
    }

    #[test]
    fn stops_at_the_latest_time_it_can_hold() {
        let mut uuid = UuidV7::at(MAX_TIMESTAMP, MAX_COUNTER);
        let next = uuid.next(i64::MAX, RANDOM);
        assert_eq!(uuid.last_timestamp, MAX_TIMESTAMP);
        assert_eq!(&next[..6], &[0xff; 6]);
        assert_eq!(uuid.counter, (1 << 41) - 1);
    }

    #[test]
    fn counts_on_within_a_millisecond_and_where_the_clock_goes_back() {
        let mut uuid = UuidV7::new();
        uuid.next(5, [0; 16]);
        uuid.next(5, RANDOM);
        assert_eq!((uuid.last_timestamp, uuid.counter), (5, 1));
        uuid.next(-3, RANDOM);
        assert_eq!((uuid.last_timestamp, uuid.counter), (5, 2));
    }

    #[test]
    fn writes_the_version_and_the_variant() {
        let made = UuidV7::new().next(0, RANDOM);
        assert_eq!(made[6] >> 4, 7);
        assert_eq!(made[8] >> 6, 0b10);
        assert_eq!(&made[12..], &[0xff; 4]);
    }

    #[test]
    fn replays_the_bytes_it_is_given_and_then_none() {
        let mut random = ReplayRandom::new([1, 2, 3]);
        let mut two = [0; 2];
        random.fill(&mut two).unwrap();
        assert_eq!(two, [1, 2]);
        assert!(random.fill(&mut two).is_err());
    }

    #[test]
    fn draws_the_same_bytes_from_the_same_seed() {
        let (mut one, mut other) = ([0; 12], [0; 12]);
        SeededRandom::new(7).fill(&mut one).unwrap();
        SeededRandom::new(7).fill(&mut other).unwrap();
        assert_eq!(one, other);
        // SplitMix64's first output from 0, little-endian.
        let mut first = [0; 8];
        SeededRandom::new(0).fill(&mut first).unwrap();
        assert_eq!(u64::from_le_bytes(first), 0xe220_a839_7b1d_cdaf);
    }

    #[test]
    fn draws_from_the_platform() {
        let mut bytes = [0; 32];
        OsRandom.fill(&mut bytes).unwrap();
        assert_ne!(bytes, [0; 32]);
    }
}
