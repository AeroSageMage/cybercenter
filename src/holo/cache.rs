//! Unified bounded LRU cache for native-resolution PixelFb backdrops.
//! Rendering and segment consumption always run outside the cache mutex.
use super::fb::PixelFb;
use std::{
    collections::{HashMap, VecDeque},
    mem,
    sync::{Arc, Mutex, OnceLock},
};

pub const MAX_BYTES: usize = 12 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct BackdropKey {
    pub tag: u16,
    pub w: u16,
    pub h: u16,
    pub pal_hash: u32,
    pub params: u64,
}

#[derive(Default)]
struct BackdropEntry {
    rgba: Vec<u8>,
    aux_segs: Arc<[[f32; 4]]>,
}

#[derive(Default)]
pub struct BackdropPool {
    entries: HashMap<BackdropKey, BackdropEntry>,
    lru: VecDeque<BackdropKey>,
    pending: HashMap<u16, BackdropKey>,
    total_bytes: usize,
}

fn backdrop_pool() -> &'static Mutex<BackdropPool> {
    static POOL: OnceLock<Mutex<BackdropPool>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(BackdropPool::default()))
}

fn frame_bytes(fb: &PixelFb) -> usize {
    fb.w.saturating_mul(fb.h)
        .saturating_mul(4)
        .min(fb.rgba.len())
}

impl BackdropPool {
    fn touch(&mut self, key: BackdropKey) {
        if let Some(pos) = self.lru.iter().position(|&entry| entry == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key);
    }

    fn copy_hit(
        &mut self,
        key: BackdropKey,
        bytes: usize,
        out: &mut [u8],
    ) -> Option<Arc<[[f32; 4]]>> {
        let entry = self.entries.get(&key)?;
        if entry.rgba.len() != bytes || out.len() < bytes {
            return None;
        }
        out[..bytes].copy_from_slice(&entry.rgba);
        let segs = Arc::clone(&entry.aux_segs);
        self.touch(key);
        Some(segs)
    }

    fn note_miss(&mut self, key: BackdropKey, two_hit_admit: bool) -> bool {
        let pending_match = self.pending.get(&key.tag).copied() == Some(key);
        self.pending.insert(key.tag, key);
        !two_hit_admit || pending_match
    }

    fn remove_lru(&mut self, key: BackdropKey) {
        if let Some(pos) = self.lru.iter().position(|&entry| entry == key) {
            self.lru.remove(pos);
        }
    }

    fn take_existing(&mut self, key: BackdropKey) -> Option<BackdropEntry> {
        let entry = self.entries.remove(&key)?;
        self.total_bytes -= entry.rgba.len();
        self.remove_lru(key);
        Some(entry)
    }

    fn evict_lru(&mut self) -> Option<Vec<u8>> {
        let key = self.lru.pop_front()?;
        let mut entry = self.entries.remove(&key)?;
        self.total_bytes -= entry.rgba.len();
        Some(mem::take(&mut entry.rgba))
    }

    fn prepare_buffer(&mut self, key: BackdropKey, bytes: usize) -> Vec<u8> {
        let mut buffer = self
            .take_existing(key)
            .map_or_else(Vec::new, |mut entry| mem::take(&mut entry.rgba));
        while self.total_bytes.saturating_add(bytes) > MAX_BYTES {
            let Some(candidate) = self.evict_lru() else {
                break;
            };
            keep_reusable_buffer(&mut buffer, candidate, bytes);
        }
        buffer
    }

    fn store(&mut self, key: BackdropKey, source: &[u8], aux_segs: Arc<[[f32; 4]]>) {
        let bytes = source.len();
        if bytes == 0 || bytes > MAX_BYTES {
            return;
        }
        let mut buffer = self.prepare_buffer(key, bytes);
        if self.total_bytes.saturating_add(bytes) > MAX_BYTES {
            return;
        }
        buffer.clear();
        if buffer.capacity() > bytes.saturating_mul(2) {
            buffer.shrink_to(bytes);
            if buffer.capacity() > bytes.saturating_mul(2) {
                buffer = Vec::with_capacity(bytes);
            }
        }
        if buffer.capacity() < bytes {
            buffer.reserve_exact(bytes);
        }
        buffer.extend_from_slice(source);
        self.total_bytes += bytes;
        self.entries.insert(
            key,
            BackdropEntry {
                rgba: buffer,
                aux_segs,
            },
        );
        self.lru.push_back(key);
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.lru.clear();
        self.pending.clear();
        self.total_bytes = 0;
    }
}

