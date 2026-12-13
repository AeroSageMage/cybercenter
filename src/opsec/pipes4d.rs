//! A sliding window of four orthogonal walks through a rotating hypercube.
use super::{BattlePhase, BattleSnap, OpsecColors, lerp_rgb, sim};
use crate::{holo::fb::PixelFb, scenes::SceneState};
use ratatui::{buffer::Buffer, layout::Rect};
use std::{cell::RefCell, f32::consts::TAU};

const BRANCHES: usize = 4;
const EDGES: usize = 18;
const CYAN: [u8; 3] = [106, 237, 255];
const VIOLET: [u8; 3] = [167, 123, 255];
type Point4 = [f32; 4];
type Point2 = (f32, f32);

#[derive(Clone, Copy, Default)]
struct Projected {
    xy: Point2,
    z: f32,
    w: f32,
    scale: f32,
}

struct Lens {
    rotations: [Point2; 4],
    center: Point2,
    zoom: f32,
}

fn rotate(p: &mut Point4, a: usize, b: usize, (s, c): Point2) {
    (p[a], p[b]) = (p[a] * c - p[b] * s, p[a] * s + p[b] * c);
}

impl Lens {
    fn new(w: usize, h: usize, time: f32) -> Self {
        let rotations = [
            0.31 * time + 0.43,
            0.23 * time - 0.68,
            0.17 * time + 0.86,
            0.14 * time + 0.39,
        ]
        .map(f32::sin_cos);
        Self {
            rotations,
            center: (w as f32 * 0.5, h as f32 * 0.5),
            zoom: 1.0,
        }
    }

    fn project(&self, mut p: Point4) -> Projected {
        rotate(&mut p, 0, 3, self.rotations[0]);
        rotate(&mut p, 1, 3, self.rotations[1]);
        rotate(&mut p, 2, 3, self.rotations[2]);
        rotate(&mut p, 0, 2, self.rotations[3]);
        let [x, y, z, w] = p;
        // Even cage vertices have norm 4.32. Both perspective eyes
        // stay outside the rotating hull, including after W magnification.
        let from_w = 9.0 / (9.0 - w);
        let z = z * from_w;
        let from_z = 10.0 / (10.0 - z);
        let scale = from_w * from_z;
        let extent = scale * self.zoom;
        Projected {
            xy: (self.center.0 + x * extent, self.center.1 + y * extent),
            z,
            w,
            scale,
        }
    }

    fn cage(&mut self, fb: &mut PixelFb, cols: &OpsecColors) {
        let corners: [Point4; 16] = std::array::from_fn(|i| {
            std::array::from_fn(|axis| if i & (1 << axis) == 0 { -2.16 } else { 2.16 })
        });
        // Fit the projected hull, preserving aspect and leaving room for bloom.
        let mut radius = 0.0_f32;
        for p in corners {
            let (x, y) = self.project(p).xy;
            radius = radius
                .max(((x - self.center.0) / self.center.0).abs())
                .max(((y - self.center.1) / self.center.1).abs());
        }
        self.zoom *= 0.96 / radius;
        let vertices = corners.map(|p| self.project(p).xy);
        for (i, &a) in vertices.iter().enumerate() {
            for bit in [1, 2, 4, 8] {
                if i & bit == 0 {
                    let color = if bit == 8 { VIOLET } else { cols.secondary };
                    fb.line_aa(a, vertices[i | bit], color, 0.45, 0.0, 0.23, true);
                }
            }
        }
    }
}

// The axis clock advances once every four steps. Each excursion starts
// and ends at zero, so its sign can change without a jump or a random walk
// replay. Sampling any tick, even backwards, costs the same.
fn junction(seed: u64, step: u64) -> Point4 {
    std::array::from_fn(|axis| {
        let lane = sim::mix64(seed ^ (axis as u64 + 1));
        let count = (step + 3 - axis as u64) / 4 + (lane & 3);
        let sign = if sim::mix64(lane ^ (count / 4)) & 1 == 0 {
            1.0
        } else {
            -1.0
        };
        [0.0, 1.0, 2.0, 1.0][(count % 4) as usize] * sign
    })
}

