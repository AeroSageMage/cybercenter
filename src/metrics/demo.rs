//! Deterministic host readings for the offline presentation.
use super::{
    CoreLoad, CpuLoad, Device, Filesystem, GpuInfo, GpuSample, Host, Identity, Memory, MountInfo,
    Sample, Task, ThermalSensor, Traffic,
};
use crate::model::Snapshot;
use std::{cell::RefCell, sync::Arc};

thread_local! {static LAST:RefCell<Option<(u64,u64,Snapshot)>>=const {RefCell::new(None)};}
pub(crate) fn snapshot(seed: u64, second: u64) -> Snapshot {
    LAST.with_borrow_mut(|cache| {
        if let Some((s, t, data)) = cache
            && (*s, *t) == (seed, second)
        {
            return data.clone();
        }
        let data = host(seed, second).snapshot("LOCAL DISPLAY DATA // host simulation", 0);
        *cache = Some((seed, second, data.clone()));
        data
    })
}
const MIB: f64 = 1048576.;
fn peak(t: f64, period: f64, width: f64) -> f64 {
    let d = (t + period / 2.).rem_euclid(period) - period / 2.;
    (-0.5 * (d / width).powi(2)).exp()
}
fn traffic(a: f64, b: f64) -> Traffic {
    Traffic {
        incoming: Some(a),
        outgoing: Some(b),
    }
}
fn sample(at: f64, phase: f64) -> Sample {
    let t = phase + at;
    let base =
        15. + 14. * (t * 0.14).sin().abs() + 31. * peak(t + 8., 37., 4.2) + 13. * peak(t, 15., 1.4);
    let cores: Vec<_> = (0..12)
        .map(|id| {
            let k = f64::from(id);
            let value = (base * (0.56 + 0.036 * k)
                + 37. * peak(t + 3. * k, 24., 3.)
                + 6. * (0.7 * t + k).sin())
            .clamp(0., 100.);
            let kern = (value * (0.18 + 0.08 * (t * 0.23 + k).sin().abs())).min(value);
            let wait = (0.8 + 3.5 * peak(t + k * 1.4, 22., 2.2)).min(100. - value);
            CoreLoad {
                id,
                busy: Some(value),
                kernel: Some(kern),
                wait: Some(wait),
                freq_ghz: Some(2.65 + (value / 100.) * 2.15),
            }
        })
        .collect();
    let busy = cores.iter().filter_map(|c| c.busy).sum::<f64>() / cores.len() as f64;
    let cpu = Some(CpuLoad {
        busy,
        kernel: busy * (0.20 + 0.08 * (t * 0.25).sin()),
        wait: 1.2 + 4. * peak(t + 1., 22., 2.),
    });
    let ram = Some(40. + 0.08 * (t * 0.8).rem_euclid(65.) + 2.5 * (t * 0.13).sin());
    let network = traffic(
        MIB * (0.31 + 3.8 * peak(t + 2., 32., 3.7) + 1.2 * peak(t, 13., 1.5)),
        MIB * (0.15 + 1.45 * peak(t + 10., 26., 4.) + 0.21 * (0.22 * t).sin().abs()),
    );
    let disk = traffic(
        MIB * (1.6 + 32. * peak(t - 7., 24., 1.8) + 11. * peak(t, 15., 0.9)),
        MIB * (0.8 + 19. * peak(t + 3., 29., 3.) + 3. * peak(t, 11., 1.3)),
    );
    let g0_busy =
        (26. + 38. * peak(t + 5., 31., 4.5) + 14. * (t * 0.21).sin().abs()).clamp(4., 98.);
    let g0_vram = (52. + 9. * (t * 0.07).sin() + g0_busy * 0.12).clamp(18., 92.);
    let g1_busy = (5. + 12. * peak(t - 3., 23., 2.4)).clamp(0., 60.);
    let gpus = vec![
        GpuSample {
            busy_pct: Some(g0_busy),
            vram_pct: Some(g0_vram),
            temp_c: Some(46. + g0_busy * 0.28),
            power_w: Some(24. + g0_busy * 1.32),
        },
        GpuSample {
            busy_pct: Some(g1_busy),
            vram_pct: Some(14. + g1_busy * 0.2),
            temp_c: Some(39. + g1_busy * 0.14),
            power_w: Some(7. + g1_busy * 0.18),
        },
    ];
    Sample {
        at,
        cpu,
        cores,
        ram,
        cached_pct: Some(18.4),
        swap_pct: Some(11.2),
        network,
        disk,
        gpus,
    }
}
fn demo_net_devices(v: Traffic, second: u64) -> Vec<Device> {
    [
        (
            "enp5s0",
            0.82,
            0.65,
            Some(2500),
            true,
            18_420_000_000u64,
            6_110_000_000u64,
        ),
        (
            "wlan0",
            0.13,
            0.25,
            Some(866),
            true,
            4_120_000_000,
            1_380_000_000,
        ),
        (
            "wg0",
            0.05,
            0.10,
            Some(1000),
            true,
            920_000_000,
            510_000_000,
        ),
    ]
    .into_iter()
    .map(|(name, rx, tx, speed, up, ti, to)| {
        let ri = v.incoming.map(|n| n * rx);
        let ro = v.outgoing.map(|n| n * tx);
        Device {
            name: name.into(),
            rate: Traffic {
                incoming: ri,
                outgoing: ro,
            },
            pps_in: ri.map(|b| b / 940.0),
            pps_out: ro.map(|b| b / 820.0),
            total_in: Some(ti + second * 420_000),
            total_out: Some(to + second * 190_000),
            errors: Some(0),
            link_mbps: speed,
            up: Some(up),
            busy_pct: None,
            temp_c: None,
        }
    })
    .collect()
}
fn demo_disk_devices(v: Traffic, second: u64) -> Vec<Device> {
    [("nvme0n1", 0.72, 0.83, 41.0), ("nvme1n1", 0.28, 0.17, 37.0)]
        .into_iter()
        .map(|(name, r, w, temp)| {
            let ri = v.incoming.map(|n| n * r);
            let ro = v.outgoing.map(|n| n * w);
            let busy =
                ((ri.unwrap_or(0.) + ro.unwrap_or(0.)) / (MIB * 65.0) * 100.0).clamp(1.0, 96.0);
            Device {
                name: name.into(),
                rate: Traffic {
                    incoming: ri,
                    outgoing: ro,
                },
                pps_in: ri.map(|b| b / 16384.0),
                pps_out: ro.map(|b| b / 16384.0),
                total_in: Some(142_000_000_000 + second * 1_800_000),
                total_out: Some(89_000_000_000 + second * 950_000),
                errors: None,
                link_mbps: None,
                up: None,
                busy_pct: Some(busy),
                temp_c: Some(temp + busy * 0.08),
            }
        })
        .collect()
}
fn demo_gpus(p: &Sample) -> Vec<GpuInfo> {
    let g0 = p.gpus.first().copied().unwrap_or_default();
    let g1 = p.gpus.get(1).copied().unwrap_or_default();
    let v0_tot = 8_u64 << 30;
    let v1_tot = 512_u64 << 20;
    let b0 = g0.busy_pct.unwrap_or(30.0);
    vec![
        GpuInfo {
            index: 0,
            card: "card1".into(),
            vendor: "AMD".into(),
            name: "AMD Radeon RX 6600 XT".into(),
            driver: "amdgpu".into(),
            pci_slot: "0000:03:00.0".into(),
            busy_pct: g0.busy_pct,
            vram_used: Some((v0_tot as f64 * g0.vram_pct.unwrap_or(50.0) / 100.0) as u64),
            vram_total: Some(v0_tot),
            gtt_used: Some(580_u64 << 20),
            gtt_total: Some(16_u64 << 30),
            sclk_mhz: Some(820.0 + b0 * 17.5),
            mclk_mhz: Some(1750.0 + (b0 > 20.0) as u8 as f64 * 250.0),
            temp_edge_c: g0.temp_c,
            temp_hotspot_c: g0.temp_c.map(|c| c + 9.5),
            power_w: g0.power_w,
            power_cap_w: Some(160.0),
            fan_rpm: Some((1150.0 + b0 * 16.0) as u32),
            fan_pct: Some((28.0 + b0 * 0.45).clamp(20.0, 95.0)),
        },
        GpuInfo {
            index: 1,
            card: "card0".into(),
            vendor: "AMD".into(),
            name: "AMD Radeon Vega Graphics (iGPU)".into(),
            driver: "amdgpu".into(),
            pci_slot: "0000:08:00.0".into(),
            busy_pct: g1.busy_pct,
            vram_used: Some((v1_tot as f64 * g1.vram_pct.unwrap_or(15.0) / 100.0) as u64),
            vram_total: Some(v1_tot),
            gtt_used: Some(42_u64 << 20),
            gtt_total: Some(16_u64 << 30),
            sclk_mhz: Some(400.0 + g1.busy_pct.unwrap_or(5.0) * 18.0),
            mclk_mhz: Some(1600.0),
            temp_edge_c: g1.temp_c,
            temp_hotspot_c: None,
            power_w: g1.power_w,
            power_cap_w: Some(35.0),
            fan_rpm: None,
            fan_pct: None,
        },
    ]
}
fn demo_tasks(cpu: f64) -> Vec<Task> {
    [
        (
            "render-worker",
            1482,
            1,
            'R',
            12,
            0.34,
            2140,
            "/usr/bin/render-worker --threads=12 --vk-queue=async",
        ),
        (
            "rustc",
            3641,
            3590,
            'R',
            16,
            0.23,
            1480,
            "rustc --crate-name cybercenter --edition=2024 -C opt-level=3",
        ),
        (
            "compositor",
            1051,
            980,
            'S',
            8,
            0.11,
            860,
            "/usr/bin/wayland-compositor --drm-atomic --vrr",
        ),
        (
            "indexer",
            2227,
            1,
            'S',
            6,
            0.09,
            540,
            "/usr/lib/telemetry/indexer --watch /srv/data",
        ),
        (
            "ghostty",
            1814,
            1051,
            'S',
            9,
            0.06,
            412,
            "/usr/bin/ghostty --gtk-single-instance=true",
        ),
        (
            "postgres",
            912,
            1,
            'S',
            4,
            0.04,
            720,
            "postgres: writer process /var/lib/postgres/data",
        ),
        (
            "pipewire",
            936,
            910,
            'S',
            5,
            0.03,
            96,
            "/usr/bin/pipewire --config=rt-lowlatency.conf",
        ),
        (
            "cybercenter",
            4112,
            1814,
            'R',
            4,
            0.02,
            14,
            "./target/release/cybercenter --fps 30",
        ),
        (
            "wireguard-d",
            614,
            1,
            'S',
            2,
            0.015,
            28,
            "wg-daemon --iface wg0 --keepalive 25",
        ),
        (
            "journald",
            421,
            1,
            'S',
            1,
            0.01,
            64,
            "/usr/lib/systemd/systemd-journald",
        ),
        (
            "nvme-sync",
            288,
            2,
            'D',
            1,
            0.008,
            12,
            "[kworker/u24:2+nvme-wq]",
        ),
        (
            "dbus-broker",
            512,
            1,
            'S',
            2,
            0.005,
            18,
            "/usr/bin/dbus-broker --log 4",
        ),
    ]
    .into_iter()
    .map(|(name, pid, ppid, state, threads, share, mib, cmd)| Task {
        pid,
        ppid,
        state,
        threads,
        name: name.into(),
        cmdline: cmd.into(),
        cpu: Some(12. * cpu * share),
        rss: Some(mib * 1048576),
    })
    .collect()
}
fn host(seed: u64, second: u64) -> Host {
    let phase = (seed % 997) as f64 * 0.41;
    let end = (second % 86400) as f64 + 60.;
    let history: Vec<_> = (0..=60)
        .map(|i| Arc::new(sample(end - 60. + f64::from(i), phase)))
        .collect();
    let p = history.last().expect("demo has a complete history");
    let cpu = p.cpu.unwrap().busy;
    let total = 32_u64 << 30;
    let avail = (total as f64 * (1. - p.ram.unwrap() / 100.)) as u64;
    let used = total.saturating_sub(avail);
    let cached = 5_881_528_320u64;
    let slab = 1_620_000_000u64;
    let shmem = 1_440_000_000u64;
    let anon = used.saturating_sub(slab + shmem / 2);
    let memory = Memory {
        total: Some(total),
        available: Some(avail),
        free: Some(avail.saturating_sub(cached / 2)),
        buffers: Some(320_u64 << 20),
        cached: Some(cached),
        active: Some(anon * 62 / 100),
        inactive: Some(anon * 38 / 100 + cached / 2),
        anon: Some(anon),
        shmem: Some(shmem),
        slab: Some(slab),
        reclaimable: Some(slab * 68 / 100),
        dirty: Some(48_u64 << 20),
        writeback: Some(2_u64 << 20),
        page_tables: Some(146_u64 << 20),
        swap_total: Some(4_u64 << 30),
        swap_free: Some(3_580_000_000),
        zswapped: Some(184_u64 << 20),
    };
    let root = Filesystem {
        total: 512_u64 << 30,
        used: 201_u64 << 30,
        available: 294_u64 << 30,
    };
    let gpus = demo_gpus(p);
    let g0_temp = gpus[0].temp_edge_c.unwrap_or(54.0);
    Host {
        identity: Arc::new(Identity {
            hostname: "phosphor-07".into(),
            kernel: "6.12.0-demo".into(),
            processor: "12-core demo processor".into(),
        }),
        uptime: Some(5 * 86400 + 8 * 3600 + second),
        load: Some([cpu * 0.09, 3.18, 2.84]),
        processes: Some(186),
        runnable: Some(4),
        blocked: Some(1),
        switches: Some(2900. + cpu * 13.),
        interrupts: Some(8400. + cpu * 42.),
        pressure: [Some(2.8 + cpu * 0.03), Some(0.45), Some(1.4)],
        pressure_full: [Some(0.0), Some(0.12), Some(0.35)],
        hardware: super::Hardware {
            cpu_celsius: Some(47. + cpu * 0.21),
            clock_ghz: Some(3.72 + cpu * 0.011),
            root: Some(root),
            mounts: vec![
                MountInfo {
                    mount: "/".into(),
                    fs: root,
                },
                MountInfo {
                    mount: "/home".into(),
                    fs: Filesystem {
                        total: 2048_u64 << 30,
                        used: 1218_u64 << 30,
                        available: 830_u64 << 30,
                    },
                },
                MountInfo {
                    mount: "/boot".into(),
                    fs: Filesystem {
                        total: 1_u64 << 30,
                        used: 268_u64 << 20,
                        available: 756_u64 << 20,
                    },
                },
            ],
            sensors: vec![
                ThermalSensor {
                    label: "CPU Tdie".into(),
                    celsius: 47. + cpu * 0.21,
                },
                ThermalSensor {
                    label: "GPU Edge".into(),
                    celsius: g0_temp,
                },
                ThermalSensor {
                    label: "NVMe0".into(),
                    celsius: 42.0,
                },
                ThermalSensor {
                    label: "NVMe1".into(),
                    celsius: 38.0,
                },
            ],
        },
        memory,
        gpus,
        interfaces: Some(demo_net_devices(p.network, second)),
        disks: Some(demo_disk_devices(p.disk, second)),
        tasks: demo_tasks(cpu),
        history,
    }
}
