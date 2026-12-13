//! Deterministic + interactive OPSEC mainframe breach & auto-clicker simulation core.
//!
//! Zero per-frame allocations. In `--demo` mode, `session_entropy` is 0 so frames
//! are 100% deterministic for fixed `(seed, tick, ctrl)`. In live/default mode,
//! wall-clock + PID entropy randomizes attack waves, vectors, and procedural code.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum OpsecMode {
    #[default]
    Breach,
    Maze3d,
    Pipes4d,
    Terminal,
    ZeroDay,
    Onion,
}

impl OpsecMode {
    pub const ALL: [Self; 6] = [
        Self::Breach,
        Self::Maze3d,
        Self::Pipes4d,
        Self::Terminal,
        Self::ZeroDay,
        Self::Onion,
    ];

    pub const fn step(self, forward: bool) -> Self {
        let n = Self::ALL.len();
        let i = self.index() as usize;
        let next = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        Self::ALL[next]
    }

    pub const fn index(self) -> u8 {
        match self {
            Self::Breach => 0,
            Self::Maze3d => 1,
            Self::Pipes4d => 2,
            Self::Terminal => 3,
            Self::ZeroDay => 4,
            Self::Onion => 5,
        }
    }

    pub const fn from_index(index: u8) -> Self {
        Self::ALL[(index as usize) % Self::ALL.len()]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Breach => "Breach",
            Self::Maze3d => "Maze3D",
            Self::Pipes4d => "Pipes4D",
            Self::Terminal => "Term",
            Self::ZeroDay => "0-Day",
            Self::Onion => "Onion",
        }
    }

    pub const fn full_name(self) -> &'static str {
        match self {
            Self::Breach => "Mainframe Breach",
            Self::Maze3d => "3D Maze Worm Hunt",
            Self::Pipes4d => "4D Immune Pipes",
            Self::Terminal => "Breach Terminal",
            Self::ZeroDay => "Zero-Day Memory Matrix",
            Self::Onion => "Darknet Onion Trace",
        }
    }
}

/// Compact per-widget interactive controller stored in `ViewState::opsec_ctrls`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct OpsecCtrl {
    pub mode: OpsecMode,
    pub salt: u64,
    pub strikes: u32,
    pub last_strike_tick: u64,
    pub intensity: u8,
}

impl Default for OpsecCtrl {
    fn default() -> Self {
        Self {
            mode: OpsecMode::Breach,
            salt: 0,
            strikes: 0,
            last_strike_tick: 0,
            intensity: 3,
        }
    }
}

impl OpsecCtrl {
    pub fn step_mode(&mut self, forward: bool) {
        self.mode = self.mode.step(forward);
    }

    pub fn shuffle(&mut self) {
        self.salt = self.salt.wrapping_add(1);
    }

    pub fn trigger_strike(&mut self, tick: u64) {
        self.strikes = self.strikes.saturating_add(1);
        self.last_strike_tick = tick.max(1);
    }

    pub fn adjust_intensity(&mut self, delta: i8) {
        let next = (self.intensity as i16 + i16::from(delta)).clamp(1, 5) as u8;
        self.intensity = next;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BattlePhase {
    Recon,
    FirewallDrill,
    BreachSpike,
    GlitchAlert,
    CounterSurge,
    Patched,
}

impl BattlePhase {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Recon => "RECON",
            Self::FirewallDrill => "DRILL",
            Self::BreachSpike => "BREACH!",
            Self::GlitchAlert => "ALERT!!",
            Self::CounterSurge => "COUNTER",
            Self::Patched => "PATCHED",
        }
    }

    pub const fn is_danger(self) -> bool {
        matches!(self, Self::BreachSpike | Self::GlitchAlert)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BattleSnap {
    pub seed: u64,
    pub tick: u64,
    pub time: f32,
    pub wave: u32,
    pub phase: BattlePhase,
    pub phase_t: f32,
    pub firewall: [f32; 4],
    pub integrity: f32,
    pub threat: f32,
    pub emergency: f32,
    pub glitch: f32,
    pub strike_pulse: f32,
    pub auto_pulse: f32,
    pub ops_per_sec: u64,
    pub auto_tier: u8,
    pub tier_name: &'static str,
    pub threat_name: &'static str,
    pub blocked: u64,
    pub purged: u64,
    pub patched: u64,
    pub combo: u32,
    pub intensity: u8,
}

const TIER_NAMES: [&str; 9] = [
    "SYN-SHIELD",
    "ICE-BREAKER",
    "HONEYPOT-MESH",
    "PHAGOCYTE-SWARM",
    "ASLR-SCRAMBLER",
    "BPF-HOTPATCH",
    "DARK-SINKHOLE",
    "QUANTUM-ENTROPY",
    "AEGIS-9001",
];

const THREAT_NAMES: [&str; 10] = [
    "WORM.HYDRA.X",
    "CVE-2099-9001",
    "RING0.ROOTKIT",
    "HEAP.VIPER.64",
    "ZERO.GHOST.RCE",
    "SHADOW.BGP.HIJ",
    "SYN.LEVIATHAN",
    "ROP.CHIMERA",
    "DARK.ONION.C2",
    "SHOR.CRACKER",
];

#[inline(always)]
pub fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[inline(always)]
pub fn unit_f32(x: u64) -> f32 {
    ((x & 0x00ff_ffff) as f32) * (1.0 / 16_777_216.0)
}

pub fn session_entropy(demo: bool) -> u64 {
    if demo {
        return 0;
    }
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let ns = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
        mix64(ns ^ (u64::from(std::process::id()) << 32))
    })
}