struct Branch {
    nodes: [Point4; EDGES + 1],
    start: f32,
    target: usize,
    infection: f32,
    swarm: f32,
}

impl Branch {
    fn new(snap: &BattleSnap, index: usize) -> Self {
        let seed = sim::mix64(snap.seed ^ (index as u64 + 1));
        let clock = snap.time * (1.72 + index as f32 * 0.13) + index as f32 * 2.0 + 1.0;
        let first = clock as u64;
        let nodes = std::array::from_fn(|i| junction(seed, first + i as u64));
        // A virus stays on the same world junction for eight steps. It
        // dissolves before the next one attaches farther along the walk.
        let target = 13 - (first % 8) as usize;
        let age = (clock / 8.0).fract();
        let alive = (age * 10.0).min((1.0 - age) * 7.0).min(1.0);
        let cleanse = match snap.phase {
            BattlePhase::CounterSurge => (snap.phase_t * 2.5).min(1.0),
            BattlePhase::Patched => 1.0 - snap.phase_t,
            _ => 0.0,
        };
        let clean = cleanse.max(snap.strike_pulse);
        let swarm = ((age - 0.4) * 2.3).clamp(0.0, 1.0) * ((1.0 - age) * 8.0).min(1.0);
        Self {
            nodes,
            start: clock.fract(),
            target,
            infection: alive * (1.0 - clean) * (1.0 - 0.55 * snap.auto_pulse),
            swarm: swarm.max(clean * alive) * 0.94,
        }
    }

