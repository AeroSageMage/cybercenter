use flate2::{Compression, write::ZlibEncoder};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const INPUTS: &[&str] = &[
    "src/providers/fixtures/ocean_ais/ocean-lanes.bin",
    "src/providers/fixtures/ocean_ais/coasts.txt",
    "src/providers/fixtures/ocean_ais/kystverket-cargo.json",
    "src/providers/fixtures/ocean_ais/baltic-capture.json",
    "src/providers/fixtures/solar_butterfly/solar-butterfly.cbf",
    "src/providers/fixtures/ridgecrest/catalog.csv",
    "src/providers/fixtures/ridgecrest/grid.csv",
    "src/providers/fixtures/ridgecrest/moment.csv",
    "src/providers/fixtures/eclipse/paths.json",
    "src/providers/fixtures/polar_ice/paired-extent.csv",
    "src/providers/fixtures/mola/olympus.mola",
    "src/providers/fixtures/mola/hebes.mola",
    "src/providers/fixtures/canyon_relief/etopo.bin",
    "src/providers/fixtures/saturn_uvis/2008-111-ingress.cuv",
    "src/providers/fixtures/drifters/north-atlantic-2012.csv",
    "src/providers/fixtures/dart/window.json",
    "src/providers/fixtures/earth_rotation/finals2000A.daily",
    "src/providers/fixtures/magnetometer/CMO.json",
    "src/providers/fixtures/magnetometer/BOU.json",
    "src/providers/fixtures/magnetometer/TUC.json",
    "src/providers/fixtures/igra/2021-06-24T12.igra",
    "src/providers/fixtures/igra/2021-06-28T12.igra",
    "src/providers/fixtures/solar_radio/rad2-20240511.bin",
    "src/providers/fixtures/solar_radio/rad2-20240515.bin",
    "src/providers/fixtures/aerosol_prism/direct-sun.csv",
    "src/providers/fixtures/grid_eclipse/reported.csv",
    "src/providers/fixtures/wave_spectrum/bins.csv",
    "src/providers/fixtures/wave_spectrum/wind.csv",
    "src/providers/fixtures/wave_spectrum/swell.csv",
    "assets/borders.txt",
    "assets/coastlines.txt",
    "assets/plates.txt",
];

fn main() -> io::Result<()> {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    for input in INPUTS {
        println!("cargo:rerun-if-changed={input}");
        compress_zlib(input, &out_dir)?;
    }
    Ok(())
}

fn compress_zlib(input: &str, out_dir: &Path) -> io::Result<()> {
    let source = fs::read(input)?;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&source)?;
    let compressed = encoder.finish()?;
    let name = Path::new(input)
        .file_name()
        .expect("fixture file name")
        .to_string_lossy();
    fs::write(out_dir.join(format!("{name}.zlib")), compressed)
}