pub fn effective_seed(base_seed: u64, demo: bool, salt: u64) -> u64 {
    mix64(base_seed ^ session_entropy(demo) ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

fn phase_from_cycle(pos: u64, period: u64) -> (BattlePhase, f32) {
    let f = (pos as f32) / (period.max(1) as f32);
    let (phase, start, end): (BattlePhase, f32, f32) = if f < 0.14 {
        (BattlePhase::Recon, 0.0, 0.14)
    } else if f < 0.36 {
        (BattlePhase::FirewallDrill, 0.14, 0.36)
    } else if f < 0.56 {
        (BattlePhase::BreachSpike, 0.36, 0.56)
    } else if f < 0.70 {
        (BattlePhase::GlitchAlert, 0.56, 0.70)
    } else if f < 0.88 {
        (BattlePhase::CounterSurge, 0.70, 0.88)
    } else {
        (BattlePhase::Patched, 0.88, 1.0)
    };
    let span = (end - start).max(0.001);
    (phase, ((f - start) / span).clamp(0.0, 1.0))
}

fn firewall_layers(
    phase: BattlePhase,
    pt: f32,
    wave_seed: u64,
    strike_boost: f32,
    intensity: f32,
) -> [f32; 4] {
    let dmg = match phase {
        BattlePhase::Recon => 0.12 + 0.10 * pt,
        BattlePhase::FirewallDrill => 0.22 + 0.42 * pt,
        BattlePhase::BreachSpike => 0.64 + 0.30 * pt,
        BattlePhase::GlitchAlert => 0.92 - 0.12 * pt,
        BattlePhase::CounterSurge => (0.80 * (1.0 - pt)).max(0.08),
        BattlePhase::Patched => 0.06 * (1.0 - pt),
    } * intensity;
    let weights = [1.05_f32, 0.78, 0.48, 0.24];
    let mut out = [100.0_f32; 4];
    for (i, &w) in weights.iter().enumerate() {
        let jitter = (unit_f32(mix64(wave_seed ^ (i as u64 + 17))) - 0.5) * 10.0;
        let hp = 100.0 - dmg * w * 86.0 + strike_boost * 28.0 + jitter * dmg;
        out[i] = hp.clamp(6.0, 100.0);
    }
    out
}

fn strike_envelope(tick: u64, ctrl: OpsecCtrl, phase: BattlePhase, pt: f32) -> f32 {
    let manual = if ctrl.last_strike_tick > 0 && tick >= ctrl.last_strike_tick {
        let age = tick - ctrl.last_strike_tick;
        if age < 26 {
            1.0 - (age as f32 / 26.0)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let auto_surge = match phase {
        BattlePhase::CounterSurge => (1.0 - (pt - 0.25).abs() * 2.2).clamp(0.0, 0.85),
        BattlePhase::Patched if pt < 0.35 => 0.45 * (1.0 - pt / 0.35),
        _ => 0.0,
    };
    manual.max(auto_surge)
}

fn emergency_and_glitch(phase: BattlePhase, pt: f32, strike_pulse: f32) -> (f32, f32) {
    let suppress = (1.0 - strike_pulse * 0.72).clamp(0.18, 1.0);
    let (em, gl) = match phase {
        BattlePhase::Recon => (0.0, 0.0),
        BattlePhase::FirewallDrill => (0.14 * pt, 0.0),
        BattlePhase::BreachSpike => (0.48 + 0.46 * pt, 0.22 + 0.48 * pt),
        BattlePhase::GlitchAlert => (0.95 - 0.15 * pt, 0.85 - 0.25 * pt),
        BattlePhase::CounterSurge => (0.45 * (1.0 - pt), 0.30 * (1.0 - pt)),
        BattlePhase::Patched => (0.0, 0.0),
    };
    (
        (em * suppress).clamp(0.0, 1.0),
        (gl * suppress).clamp(0.0, 1.0),
    )
}

/// Evaluates the full OPSEC mainframe battle snapshot for `(seed, tick, ctrl)`.
pub fn sample(base_seed: u64, tick: u64, demo: bool, ctrl: OpsecCtrl) -> BattleSnap {
    let seed = effective_seed(base_seed, demo, ctrl.salt);
    let intensity = ctrl.intensity.clamp(1, 5);
    let period = (255u64).saturating_sub(u64::from(intensity) * 20).max(150);
    let wave = (tick / period) as u32 + 1;
    let wave_seed = mix64(seed ^ u64::from(wave).wrapping_mul(0x517c_c1b7_2722_0a95));
    let (phase, phase_t) = phase_from_cycle(tick % period, period);
    let strike_pulse = strike_envelope(tick, ctrl, phase, phase_t);
    let (emergency, glitch) = emergency_and_glitch(phase, phase_t, strike_pulse);
    let inten_scale = 0.78 + f32::from(intensity) * 0.10;
    let firewall = firewall_layers(phase, phase_t, wave_seed, strike_pulse, inten_scale);
    let integrity =
        (firewall[0] * 0.15 + firewall[1] * 0.22 + firewall[2] * 0.30 + firewall[3] * 0.33)
            .clamp(0.0, 100.0);
    let threat = ((100.0 - integrity) / 88.0 + emergency * 0.35).clamp(0.05, 1.0);
    let auto_tier = ((wave / 2) + (ctrl.strikes / 3) + u32::from(intensity / 2)).clamp(1, 9) as u8;
    let cadence = (15u64).saturating_sub(u64::from(auto_tier)).max(4);
    let auto_pulse = 1.0 - ((tick % cadence) as f32 / cadence as f32);
    let ops_per_sec = 420
        + u64::from(auto_tier) * 690
        + u64::from(ctrl.strikes) * 185
        + u64::from(intensity) * 240
        + (tick / 12) % 97
        + if strike_pulse > 0.2 { 1_337 } else { 0 };
    let blocked = tick * (3 + u64::from(auto_tier)) / 2 + u64::from(ctrl.strikes) * 64 + 108;
    let purged = u64::from(wave.saturating_sub(1)) * 3 + (tick / 45) + u64::from(ctrl.strikes);
    let patched = tick / 11 + u64::from(ctrl.strikes) * 4 + 12;
    let combo = (1
        + u32::from(auto_tier)
        + (ctrl.strikes * 2)
        + u32::from(phase == BattlePhase::CounterSurge) * 4)
        .min(99);
    BattleSnap {
        seed,
        tick,
        time: tick as f32 * (1.0 / 30.0),
        wave,
        phase,
        phase_t,
        firewall,
        integrity,
        threat,
        emergency,
        glitch,
        strike_pulse,
        auto_pulse,
        ops_per_sec,
        auto_tier,
        tier_name: TIER_NAMES[(auto_tier as usize - 1).min(TIER_NAMES.len() - 1)],
        threat_name: THREAT_NAMES[(wave_seed as usize) % THREAT_NAMES.len()],
        blocked,
        purged,
        patched,
        combo,
        intensity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_stepping_and_indices_round_trip() {
        for mode in OpsecMode::ALL {
            assert_eq!(OpsecMode::from_index(mode.index()), mode);
            assert_eq!(mode.step(true).step(false), mode);
            assert!(!mode.label().is_empty());
            assert!(!mode.full_name().is_empty());
        }
    }

    #[test]
    fn battle_cycles_through_danger_glitch_and_patch_deterministically() {
        let ctrl = OpsecCtrl::default();
        let a = sample(42, 120, true, ctrl);
        let b = sample(42, 120, true, ctrl);
        assert_eq!(a.wave, b.wave);
        assert_eq!(a.phase, b.phase);
        assert_eq!(a.ops_per_sec, b.ops_per_sec);

        let mut saw_danger = false;
        let mut saw_glitch = false;
        let mut saw_patched = false;
        for tick in 0..240 {
            let s = sample(42, tick, true, ctrl);
            saw_danger |= s.phase.is_danger() && s.emergency > 0.5;
            saw_glitch |= s.glitch > 0.4;
            saw_patched |= s.phase == BattlePhase::Patched;
        }
        assert!(saw_danger && saw_glitch && saw_patched);
    }

    #[test]
    fn manual_strike_boosts_ops_and_triggers_pulse() {
        let base = OpsecCtrl::default();
        let mut struck = base;
        struck.trigger_strike(100);
        let s0 = sample(7, 102, true, base);
        let s1 = sample(7, 102, true, struck);
        assert!(s1.strike_pulse > 0.8);
        assert!(s1.ops_per_sec > s0.ops_per_sec);
        assert!(s1.integrity >= s0.integrity);
    }
}
