//! A host's addresses, asked of the nameservers directly, as `dig` asks them, and of the system only where they fail or
//! are slow: on a Mac whose own resolver stops answering a name for minutes on end, as it does in front of a local DNS
//! filter while the filter itself answers at once, a sign-in still finds its provider.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Shared};

/// Finds a host's addresses, every family: none where it has none, or can't be asked.
pub(super) type Resolve = Arc<dyn Fn(String) -> BoxFuture<'static, Vec<IpAddr>> + Send + Sync>;

/// How long the nameservers have alone before the system is asked too. Its lookup holds a thread until it answers, which
/// the stalled resolver this is for makes minutes: it is asked only where the nameservers fail or are slow, once a host at
/// a time.
pub(super) const SYSTEM_AFTER: Duration = Duration::from_secs(1);

/// How long an IPv6 answer waits for the IPv4 one beside it, so a Mac with no IPv6 route still has an address to try.
const FOUR_GRACE: Duration = Duration::from_millis(150);

/// The system's own lookup.
pub(super) fn ask_system() -> Resolve {
    Arc::new(|host| {
        Box::pin(async move {
            let found = tokio::net::lookup_host((host, 0)).await;
            found.map_or_else(|_| Vec::new(), |all| all.map(|one| one.ip()).collect())
        })
    })
}

type Asking = Shared<BoxFuture<'static, Vec<IpAddr>>>;

/// The first of the two with an address, for each host once: what was found is kept for as long as this lives (a sign-in's
/// proxy), and those who ask for one host together wait for one answer. A host not found is asked again next time.
pub(super) fn race(ask: Resolve, system: Resolve, system_after: Duration) -> Resolve {
    let known: Arc<Mutex<HashMap<String, Asking>>> = Arc::default();
    fn kept(known: &Mutex<HashMap<String, Asking>>) -> MutexGuard<'_, HashMap<String, Asking>> {
        known.lock().unwrap_or_else(PoisonError::into_inner)
    }
    Arc::new(move |host| {
        let asking = kept(&known)
            .entry(host.clone())
            .or_insert_with(|| {
                let (direct, system) = (ask(host.clone()), Arc::clone(&system));
                first_found(host.clone(), direct, system, system_after)
                    .boxed()
                    .shared()
            })
            .clone();
        let known = Arc::clone(&known);
        Box::pin(async move {
            let found = asking.clone().await;
            if found.is_empty() {
                let mut known = kept(&known);
                if known.get(&host).is_some_and(|one| one.ptr_eq(&asking)) {
                    known.remove(&host);
                }
            }
            found
        })
    })
}

async fn first_found(
    host: String,
    mut direct: BoxFuture<'static, Vec<IpAddr>>,
    system: Resolve,
    system_after: Duration,
) -> Vec<IpAddr> {
    match tokio::time::timeout(system_after, &mut direct).await {
        Ok(found) if !found.is_empty() => return found,
        Ok(_) => return system(host).await,
        Err(_) => {}
    }
    let mut system = system(host);
    let (found, direct_first) = tokio::select! {
        found = &mut direct => (found, true),
        found = &mut system => (found, false),
    };
    match (found.is_empty(), direct_first) {
        (false, _) => found,
        (true, true) => system.await,
        (true, false) => direct.await,
    }
}

/// Both families' answers, IPv4's first: IPv4's at once, an IPv6 one once IPv4's has had a moment.
pub(super) async fn both_families(
    four: impl Future<Output = Vec<IpAddr>>,
    six: impl Future<Output = Vec<IpAddr>>,
) -> Vec<IpAddr> {
    let (mut four, mut six) = (std::pin::pin!(four), std::pin::pin!(six));
    tokio::select! {
        biased;
        found = &mut four => if found.is_empty() {
            six.await
        } else {
            found
        },
        found = &mut six => {
            let mut all = if found.is_empty() {
                four.await
            } else {
                tokio::time::timeout(FOUR_GRACE, four).await.unwrap_or_default()
            };
            all.extend(found);
            all
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const FOUR: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1));
    const OTHER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 2));
    const SIX: IpAddr = IpAddr::V6(std::net::Ipv6Addr::LOCALHOST);

    fn says(found: Option<Vec<IpAddr>>) -> (Resolve, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let resolve: Resolve = Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            let found = found.clone();
            Box::pin(async move {
                match found {
                    Some(found) => found,
                    None => std::future::pending().await,
                }
            })
        });
        (resolve, asked)
    }

    async fn asks(resolve: &Resolve) -> Vec<IpAddr> {
        resolve("a.test".to_owned()).await
    }

    #[tokio::test(start_paused = true)]
    async fn the_system_is_asked_only_where_the_nameservers_fail_or_are_slow_and_once() {
        // The nameservers answer: the system, stalled or not, is never asked.
        let (system, asked) = says(None);
        let resolve = race(says(Some(vec![FOUR])).0, system, SYSTEM_AFTER);
        assert_eq!(asks(&resolve).await, [FOUR]);
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        // They have none: the system at once.
        let (system, asked) = says(Some(vec![OTHER]));
        let resolve = race(says(Some(vec![])).0, system, Duration::MAX);
        assert_eq!(asks(&resolve).await, [OTHER]);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // They don't answer: the system once they've had their moment, once for all who ask, and kept.
        let (system, asked) = says(Some(vec![OTHER]));
        let resolve = race(says(None).0, system, SYSTEM_AFTER);
        let before = tokio::time::Instant::now();
        let all = tokio::join!(asks(&resolve), asks(&resolve), asks(&resolve));
        assert_eq!(all, (vec![OTHER], vec![OTHER], vec![OTHER]));
        assert_eq!(before.elapsed(), SYSTEM_AFTER);
        assert_eq!(asks(&resolve).await, [OTHER]);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Nobody has it: asked again next time.
        let (system, asked) = says(Some(vec![]));
        let resolve = race(says(Some(vec![])).0, system, SYSTEM_AFTER);
        assert!(asks(&resolve).await.is_empty() && asks(&resolve).await.is_empty());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_ipv4_answer_is_taken_at_once_and_an_ipv6_one_gives_it_a_moment() {
        let after = |wait, found: Vec<IpAddr>| async move {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            found
        };
        let never = std::future::pending::<Vec<IpAddr>>;
        assert_eq!(both_families(after(0, vec![FOUR]), never()).await, [FOUR]);
        let both = both_families(after(30, vec![FOUR]), after(0, vec![SIX]));
        assert_eq!(both.await, [FOUR, SIX]);
        assert_eq!(both_families(never(), after(0, vec![SIX])).await, [SIX]);
        let late = both_families(after(0, vec![]), after(900, vec![SIX]));
        assert_eq!(late.await, [SIX]);
        assert!(
            both_families(after(5, vec![]), after(0, vec![]))
                .await
                .is_empty()
        );
    }
}
