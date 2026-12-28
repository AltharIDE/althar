//! Several calls at once.

use std::future::Future;

use futures_util::StreamExt as _;
use futures_util::stream::FuturesUnordered;

/// Asks each of these, `at_once` at a time, begun in their order, and gives what each gave, in theirs. The first to fail is
/// what all of it fails with, and the rest are let go of.
pub async fn together<T, E, Asking>(
    at_once: usize,
    all: impl IntoIterator<Item = Asking>,
) -> Result<Vec<T>, E>
where
    Asking: Future<Output = Result<T, E>>,
{
    let numbered = |(at, asking): (usize, Asking)| async move { (at, asking.await) };
    let mut waiting = all.into_iter().enumerate();
    let mut asked = FuturesUnordered::new();
    let mut done = Vec::new();
    asked.extend(waiting.by_ref().take(at_once.max(1)).map(numbered));
    while let Some((at, answered)) = asked.next().await {
        done.push((at, answered?));
        asked.extend(waiting.next().map(numbered));
    }
    done.sort_unstable_by_key(|(at, _)| *at);
    Ok(done.into_iter().map(|(_, one)| one).collect())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::together;

    #[tokio::test]
    async fn begins_in_order_so_many_at_once_and_answers_in_order() {
        let begun = Mutex::new(Vec::new());
        let ask = |at: usize| {
            let begun = &begun;
            async move {
                begun.lock().expect("the list").push(at);
                // The first of each pair takes longest.
                for _ in 0..(10 - at) {
                    tokio::task::yield_now().await;
                }
                if at == 9 { Err(at) } else { Ok(at) }
            }
        };
        assert_eq!(together(2, (0..4).map(ask)).await, Ok(vec![0, 1, 2, 3]));
        assert_eq!(*begun.lock().expect("the list"), [0, 1, 2, 3]);
        assert_eq!(together(2, [1, 9, 2, 3].map(ask)).await, Err(9));
        assert_eq!(
            together(2, Vec::new().into_iter().map(ask)).await,
            Ok(vec![])
        );
    }
}
