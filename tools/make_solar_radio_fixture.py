#!/usr/bin/env python3
"""Export two pinned Wind/WAVES RAD2 L2 windows; requires cdflib and NumPy."""
import argparse
import hashlib
from pathlib import Path
import struct

from cdflib import CDF, cdfepoch
import numpy as np


SOURCES = {
    "20240515": ("10:15", "623206178f7c1537eeafff1f30745a731f66e3e52541147b5843f359996fb8e4"),
    "20240511": ("01:00", "e98abd504631e9370699b8347262f8ef96a850ed1eb2023e196348c90bbfd32b"),
}
MINUTES = 111
CHANNELS = 256


def fixture(path, day, utc, sha):
    if hashlib.sha256(path.read_bytes()).hexdigest() != sha:
        raise ValueError(f"unexpected source digest: {path.name}")
    cdf = CDF(path, validate=True)
    freq = cdf.varget("FREQUENCY")
    background = cdf.varget("BACKGROUND_S")
    psd = cdf.varget("PSD_V2_S")
    delay = cdf.varget("TIMING_S")
    quality = cdf.varget("QUALITY_FLAG")
    mode = cdf.varget("RECEIVER_MODE")
    epoch = cdf.varget("Epoch")
    metadata = cdf.varattsget("PSD_V2_S")
    assert metadata["UNITS"] == "V^2/Hz"
    assert freq.shape == background.shape == (CHANNELS,)
    assert np.isfinite(freq).all() and np.all(np.diff(freq) > 0)
    assert np.all(np.isfinite(background) & (background > 0))
    assert psd.shape == delay.shape == mode.shape == (epoch.size, CHANNELS)
    assert cdf.varattsget("TIMING_S")["UNITS"] == "s"
    stamp = cdfepoch.to_datetime(epoch)
    start = np.datetime64(f"{day[:4]}-{day[4:6]}-{day[6:]}T{utc}", "m")
    timing = cdf.varattsget("TIMING_S")
    valid = (
        np.isfinite(psd) & (psd > 0) & (psd <= metadata["VALIDMAX"])
        & np.isfinite(delay) & (delay >= timing["VALIDMIN"]) & (delay <= timing["VALIDMAX"])
        & (quality[:, None] == 3) & (mode == 2)
        & ~np.isnat(stamp[:, None])
    )
    row, col = np.nonzero(valid)
    exact = stamp[row] + np.rint(delay[row, col].astype("float64") * 1e6).astype("timedelta64[us]")
    minute = (exact.astype("datetime64[m]") - start).astype("int64")
    window = (minute >= 0) & (minute < MINUTES)
    grouped = [[[] for _ in range(CHANNELS)] for _ in range(MINUTES)]
    for i, j, value in zip(minute[window], col[window], psd[row[window], col[window]], strict=True):
        grouped[i][j].append(value)
    # Header: magic, minutes/channels (u16), UNIX minutes (i64).
    # Then two little-endian f32 arrays: source Hz, source daily background V^2/Hz.
    # Time-major records: median f32 + count u8. Count zero encodes no observation.
    blob = bytearray(struct.pack("<4sHHq", b"RAD2", MINUTES, CHANNELS, int(start.astype("int64"))))
    blob.extend(freq.astype("<f4").tobytes())
    blob.extend(background.astype("<f4").tobytes())
    for samples in grouped:
        for values in samples:
            if len(values) > 255:
                raise ValueError("unexpected sample density")
            median = np.median(np.asarray(values, dtype=np.float64)) if values else 0
            blob.extend(struct.pack("<fB", median, len(values)))
    total = int(window.sum())
    population = sum(bool(x) for line in grouped for x in line)
    assert total == sum(len(x) for line in grouped for x in line)
    print(f"{day}: {total} source samples, {population} populated cells, {MINUTES * CHANNELS - population} missing")
    return blob


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cdf_dir", type=Path, help="directory containing the two original CDAWeb filenames")
    parser.add_argument("output_dir", type=Path)
    args = parser.parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    for day, (utc, sha) in SOURCES.items():
        file = args.cdf_dir / f"wi_l2_wav_rad2_{day}_v01.cdf"
        (args.output_dir / f"rad2-{day}.bin").write_bytes(fixture(file, day, utc, sha))


if __name__ == "__main__":
    main()
