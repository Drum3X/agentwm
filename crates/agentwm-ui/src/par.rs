//! A few kept worker threads that share out rows of a frame's work. Starting threads anew for
//! every call costs about as much as a small piece of work, so they are started once and wait.

use std::sync::{Arc, Condvar, Mutex, OnceLock};

type Job = Box<dyn FnOnce() + Send + 'static>;

struct Pool {
    jobs: Mutex<Vec<Job>>,
    ready: Condvar,
}

/// How many parts work is split into at most (the calling thread does one of them).
pub fn parts() -> usize {
    static PARTS: OnceLock<usize> = OnceLock::new();
    *PARTS.get_or_init(|| {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, 4)
    })
}

fn pool() -> &'static Arc<Pool> {
    static POOL: OnceLock<Arc<Pool>> = OnceLock::new();
    POOL.get_or_init(|| {
        let pool = Arc::new(Pool {
            jobs: Mutex::new(Vec::new()),
            ready: Condvar::new(),
        });
        for i in 1..parts() {
            let pool = pool.clone();
            std::thread::Builder::new()
                .name(format!("agentwm-ui-{i}"))
                .spawn(move || {
                    loop {
                        let job = {
                            let mut jobs = pool.jobs.lock().unwrap_or_else(|e| e.into_inner());
                            loop {
                                if let Some(job) = jobs.pop() {
                                    break job;
                                }
                                jobs = pool.ready.wait(jobs).unwrap_or_else(|e| e.into_inner());
                            }
                        };
                        job();
                    }
                })
                .expect("a worker thread");
        }
        pool
    })
}

/// Counts parts still running; the caller waits on it before anything they borrow goes away.
struct Done {
    left: Mutex<usize>,
    zero: Condvar,
}

/// Signals a part done even when it panics, so the caller never waits forever.
struct Finish(Arc<Done>);

impl Drop for Finish {
    fn drop(&mut self) {
        let mut left = self.0.left.lock().unwrap_or_else(|e| e.into_inner());
        *left -= 1;
        if *left == 0 {
            self.0.zero.notify_all();
        }
    }
}

/// Runs `f` on every item, the items shared out over the workers and the calling thread, and
/// returns the results in order. Returns only once every call has finished.
pub fn each<T: Send, R: Send>(items: Vec<T>, f: impl Fn(T) -> R + Sync) -> Vec<R> {
    let n = items.len();
    if n <= 1 || parts() == 1 {
        return items.into_iter().map(f).collect();
    }
    let results: Vec<Mutex<Option<R>>> = (0..n).map(|_| Mutex::new(None)).collect();
    // Shared, not borrowed: a worker still unlocks it after the caller may have woken.
    let done = Arc::new(Done {
        left: Mutex::new(n - 1),
        zero: Condvar::new(),
    });
    let panicked = std::sync::atomic::AtomicBool::new(false);
    let mut items = items.into_iter().enumerate();
    let (first_i, first) = items.next().expect("n > 1");
    {
        let pool = pool();
        let mut jobs = pool.jobs.lock().unwrap_or_else(|e| e.into_inner());
        for (i, item) in items {
            let (f, results, done, panicked) = (&f, &results, done.clone(), &panicked);
            let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || {
                let _finish = Finish(done);
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(item))) {
                    Ok(r) => *results[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(r),
                    Err(_) => panicked.store(true, std::sync::atomic::Ordering::Relaxed),
                }
            });
            // SAFETY: the job borrows from this call's frame; this function does not return (nor
            // unwind past the wait below) until every job has dropped its `Finish`, after which
            // no job touches those borrows again (`done` is shared, not borrowed).
            let job: Job =
                unsafe { std::mem::transmute::<Box<dyn FnOnce() + Send + '_>, Job>(job) };
            jobs.push(job);
        }
        pool.ready.notify_all();
    }
    let mine = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(first)));
    {
        let mut left = done.left.lock().unwrap_or_else(|e| e.into_inner());
        while *left > 0 {
            left = done.zero.wait(left).unwrap_or_else(|e| e.into_inner());
        }
    }
    let mine = match mine {
        Ok(r) => r,
        Err(e) => std::panic::resume_unwind(e),
    };
    assert!(
        !panicked.load(std::sync::atomic::Ordering::Relaxed),
        "a part of parallel work panicked"
    );
    *results[first_i].lock().unwrap_or_else(|e| e.into_inner()) = Some(mine);
    results
        .into_iter()
        .map(|r| {
            r.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every part ran")
        })
        .collect()
}

/// Splits `rows` (each `width` long) into up to [`parts`] bands of whole rows, each at least
/// `min_rows` rows, and runs `f(first_row, band)` on them at once.
pub fn rows<T: Send>(
    data: &mut [T],
    width: usize,
    min_rows: usize,
    f: impl Fn(usize, &mut [T]) + Sync,
) {
    let width = width.max(1);
    let h = data.len() / width;
    let bands = (h / min_rows.max(1)).clamp(1, parts());
    let per = h.div_ceil(bands).max(1);
    let items: Vec<(usize, &mut [T])> = data[..h * width]
        .chunks_mut(per * width)
        .enumerate()
        .map(|(i, band)| (i * per, band))
        .collect();
    each(items, |(y, band)| f(y, band));
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_item_runs_once_in_order_and_rows_cover_everything() {
        for n in [0, 1, 2, 3, 7, 50] {
            let out = super::each((0..n).collect(), |i: usize| i * 3);
            assert_eq!(out, (0..n).map(|i| i * 3).collect::<Vec<_>>());
        }
        for (h, min) in [(0, 1), (1, 1), (5, 1), (97, 8), (400, 32)] {
            let w = 13;
            let mut data = vec![0u32; w * h];
            super::rows(&mut data, w, min, |y0, band| {
                for (i, row) in band.chunks_mut(w).enumerate() {
                    for (x, p) in row.iter_mut().enumerate() {
                        *p += ((y0 + i) * w + x) as u32 + 1;
                    }
                }
            });
            assert!(data.iter().enumerate().all(|(i, p)| *p == i as u32 + 1));
        }
    }

    #[test]
    fn a_panicking_part_panics_the_caller_after_all_parts_end() {
        let r = std::panic::catch_unwind(|| {
            super::each((0..8).collect(), |i: i32| assert!(i != 5, "boom"));
        });
        assert!(r.is_err());
        // The pool still works afterwards.
        assert_eq!(super::each(vec![1, 2, 3], |i| i + 1), vec![2, 3, 4]);
    }
}