fn keep_reusable_buffer(best: &mut Vec<u8>, candidate: Vec<u8>, needed: usize) {
    if candidate.capacity() < needed {
        return;
    }
    if best.capacity() < needed || candidate.capacity() < best.capacity() {
        *best = candidate;
    }
}

/// Gets a cached backdrop or renders it outside the cache lock.
#[inline]
pub fn get_or_render(
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: impl FnOnce(&mut PixelFb),
) {
    let mut render = Some(render);
    get_or_render_in(backdrop_pool(), fb, key, two_hit_admit, &mut |fb| {
        render.take().expect("backdrop render closure consumed")(fb);
    });
}

#[inline(never)]
fn get_or_render_in(
    pool_lock: &Mutex<BackdropPool>,
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: &mut dyn FnMut(&mut PixelFb),
) {
    let bytes = frame_bytes(fb);
    let admit = {
        let mut pool = pool_lock.lock().unwrap();
        if pool.copy_hit(key, bytes, &mut fb.rgba).is_some() {
            return;
        }
        pool.note_miss(key, two_hit_admit)
    };
    render(fb);
    if admit {
        let bytes = frame_bytes(fb);
        pool_lock
            .lock()
            .unwrap()
            .store(key, &fb.rgba[..bytes], Arc::default());
    }
}

/// Gets or renders a backdrop and returns reference-counted auxiliary segments.
#[inline]
pub fn get_or_render_with_segs(
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: impl FnOnce(&mut PixelFb, &mut Vec<[f32; 4]>),
) -> Arc<[[f32; 4]]> {
    let mut render = Some(render);
    get_or_render_with_segs_in(backdrop_pool(), fb, key, two_hit_admit, &mut |fb, segs| {
        render.take().expect("backdrop render closure consumed")(fb, segs);
    })
}

#[inline(never)]
fn get_or_render_with_segs_in(
    pool_lock: &Mutex<BackdropPool>,
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: &mut dyn FnMut(&mut PixelFb, &mut Vec<[f32; 4]>),
) -> Arc<[[f32; 4]]> {
    let bytes = frame_bytes(fb);
    let admit = {
        let mut pool = pool_lock.lock().unwrap();
        if let Some(segs) = pool.copy_hit(key, bytes, &mut fb.rgba) {
            return segs;
        }
        pool.note_miss(key, two_hit_admit)
    };
    let mut segs = Vec::new();
    render(fb, &mut segs);
    let segs = Arc::<[[f32; 4]]>::from(segs);
    if admit {
        let bytes = frame_bytes(fb);
        pool_lock
            .lock()
            .unwrap()
            .store(key, &fb.rgba[..bytes], Arc::clone(&segs));
    }
    segs
}

/// Gets or renders a backdrop plus screen-space auxiliary segments.
pub fn apply_with_segs(
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: impl FnOnce(&mut PixelFb, &mut Vec<[f32; 4]>),
    use_segs: impl FnOnce(&[[f32; 4]]),
) {
    let segs = get_or_render_with_segs(fb, key, two_hit_admit, render);
    use_segs(&segs);
}

/// Clears every cached backdrop, admission key, and auxiliary segment array.
pub fn clear_all() {
    backdrop_pool().lock().unwrap().clear();
}

/// Total cached RGBA byte count, excluding small metadata and auxiliary segments.
pub fn total_bytes() -> usize {
    backdrop_pool().lock().unwrap().total_bytes
}

#[cfg(test)]
fn render_test(
    pool_lock: &Mutex<BackdropPool>,
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: impl FnOnce(&mut PixelFb),
) {
    let mut render = Some(render);
    get_or_render_in(pool_lock, fb, key, two_hit_admit, &mut |fb| {
        render.take().expect("test render closure consumed")(fb);
    });
}

