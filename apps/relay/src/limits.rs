//! Limits (PROTOCOL.md §8): token buckets keyed by a client's address, or by a home and a client's address, and a
//! throughput limit per stream.
//!
//! Every key comes from a stranger, so each limiter holds at most a fixed number of them. A bucket that has filled
//! up again says nothing a new one wouldn't, so those are swept away; when a limiter is full of buckets still
//! draining, the one longest untouched makes room. That never refuses a key for others' sake: under an attack from
//! more addresses than a limiter holds, an evicted address may start again with a full bucket, but no client is
//! locked out by strangers (§8), and the node's memory doesn't grow. IPv6 clients are keyed by their /64, the block
//! one subscriber gets, so one machine can't take a new key per address.
//!
//! Before its ClientHello a connection is counted against its address at once ([`Concurrency`]), so one address
//! can't hold the node's connections open by sending nothing.

use std::{
    collections::HashMap,
    hash::{BuildHasher, Hash, RandomState},
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use tokio::time::Instant;

use crate::proxy::mask;

/// So many a minute, in bursts of so many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    /// The sustained rate.
    pub per_minute: u32,
    /// The most at once, from a full bucket.
    pub burst: u32,
}

/// The address a client is limited by: its own for IPv4, its /64 for IPv6.
pub fn client_key(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        v6 => mask(v6, 64),
    }
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    tokens: f64,
    at: Instant,
}

/// How many shards a limiter's keys are spread across, so one lock isn't every connection's.
const SHARDS: usize = 16;
/// How often a full shard may be swept for room.
const SWEEP_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Shard<K> {
    buckets: HashMap<K, Bucket>,
    swept: Option<Instant>,
}

/// Token buckets by key, holding at most a fixed number of keys.
#[derive(Debug)]
pub struct Limiter<K> {
    shards: Vec<Mutex<Shard<K>>>,
    // Keys are hashed with a per-process random key, so no one can aim their keys at one shard.
    hasher: RandomState,
    per_second: f64,
    burst: f64,
    per_shard: usize,
}

impl<K: Hash + Eq + Clone> Limiter<K> {
    /// A limiter of `rate`, holding up to `max_keys` keys.
    pub fn new(rate: Rate, max_keys: usize) -> Self {
        Self {
            shards: (0..SHARDS)
                .map(|_| {
                    Mutex::new(Shard {
                        buckets: HashMap::new(),
                        swept: None,
                    })
                })
                .collect(),
            hasher: RandomState::new(),
            per_second: f64::from(rate.per_minute) / 60.0,
            burst: f64::from(rate.burst),
            per_shard: max_keys.div_ceil(SHARDS).max(1),
        }
    }

    fn level(&self, bucket: &Bucket, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(bucket.at).as_secs_f64();
        (bucket.tokens + elapsed * self.per_second).min(self.burst)
    }

    /// Takes one from `key`'s bucket, if it has one to give.
    pub fn allow(&self, key: &K, now: Instant) -> bool {
        let index = (self.hasher.hash_one(key) % SHARDS as u64) as usize;
        // A panic elsewhere while holding the lock can't leave a bucket half-written: every write is one assignment.
        let mut shard = self.shards[index]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(bucket) = shard.buckets.get(key).copied() {
            let level = self.level(&bucket, now);
            let allowed = level >= 1.0;
            let tokens = if allowed { level - 1.0 } else { level };
            shard
                .buckets
                .insert(key.clone(), Bucket { tokens, at: now });
            return allowed;
        }
        if self.burst < 1.0 {
            return false;
        }
        if shard.buckets.len() >= self.per_shard {
            let due = shard
                .swept
                .is_none_or(|swept| now.saturating_duration_since(swept) >= SWEEP_EVERY);
            if due {
                shard.swept = Some(now);
                shard
                    .buckets
                    .retain(|_, bucket| self.level(bucket, now) < self.burst);
            }
            // Still full of buckets in use: the one longest untouched makes room. Refusing the new key instead would
            // let a stranger with enough addresses lock out every other client (§8).
            if shard.buckets.len() >= self.per_shard
                && let Some(oldest) = shard
                    .buckets
                    .iter()
                    .min_by_key(|(_, bucket)| bucket.at)
                    .map(|(key, _)| key.clone())
            {
                shard.buckets.remove(&oldest);
            }
        }
        shard.buckets.insert(
            key.clone(),
            Bucket {
                tokens: self.burst - 1.0,
                at: now,
            },
        );
        true
    }

    /// Forgets every bucket that has filled up again.
    pub fn sweep(&self, now: Instant) {
        for shard in &self.shards {
            let mut shard = shard.lock().unwrap_or_else(PoisonError::into_inner);
            shard.swept = Some(now);
            shard
                .buckets
                .retain(|_, bucket| self.level(bucket, now) < self.burst);
        }
    }

    /// How many keys are held.
    pub fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|shard| {
                shard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .buckets
                    .len()
            })
            .sum()
    }

    /// Whether no key is held.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// How many connections each key has at once in a short phase (before its ClientHello, say), at most `cap` each.
/// A key is held only while it has a connection in the phase, so the table never holds more keys than there are
/// connections: it needs no bound of its own, and no key is ever refused for another's sake.
#[derive(Debug)]
pub struct Concurrency<K> {
    counts: Mutex<HashMap<K, usize>>,
    cap: usize,
}

/// One connection counted against its key, until dropped.
#[derive(Debug)]
pub struct Admitted<K: Hash + Eq> {
    table: Arc<Concurrency<K>>,
    key: K,
}