    fn at(&self, distance: f32) -> Point4 {
        let d = distance.clamp(self.start, self.start + (EDGES - 1) as f32);
        let i = (d as usize).min(EDGES - 1);
        let (a, b) = (self.nodes[i], self.nodes[i + 1]);
        std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * (d - i as f32))
    }

    fn segments(&self, lens: &Lens, output: &mut [Segment; EDGES]) {
        let mut a = lens.project(self.at(self.start));
        for (i, segment) in output.iter_mut().enumerate() {
            let b = lens.project(self.at((i + 1) as f32));
            let near = i.abs_diff(self.target).min((i + 1).abs_diff(self.target));
            let infection = self.infection * [1.0, 0.45, 0.12, 0.0][near.min(3)];
            *segment = Segment { a, b, infection };
            a = b;
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Segment {
    a: Projected,
    b: Projected,
    infection: f32,
}

thread_local! {
    static PIPES: RefCell<[Segment; BRANCHES * EDGES]> =
        RefCell::new([Segment::default(); BRANCHES * EDGES]);
}

fn spectrum(w: f32, cols: &OpsecColors) -> [u8; 3] {
    let tint = lerp_rgb(cols.secondary, cols.primary, (w + 2.6) * 0.42);
    let violet = lerp_rgb(tint, VIOLET, w * 0.6);
    lerp_rgb(violet, cols.white, (w - 1.5) * 0.52)
}

impl Segment {
    fn depth(&self) -> f32 {
        self.a.z + self.b.z
    }

    fn draw(&self, fb: &mut PixelFb, cols: &OpsecColors, unit: f32) {
        let (a, b) = (self.a, self.b);
        let color = spectrum(0.5 * (a.w + b.w), cols);
        let tint = lerp_rgb(color, cols.danger, self.infection);
        let r = (unit * 0.5 * (a.scale + b.scale)).clamp(0.46, 3.8);
        let light = (0.52 + 0.042 * self.depth()).clamp(0.28, 0.94);
        fb.line_aa(a.xy, b.xy, tint, r, 1.4 * r, light, false);
        fb.line_aa(a.xy, b.xy, tint, 0.46, 0.0, light * 0.68, true);
        let (x, y) = b.xy;
        let node = lerp_rgb(spectrum(b.w, cols), cols.danger, self.infection);
        fb.dot_glow(x, y, node, r * 1.23, r * 1.7, light, false);
        fb.ring_aa(x, y, r * 1.46, node, 0.46, 0.0, 0.73, true);
        fb.dot_glow(
            x - 0.32 * r,
            y - 0.4 * r,
            cols.white,
            r * 0.35,
            0.45,
            light,
            true,
        );
    }
}

fn virus(
    fb: &mut PixelFb,
    p: Projected,
    infection: f32,
    angle: f32,
    unit: f32,
    cols: &OpsecColors,
) {
    if infection < 0.025 {
        return;
    }
    let (x, y) = p.xy;
    let r = (unit * 4.3 * p.scale).max(1.9) * (0.55 + 0.45 * infection);
    let alpha = (infection * 1.6).min(1.0);
    let (mut s, mut c) = angle.sin_cos();
    let (ds, dc) = (TAU / 9.0).sin_cos();
    for i in 0..9 {
        let len = if i % 2 == 0 { 1.95 * r } else { 1.48 * r };
        let tip = (x + c * len, y + s * len);
        fb.line_aa(p.xy, tip, cols.danger, 0.6, 0.55, alpha, false);
        fb.dot_glow(tip.0, tip.1, cols.danger_hot, r * 0.15, 0.6, alpha, false);
        (s, c) = (s * dc + c * ds, c * dc - s * ds);
    }
    fb.dot_glow(x, y, cols.danger, r, r * 0.92, alpha, false);
    fb.ring_aa(x, y, r * 0.79, cols.danger_hot, 0.56, 0.6, alpha, true);
    fb.dot_glow(x, y, cols.danger_dim, r * 0.47, 0.3, alpha, false);
}

fn pulse(snap: &BattleSnap) -> f32 {
    let surge = if snap.phase == BattlePhase::CounterSurge {
        1.0 - (snap.time * 2.6).fract()
    } else {
        0.0
    };
    surge
        .max(snap.strike_pulse)
        .max((snap.auto_pulse * 2.0 - 1.0).max(0.0))
}

fn phagocyte(
    fb: &mut PixelFb,
    branch: &Branch,
    lens: &Lens,
    i: usize,
    snap: &BattleSnap,
    cols: &OpsecColors,
    unit: f32,
) {
    let phase = snap.time * (0.87 + 0.043 * i as f32) + i as f32 * 2.4;
    let (wave, slope) = phase.sin_cos();
    let cruising = branch.start + 8.5 + wave * 8.0;
    let attack = branch.target as f32 + wave * 0.58;
    let distance = cruising + (attack - cruising) * branch.swarm;
    let p = lens.project(branch.at(distance));
    let (x, y) = p.xy;
    let r = (unit * 1.72 * p.scale).max(0.94);
    let power = pulse(snap);
    // Split the wake at the elbow so it follows the pipe through turns.
    let tail = distance - 0.74 * slope.signum();
    let elbow = distance.min(tail).ceil().min(distance.max(tail));
    let bend = lens.project(branch.at(elbow)).xy;
    let end = lens.project(branch.at(tail)).xy;
    let glow = if cols.red_theme { cols.patch } else { CYAN };
    fb.line_aa(end, bend, glow, r * 0.32, 0.7, 0.35, true);
    fb.line_aa(bend, p.xy, glow, r * 0.4, 0.85, 0.64, true);
    fb.dot_glow(x, y, glow, r, r * 1.8, 0.92, true);
    fb.dot_glow(x, y, cols.white, r * 0.75, 0.45, 1.0, false);
    if power > 0.02 {
        fb.ring_aa(
            x,
            y,
            r * (1.4 + 5.5 * (1.0 - power)),
            cols.patch,
            0.54,
            0.48,
            power * 0.82,
            true,
        );
    }
}

fn draw(fb: &mut PixelFb, snap: &BattleSnap, cols: &OpsecColors) {
    let mut lens = Lens::new(fb.w, fb.h, snap.time);
    lens.cage(fb, cols);
    let unit = (fb.w.min(fb.h) as f32 * 0.0045).clamp(0.52, 2.5);
    let branches: [Branch; BRANCHES] = std::array::from_fn(|i| Branch::new(snap, i));
    PIPES.with_borrow_mut(|pipes| {
        for (branch, chunk) in branches.iter().zip(pipes.as_chunks_mut::<EDGES>().0) {
            branch.segments(&lens, chunk);
        }
        pipes.sort_unstable_by(|a, b| a.depth().total_cmp(&b.depth()));
        for pipe in pipes.iter() {
            pipe.draw(fb, cols, unit);
        }
    });
    for (i, branch) in branches.iter().enumerate() {
        let p = lens.project(branch.nodes[branch.target]);
        virus(
            fb,
            p,
            branch.infection,
            snap.time * 2.3 + i as f32,
            unit,
            cols,
        );
    }
    for i in 0..14 {
        phagocyte(fb, &branches[i % BRANCHES], &lens, i, snap, cols, unit);
    }
}

pub fn render(
    buf: &mut Buffer,
    body: Rect,
    state: &SceneState,
    snap: &BattleSnap,
    cols: &OpsecColors,
) {
    super::present_pixel_view(buf, body, state, snap, cols, 3, |fb| draw(fb, snap, cols));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projected_hull_is_finite_and_fits_the_frame() {
        let mut fb = PixelFb::default();
        fb.resize_clear(160, 100);
        let cols = OpsecColors::from_palette(crate::theme::pal());
        for t in 0..40 {
            let mut lens = Lens::new(fb.w, fb.h, t as f32 * 0.4);
            lens.cage(&mut fb, &cols);
            assert!(lens.zoom > 7.0);
            for i in 0..16 {
                let p = lens.project(std::array::from_fn(|axis| {
                    if i & (1 << axis) == 0 { -2.16 } else { 2.16 }
                }));
                assert!((0.0..160.0).contains(&p.xy.0));
                assert!((0.0..100.0).contains(&p.xy.1));
                assert!([p.z, p.w, p.scale].into_iter().all(f32::is_finite));
            }
        }
    }

    #[test]
    fn steps_are_bounded_orthogonal_and_regenerate_continuously() {
        for step in 0..256 {
            let a = junction(71, step);
            let b = junction(71, step + 1);
            assert!(a.iter().all(|v| v.abs() <= 2.0));
            assert_eq!(
                a.into_iter()
                    .zip(b)
                    .map(|(x, y)| (x - y).abs())
                    .sum::<f32>(),
                1.0
            );
        }
        let mut snap = sim::sample(7, 0, true, Default::default());
        snap.time = 0.9999 / 1.72;
        let before = Branch::new(&snap, 0);
        snap.time = 1.0001 / 1.72;
        let after = Branch::new(&snap, 0);
        assert_eq!(before.nodes[1..], after.nodes[..EDGES]);
        assert_eq!(before.nodes[before.target], after.nodes[after.target]);
    }

    #[test]
    fn strike_sanitizes_both_incident_pipes() {
        let mut snap = sim::sample(7, 20, true, Default::default());
        let branch = Branch::new(&snap, 0);
        let lens = Lens::new(160, 100, snap.time);
        let mut segments = [Segment::default(); EDGES];
        branch.segments(&lens, &mut segments);
        assert!(segments[branch.target - 1].infection > 0.0);
        assert!(segments[branch.target].infection > 0.0);
        snap.strike_pulse = 1.0;
        Branch::new(&snap, 0).segments(&lens, &mut segments);
        assert!(segments.iter().all(|s| s.infection == 0.0));
    }

    #[test]
    fn terminal_sizes_ascii_and_repeatability() {
        crate::opsec::maze3d::check_frames(render);
    }
}