#[cfg(test)]
fn render_segs_test(
    pool_lock: &Mutex<BackdropPool>,
    fb: &mut PixelFb,
    key: BackdropKey,
    two_hit_admit: bool,
    render: impl FnOnce(&mut PixelFb, &mut Vec<[f32; 4]>),
) -> Arc<[[f32; 4]]> {
    let mut render = Some(render);
    get_or_render_with_segs_in(pool_lock, fb, key, two_hit_admit, &mut |fb, segs| {
        render.take().expect("test render closure consumed")(fb, segs);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tag: u16, params: u64) -> BackdropKey {
        BackdropKey {
            tag,
            w: 512,
            h: 512,
            pal_hash: 7,
            params,
        }
    }

    fn small_key(tag: u16) -> BackdropKey {
        BackdropKey {
            tag,
            w: 8,
            h: 8,
            pal_hash: 3,
            params: 1,
        }
    }

    fn sized_fb(w: usize, h: usize) -> PixelFb {
        let mut fb = PixelFb::default();
        fb.resize_no_clear(w, h);
        fb
    }

    #[test]
    fn hard_cap_evicts_lru_entries() {
        let pool = Mutex::new(BackdropPool::default());
        let mut fb = sized_fb(512, 512);
        for params in 0..13u64 {
            render_test(&pool, &mut fb, key(41, params), false, |fb| {
                fb.rgba.fill((params + 1) as u8);
            });
            assert!(pool.lock().unwrap().total_bytes <= MAX_BYTES);
        }
        assert_eq!(pool.lock().unwrap().total_bytes, MAX_BYTES);
        render_test(&pool, &mut fb, key(41, 12), false, |_| {
            panic!("newest entry should be cached")
        });
        let mut rendered = false;
        render_test(&pool, &mut fb, key(41, 0), false, |fb| {
            rendered = true;
            fb.rgba.fill(1);
        });
        assert!(rendered);
    }

    #[test]
    fn two_hit_admission_stores_only_repeated_misses() {
        let pool = Mutex::new(BackdropPool::default());
        let key = small_key(42);
        let mut fb = sized_fb(8, 8);
        let mut renders = 0usize;
        for _ in 0..2 {
            render_test(&pool, &mut fb, key, true, |fb| {
                renders += 1;
                fb.rgba.fill(9);
            });
        }
        fb.rgba.fill(0);
        render_test(&pool, &mut fb, key, true, |_| renders += 1);
        assert_eq!(renders, 2);
        assert_eq!(fb.rgba[0], 9);
    }

    #[test]
    fn apply_with_segs_replays_segments_on_repeated_hits() {
        let pool = Mutex::new(BackdropPool::default());
        let key = small_key(43);
        let mut fb = sized_fb(8, 8);
        let mut renders = 0usize;
        let segs = render_segs_test(&pool, &mut fb, key, false, |fb, segs| {
            renders += 1;
            fb.rgba.fill(12);
            segs.push([1.0, 2.0, 3.0, 4.0]);
            segs.push([5.0, 6.0, 7.0, 8.0]);
        });
        assert_eq!(segs.len(), 2);
        fb.rgba.fill(0);
        for _ in 0..2 {
            let hit = render_segs_test(&pool, &mut fb, key, false, |_, _| {
                panic!("cached backdrop should not render")
            });
            assert_eq!(hit[0], [1.0, 2.0, 3.0, 4.0]);
            assert_eq!(hit[1], [5.0, 6.0, 7.0, 8.0]);
        }
        assert_eq!(renders, 1);
        assert_eq!(fb.rgba[0], 12);
    }

    #[test]
    fn distinct_two_hit_misses_are_not_admitted() {
        let pool = Mutex::new(BackdropPool::default());
        let mut fb = sized_fb(8, 8);
        for params in 0..4u64 {
            let mut key = small_key(45);
            key.params = params;
            render_test(&pool, &mut fb, key, true, |fb| fb.rgba.fill(6));
            assert_eq!(pool.lock().unwrap().total_bytes, 0);
        }
    }

    #[test]
    fn small_entries_do_not_retain_oversized_evicted_capacity() {
        let pool = Mutex::new(BackdropPool::default());
        let mut large_fb = sized_fb(512, 512);
        for params in 0..12u64 {
            render_test(&pool, &mut large_fb, key(46, params), false, |fb| {
                fb.rgba.fill(2);
            });
        }
        assert_eq!(pool.lock().unwrap().total_bytes, MAX_BYTES);
        let small = small_key(46);
        let mut small_fb = sized_fb(8, 8);
        render_test(&pool, &mut small_fb, small, false, |fb| fb.rgba.fill(5));
        let capacity = pool
            .lock()
            .unwrap()
            .entries
            .get(&small)
            .unwrap()
            .rgba
            .capacity();
        assert!(capacity <= 8 * 8 * 4 * 2);
    }

    #[test]
    fn clear_all_resets_total_bytes() {
        let pool = Mutex::new(BackdropPool::default());
        let mut fb = sized_fb(8, 8);
        render_test(&pool, &mut fb, small_key(44), false, |fb| fb.rgba.fill(4));
        assert_eq!(pool.lock().unwrap().total_bytes, 8 * 8 * 4);
        pool.lock().unwrap().clear();
        assert_eq!(pool.lock().unwrap().total_bytes, 0);
    }
}
