//! Persistent spin-then-park worker pool for short intra-frame raster jobs.
//! The pool is zero-crate, lazily spawned, and always rejoins before returning.
use std::{
    any::Any,
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
};

const MAX_TOTAL_THREADS: usize = 6;
const _: () = assert!(MAX_TOTAL_THREADS <= usize::BITS as usize);
const WORKER_STACK_SIZE: usize = 256 * 1024;
const SPIN_ITERS: usize = 1200;

thread_local! {
    static IN_WORKER: Cell<bool> = const { Cell::new(false) };
}

type PanicPayload = Box<dyn Any + Send + 'static>;

#[derive(Clone, Copy)]
struct JobSpec {
    data: usize,
    call: fn(usize, usize),
    parts: usize,
}

struct Shared {
    has_panic: AtomicBool,
    generation: AtomicU64,
    completion: AtomicUsize,
    parked: AtomicUsize,
    job_data: AtomicUsize,
    job_call: AtomicUsize,
    job_parts: AtomicUsize,
    panic: Mutex<Option<PanicPayload>>,
}

struct Pool {
    shared: Arc<Shared>,
    dispatch_lock: Mutex<()>,
    workers: Vec<thread::Thread>,
}

struct WorkerGuard(bool);

impl WorkerGuard {
    fn enter() -> Self {
        Self(IN_WORKER.with(|cell| cell.replace(true)))
    }
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        IN_WORKER.with(|cell| cell.set(self.0));
    }
}

fn call_job<F>(data: usize, index: usize)
where
    F: Fn(usize) + Sync,
{
    let job = unsafe { &*(data as *const F) };
    job(index);
}

fn configured_thread_count() -> usize {
    let threads = std::env::var("CYBERCENTER_THREADS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, |n| n.get()));
    threads.min(MAX_TOTAL_THREADS).saturating_sub(1)
}

static POOL: OnceLock<Pool> = OnceLock::new();

/// Number of persistent worker threads configured for parallel raster jobs.
pub fn thread_count() -> usize {
    POOL.get()
        .map_or_else(configured_thread_count, |pool| pool.workers.len())
}

/// Returns `true` while executing inside any pool-dispatched job.
pub fn in_worker() -> bool {
    IN_WORKER.with(Cell::get)
}

fn pool() -> &'static Pool {
    POOL.get_or_init(Pool::new)
}

impl Pool {
    fn new() -> Self {
        let shared = Arc::new(Shared {
            has_panic: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            completion: AtomicUsize::new(0),
            parked: AtomicUsize::new(0),
            job_data: AtomicUsize::new(0),
            job_call: AtomicUsize::new(0),
            job_parts: AtomicUsize::new(0),
            panic: Mutex::new(None),
        });
        let mut workers = Vec::new();
        for index in 0..configured_thread_count() {
            let worker_shared = Arc::clone(&shared);
            let spawned = thread::Builder::new()
                .name(format!("holo-pool-{index}"))
                .stack_size(WORKER_STACK_SIZE)
                .spawn(move || worker_loop(index, worker_shared));
            let Ok(handle) = spawned else { break };
            workers.push(handle.thread().clone());
        }
        Self {
            shared,
            dispatch_lock: Mutex::new(()),
            workers,
        }
    }

    fn dispatch<F>(&self, parts: usize, job: &F)
    where
        F: Fn(usize) + Sync,
    {
        if parts == 0 {
            return;
        }
        if parts == 1 || self.workers.is_empty() || in_worker() {
            run_inline(parts, job);
            return;
        }
        debug_assert!(parts <= self.workers.len() + 1);
        let permit = self.dispatch_lock.lock().unwrap();
        self.publish_job(parts, job);
        let main_result = invoke_catching(job, 0);
        wait_completion(&self.shared, self.workers.len());
        let worker_panic = self.finish_batch();
        drop(permit);
        if let Some(payload) = main_result.err().or(worker_panic) {
            resume_unwind(payload);
        }
    }

