//! Scoped, deterministic thread helpers for independent read-only stages.
//!
//! Callers assemble results in input order so output is byte-identical
//! regardless of thread scheduling. On `wasm32`, work runs sequentially.

/// Run `right` alongside `left` and return both results.
pub(crate) fn join<FL, FR, RL, RR>(left: FL, right: FR) -> (RL, RR)
where
    FL: FnOnce() -> RL,
    FR: FnOnce() -> RR + Send,
    RR: Send,
{
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::scope(|scope| {
            let handle = scope.spawn(right);
            let left_out = left();
            let right_out = handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (left_out, right_out)
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let right_out = right();
        (left(), right_out)
    }
}

/// Map `items` in input order across up to 4 worker threads when
/// `items.len() >= min_parallel` on non-`wasm32` targets.
pub(crate) fn map_in_order<T, U, F>(items: &[T], min_parallel: usize, f: F) -> Vec<U>
where
    T: Sync,
    U: Send,
    F: Fn(&T) -> U + Sync,
{
    #[cfg(not(target_arch = "wasm32"))]
    if items.len() >= min_parallel {
        let workers = std::thread::available_parallelism()
            .map_or(1, std::num::NonZero::get)
            .clamp(1, 4)
            .min(items.len());
        if workers > 1 {
            return map_chunks_in_order(items, workers, &f);
        }
    }
    let _ = min_parallel;
    items.iter().map(f).collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn map_chunks_in_order<T, U, F>(items: &[T], workers: usize, f: &F) -> Vec<U>
where
    T: Sync,
    U: Send,
    F: Fn(&T) -> U + Sync,
{
    let chunk_size = items.len().div_ceil(workers);
    let mut out = Vec::with_capacity(items.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk_size)
            .map(|chunk| scope.spawn(move || chunk.iter().map(f).collect::<Vec<U>>()))
            .collect();
        for handle in handles {
            let part = handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            out.extend(part);
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::{join, map_in_order};

    #[test]
    fn map_in_order_preserves_input_sequence() {
        let input: Vec<usize> = (0..64).collect();
        let output = map_in_order(&input, 4, |value| value * 3 + 1);
        let expected: Vec<usize> = input.iter().map(|value| value * 3 + 1).collect();
        assert_eq!(output, expected);
    }

    #[test]
    fn join_returns_both_results() {
        assert_eq!(join(|| 21 + 21, || "ok"), (42, "ok"));
    }
}