impl<K: Hash + Eq + Clone> Concurrency<K> {
    /// A table allowing `cap` at once per key.
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self {
            counts: Mutex::new(HashMap::new()),
            cap,
        })
    }

    /// Counts one more for `key`, unless it already has `cap`.
    pub fn enter(self: &Arc<Self>, key: K) -> Option<Admitted<K>> {
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = counts.entry(key.clone()).or_insert(0);
        if *count >= self.cap {
            return None;
        }
        *count += 1;
        Some(Admitted {
            table: self.clone(),
            key,
        })
    }

    /// How many keys have a connection in the phase now.
    pub fn len(&self) -> usize {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether no key has one.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<K: Hash + Eq> Drop for Admitted<K> {
    fn drop(&mut self) {
        let mut counts = self
            .table
            .counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}

/// Bytes per second through one direction of a stream, smoothed by a burst of a fraction of a second.
#[derive(Debug)]
pub struct Throughput {
    per_second: f64,
    burst: f64,
    tokens: f64,
    at: Instant,
}

impl Throughput {
    /// At most `bytes_per_second`, with a burst of an eighth of a second's worth, and never less than 64 KiB so a
    /// slow limit still moves whole TLS records.
    pub fn new(bytes_per_second: u64) -> Self {
        let per_second = bytes_per_second.max(1) as f64;
        let burst = (per_second / 8.0).max(65_536.0);
        Self {
            per_second,
            burst,
            tokens: burst,
            at: Instant::now(),
        }
    }

    /// Waits until `bytes` more may pass. A chunk larger than the burst runs into debt, paid by waiting.
    pub async fn take(&mut self, bytes: usize) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.per_second).min(self.burst) - bytes as f64;
        self.at = now;
        if self.tokens < 0.0 {
            tokio::time::sleep(Duration::from_secs_f64(-self.tokens / self.per_second)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(per_minute: u32, burst: u32) -> Rate {
        Rate { per_minute, burst }
    }

    #[tokio::test(start_paused = true)]
    async fn allows_a_burst_then_the_rate() {
        let limiter = Limiter::new(rate(20, 10), 100);
        let start = Instant::now();
        let allowed = (0..15).filter(|_| limiter.allow(&"client", start)).count();
        assert_eq!(allowed, 10);
        // 20 a minute: one more every three seconds.
        assert!(!limiter.allow(&"client", start + Duration::from_millis(2_900)));
        assert!(limiter.allow(&"client", start + Duration::from_millis(3_100)));
        assert!(!limiter.allow(&"client", start + Duration::from_millis(3_200)));
        // Another key has its own bucket.
        assert!(limiter.allow(&"another", start));
        // A minute of quiet refills only to the burst.
        let later = start + Duration::from_secs(600);
        assert_eq!(
            (0..15).filter(|_| limiter.allow(&"client", later)).count(),
            10
        );
    }

    #[tokio::test(start_paused = true)]
    async fn holds_a_bounded_number_of_keys_and_never_locks_a_new_one_out() {
        let limiter = Limiter::new(rate(60, 2), SHARDS * 4);
        let start = Instant::now();
        // Far more strangers than the limiter holds, each still draining its bucket: memory stays bounded...
        for key in 0..10_000u32 {
            assert!(limiter.allow(&key, start));
        }
        assert!(limiter.len() <= SHARDS * 4);
        // ...and a client arriving after them still gets in: the longest untouched bucket makes room.
        assert!(limiter.allow(&20_000u32, start + Duration::from_millis(1)));
        assert!(limiter.len() <= SHARDS * 4);
        // A key that was just used is kept, and still held to its limit.
        assert!(limiter.allow(&20_000u32, start + Duration::from_millis(2)));
        assert!(!limiter.allow(&20_000u32, start + Duration::from_millis(3)));
        // Buckets that have filled again are swept away.
        limiter.sweep(start + Duration::from_secs(10));
        assert!(limiter.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_everything_with_no_burst() {
        let limiter = Limiter::new(rate(60, 0), 10);
        assert!(!limiter.allow(&1, Instant::now()));
        assert!(limiter.is_empty());
    }

    #[test]
    fn counts_each_keys_connections_at_once_and_forgets_a_key_with_none() {
        let table = Concurrency::new(2);
        let first = table.enter("stranger");
        let second = table.enter("stranger");
        assert!(first.is_some() && second.is_some());
        assert!(table.enter("stranger").is_none());
        // Another key isn't held back by the first's.
        let device = table.enter("device");
        assert!(device.is_some());
        assert_eq!(table.len(), 2);
        drop(first);
        assert!(table.enter("stranger").is_some());
        drop((second, device));
        assert!(table.is_empty());
    }

    #[test]
    fn keys_ipv6_clients_by_their_64() {
        let parse = |text: &str| text.parse::<IpAddr>().unwrap_or(IpAddr::from([0; 4]));
        assert_eq!(
            client_key(parse("2001:db8:1:2:aaaa::1")),
            parse("2001:db8:1:2::")
        );
        assert_eq!(
            client_key(parse("2001:db8:1:2:bbbb::9")),
            parse("2001:db8:1:2::")
        );
        assert_eq!(
            client_key(parse("::ffff:203.0.113.9")),
            parse("203.0.113.9")
        );
        assert_eq!(client_key(parse("203.0.113.9")), parse("203.0.113.9"));
    }

    #[tokio::test(start_paused = true)]
    async fn holds_a_stream_to_its_rate() {
        let mut limit = Throughput::new(1_000_000);
        let start = Instant::now();
        // The burst (an eighth of a second, 125 kB here) passes at once; the rest at the rate.
        for _ in 0..64 {
            limit.take(16_384).await;
        }
        let took = Instant::now() - start;
        let expected = (64.0 * 16_384.0 - 125_000.0) / 1_000_000.0;
        assert!((took.as_secs_f64() - expected).abs() < 0.02, "{took:?}");
    }
}