    fn publish_job<F>(&self, parts: usize, job: &F)
    where
        F: Fn(usize) + Sync,
    {
        let call: fn(usize, usize) = call_job::<F>;
        let generation = self
            .shared
            .generation
            .load(Ordering::Relaxed)
            .wrapping_add(1);
        self.shared.completion.store(0, Ordering::Release);
        self.shared
            .job_data
            .store(job as *const F as usize, Ordering::Release);
        self.shared.job_call.store(call as usize, Ordering::Release);
        self.shared.job_parts.store(parts, Ordering::Release);
        self.shared.generation.store(generation, Ordering::SeqCst);
        let mut parked = self.shared.parked.load(Ordering::SeqCst);
        while parked != 0 {
            self.workers[parked.trailing_zeros() as usize].unpark();
            parked &= parked - 1;
        }
    }

    fn finish_batch(&self) -> Option<PanicPayload> {
        // The completion barrier precedes this read and the next publication.
        if !self.shared.has_panic.load(Ordering::Acquire) {
            return None;
        }
        self.shared.has_panic.store(false, Ordering::Relaxed);
        self.shared.panic.lock().unwrap().take()
    }
}

fn worker_loop(index: usize, shared: Arc<Shared>) {
    IN_WORKER.with(|cell| cell.set(true));
    let mut seen = 0u64;
    loop {
        seen = wait_for_generation(&shared, seen, index);
        let job = load_job(&shared);
        if index + 1 < job.parts {
            let result = invoke_spec(job, index + 1);
            if let Err(payload) = result {
                store_worker_panic(&shared, payload);
            }
        }
        shared.completion.fetch_add(1, Ordering::Release);
    }
}

fn wait_for_generation(shared: &Shared, seen: u64, index: usize) -> u64 {
    for _ in 0..SPIN_ITERS {
        let generation = shared.generation.load(Ordering::Acquire);
        if generation != seen {
            return generation;
        }
        core::hint::spin_loop();
    }
    // Paired SeqCst operations ensure we see publication or the publisher
    // sees our bit. The unpark token survives a wake before park.
    let bit = 1usize << index;
    shared.parked.fetch_or(bit, Ordering::SeqCst);
    loop {
        let generation = shared.generation.load(Ordering::SeqCst);
        if generation != seen {
            shared.parked.fetch_and(!bit, Ordering::SeqCst);
            return generation;
        }
        thread::park();
    }
}

fn load_job(shared: &Shared) -> JobSpec {
    JobSpec {
        data: shared.job_data.load(Ordering::Acquire),
        call: call_from_raw(shared.job_call.load(Ordering::Acquire)),
        parts: shared.job_parts.load(Ordering::Acquire),
    }
}

fn call_from_raw(raw: usize) -> fn(usize, usize) {
    unsafe { std::mem::transmute::<usize, fn(usize, usize)>(raw) }
}

fn invoke_spec(job: JobSpec, index: usize) -> Result<(), PanicPayload> {
    let _guard = WorkerGuard::enter();
    catch_unwind(AssertUnwindSafe(|| (job.call)(job.data, index)))
}

fn invoke_catching<F>(job: &F, index: usize) -> Result<(), PanicPayload>
where
    F: Fn(usize) + Sync,
{
    let _guard = WorkerGuard::enter();
    catch_unwind(AssertUnwindSafe(|| job(index)))
}

fn store_worker_panic(shared: &Shared, payload: PanicPayload) {
    if let Ok(mut panic_slot) = shared.panic.lock()
        && panic_slot.is_none()
    {
        *panic_slot = Some(payload);
        shared.has_panic.store(true, Ordering::Release);
    }
}

fn wait_completion(shared: &Shared, expected: usize) {
    let mut spins = 0usize;
    while shared.completion.load(Ordering::Acquire) < expected {
        if spins < SPIN_ITERS {
            spins += 1;
            core::hint::spin_loop();
        } else {
            thread::yield_now();
        }
    }
}

fn run_inline<F>(parts: usize, job: &F)
where
    F: Fn(usize) + Sync,
{
    for index in 0..parts {
        let _guard = WorkerGuard::enter();
        job(index);
    }
}

fn execute_parts<F>(parts: usize, job: &F)
where
    F: Fn(usize) + Sync,
{
    if parts <= 1 || in_worker() {
        run_inline(parts, job);
    } else {
        pool().dispatch(parts, job);
    }
}

fn parallel_workers(desired_parts: usize) -> usize {
    if desired_parts <= 1 || in_worker() {
        0
    } else {
        pool().workers.len()
    }
}

fn range_for(total: usize, parts: usize, index: usize) -> (usize, usize) {
    let base = total / parts;
    let extra = total % parts;
    let start = index * base + index.min(extra);
    let len = base + usize::from(index < extra);
    (start, start + len)
}

/// Runs `f(start, end)` over deterministic contiguous index partitions.
pub fn par_for_index(total: usize, min_chunk: usize, f: impl Fn(usize, usize) + Sync) {
    if total == 0 {
        return;
    }
    let desired = total.div_ceil(min_chunk.max(1));
    let parts = desired.min(parallel_workers(desired) + 1).max(1);
    let job = |part: usize| {
        let (start, end) = range_for(total, parts, part);
        f(start, end);
    };
    execute_parts(parts, &job);
}

fn stripe_parts(rows: usize, align: usize, min_rows: usize, participants: usize) -> usize {
    let units = rows / align.max(1);
    if rows == 0 || units == 0 {
        return usize::from(rows != 0);
    }
    (rows / min_rows.max(1))
        .min(participants.max(1))
        .min(units)
        .max(1)
}

fn stripe_range(rows: usize, align: usize, parts: usize, index: usize) -> (usize, usize) {
    let units = rows / align;
    let base = units / parts;
    let extra = units % parts;
    let unit0 = index * base + index.min(extra);
    let count = base + usize::from(index < extra);
    let y0 = unit0 * align;
    let end_units = unit0 + count;
    let y1 = if index + 1 == parts {
        rows
    } else {
        end_units * align
    };
    (y0, y1)
}

/// Splits an RGBA buffer into disjoint row-aligned stripes and runs them in parallel.
pub fn par_rows_mut(
    rgba: &mut [u8],
    stride: usize,
    align_rows: usize,
    min_rows_per_worker: usize,
    f: impl Fn(usize, &mut [u8]) + Sync,
) {
    if stride == 0 {
        return;
    }
    let rows = rgba.len() / stride;
    if rows == 0 {
        return;
    }
    let align = align_rows.max(1);
    let desired = (rows / min_rows_per_worker.max(1)).min(rows / align);
    let parts = stripe_parts(
        rows,
        align,
        min_rows_per_worker,
        parallel_workers(desired) + 1,
    );
    let ptr = rgba.as_mut_ptr() as usize;
    let job = |part: usize| {
        let (y0, y1) = stripe_range(rows, align, parts, part);
        let offset = y0 * stride;
        let len = (y1 - y0) * stride;
        let stripe = unsafe { std::slice::from_raw_parts_mut((ptr as *mut u8).add(offset), len) };
        f(y0, stripe);
    };
    execute_parts(parts, &job);
}

/// Runs disjoint mutable slice elements across the caller and persistent workers.
pub fn par_slices_mut<T: Send>(items: &mut [T], f: impl Fn(usize, &mut T) + Sync) {
    if items.is_empty() {
        return;
    }
    if size_of::<T>() == 0 {
        for (index, item) in items.iter_mut().enumerate() {
            f(index, item);
        }
        return;
    }
    let len = items.len();
    let parts = len.min(parallel_workers(len) + 1).max(1);
    let ptr = items.as_mut_ptr() as usize;
    let job = |part: usize| {
        let mut index = part;
        while index < len {
            let item = unsafe { &mut *(ptr as *mut T).add(index) };
            f(index, item);
            index += parts;
        }
    };
    execute_parts(parts, &job);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint_rows(width: usize, height: usize, align: usize) -> Vec<u8> {
        let stride = width * 4;
        let mut rgba = vec![0u8; height * stride];
        par_rows_mut(&mut rgba, stride, align, 1, |y0, stripe| {
            assert_eq!(y0 % align, 0);
            for (local_y, row) in stripe.chunks_mut(stride).enumerate() {
                let y = y0 + local_y;
                for x in 0..width {
                    let px = x * 4;
                    row[px] = (y * 31 + x) as u8;
                    row[px + 1] = (y * 17 + x * 3) as u8;
                    row[px + 2] = 200;
                    row[px + 3] = 255;
                }
            }
        });
        rgba
    }

    fn reference_rows(width: usize, height: usize) -> Vec<u8> {
        let mut rgba = vec![0u8; height * width * 4];
        for y in 0..height {
            for x in 0..width {
                let px = (y * width + x) * 4;
                rgba[px] = (y * 31 + x) as u8;
                rgba[px + 1] = (y * 17 + x * 3) as u8;
                rgba[px + 2] = 200;
                rgba[px + 3] = 255;
            }
        }
        rgba
    }

    #[test]
    fn par_rows_mut_is_deterministic_for_alignments_and_odd_heights() {
        for align in [1usize, 2, 3, 5] {
            for height in [1usize, 3, 7, 11] {
                let actual = paint_rows(5, height, align);
                assert_eq!(
                    actual,
                    reference_rows(5, height),
                    "align={align} h={height}"
                );
                assert_eq!(actual, paint_rows(5, height, align));
            }
        }
    }

    #[test]
    fn par_for_index_covers_every_index_exactly_once() {
        let ranges = Mutex::new(Vec::new());
        par_for_index(31, 3, |start, end| {
            ranges.lock().unwrap().push((start, end));
        });
        let mut ranges = ranges.into_inner().unwrap();
        ranges.sort_unstable();
        assert_eq!(ranges[0].0, 0);
        assert_eq!(ranges.last().unwrap().1, 31);
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].1, pair[1].0);
        }
    }

    #[test]
    fn par_slices_mut_updates_disjoint_elements() {
        let mut items = vec![0usize; 37];
        par_slices_mut(&mut items, |index, item| {
            *item = index * 3 + 7;
        });
        for (index, item) in items.iter().enumerate() {
            assert_eq!(*item, index * 3 + 7);
        }
    }

    #[test]
    fn nested_parallel_calls_execute_inline_without_deadlock() {
        let mut outer = [0usize; 4];
        par_slices_mut(&mut outer, |i, slot| {
            let mut inner = [0usize; 3];
            par_slices_mut(&mut inner, |j, item| {
                *item = i * 3 + j;
            });
            *slot = inner.iter().sum();
        });
        assert_eq!(outer, [3, 12, 21, 30]);
    }

    #[test]
    fn panic_rejoins_workers_and_pool_survives() {
        let result = catch_unwind(AssertUnwindSafe(|| {
            par_for_index(32, 1, |_, _| panic!("intentional pool test panic"));
        }));
        assert!(result.is_err());
        let mut items = [0usize; 8];
        par_slices_mut(&mut items, |index, item| *item = index + 1);
        assert_eq!(items, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn worker_only_panic_propagates_after_barrier() {
        let result = catch_unwind(AssertUnwindSafe(|| {
            par_for_index(64, 1, |start, _| {
                if start > 0 {
                    panic!("intentional worker-only panic");
                }
            });
        }));
        assert_eq!(result.is_err(), thread_count() > 0);
        let mut items = [0usize; 4];
        par_slices_mut(&mut items, |index, item| *item = index + 10);
        assert_eq!(items, [10, 11, 12, 13]);
    }

    #[test]
    fn configured_thread_count_is_bounded() {
        assert!(thread_count() < MAX_TOTAL_THREADS);
    }

    #[test]
    fn parked_workers_wake_cleanly_across_idle_cycles() {
        let mut sums = [0usize; 64];
        for round in 1..=3usize {
            std::thread::sleep(std::time::Duration::from_millis(5));
            par_slices_mut(&mut sums, |i, slot| {
                *slot = i * round;
            });
            for (i, &v) in sums.iter().enumerate() {
                assert_eq!(v, i * round);
            }
        }
    }
}
