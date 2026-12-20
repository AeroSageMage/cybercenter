#!/usr/bin/env python3
"""Freeze two measured NDBC 46026 captures, with exact UTC summary joins."""
import argparse
import csv
from datetime import datetime
from hashlib import sha256
from pathlib import Path
import re

ROOT = "https://www.ndbc.noaa.gov/data/realtime2"
WINDOWS = (
    ("wind", "2026-12-03T00:00", "2026-12-05T00:00", "2026-12-04T01:40"),
    ("swell", "2026-12-18T00:00", "2026-12-19T22:00", "2026-12-19T20:40"),
)
PAIR = re.compile(r"([^\s()]+)\s+\(([^\s()]+)\)")


def timestamp(values):
    return datetime(*map(int, values)).isoformat(timespec="minutes")


def value(token, lo, hi):
    if token == "MM":
        return ""
    n = float(token)
    if not lo <= n <= hi:
        raise ValueError(f"Out of range: {token}")
    return token


def csvout(out, name, header, rows):
    with (out / name).open("w", newline="", encoding="utf-8") as file:
        writer = csv.writer(file, lineterminator="\n")
        writer.writerow(header)
        writer.writerows(rows)


def collect(path):
    material = path.read_text(encoding="ascii")
    assert material.startswith("#YY"), path
    for line in material.splitlines():
        if line and not line.startswith("#"):
            parts = line.split(maxsplit=6)
            yield timestamp(parts[:5]), parts[5:]


def extract(raw, out):
    out.mkdir(exist_ok=True, parents=True)
    summary, spectrum, source = {}, {}, []
    bounds = lambda t: any(start <= t < end for _, start, end, _ in WINDOWS)
    names = ("46026.data_spec", "46026.spec")
    for name in names:
        path = raw / name
        source.append((name, f"{ROOT}/{name}", sha256(path.read_bytes()).hexdigest()))
        for utc, fields in collect(path):
            if not bounds(utc):
                continue
            if name.endswith(".data_spec"):
                if utc in spectrum:
                    raise ValueError(f"Duplicated spectrum: {utc}")
                pairs = PAIR.findall(fields[1])
                if PAIR.sub("", fields[1]).strip() or not pairs:
                    raise ValueError(f"Malformed spectral row: {utc}")
                frequencies = tuple(value(f,.01,1.0) for _, f in pairs)
                if len(frequencies) != 46 or any(not a<b for a,b in zip(map(float,frequencies),map(float,frequencies[1:]))):
                    raise ValueError(f"Invalid axis: {utc}")
                spectrum[utc]=(("" if fields[0] == "9.999" else value(fields[0],.01,1.)),frequencies,tuple(value(d,0.,300.) for d,_ in pairs))
            else:
                if utc in summary:
                    raise ValueError(f"Duplicated summary: {utc}")
                wave = (fields[0] + " " + fields[1]).split()
                if len(wave) != 10:
                    raise ValueError(f"Malformed summary: {utc}")
                summary[utc] = tuple(value(v, 0., 35.) for v in wave[:5])
    axes = {f for _, f, _ in spectrum.values()}
    if len(axes) != 1:
        raise ValueError("Expected one exact bin axis across the selected periods")
    frequencies, = axes
    bins = tuple(float(n) for n in frequencies)
    assert bins[0]==0.033 and bins[-1]==0.485 and len(bins)==46
    csvout(out, "bins.csv", ["center_hz"], ((f,) for f in frequencies))
    for key, start, end, ref in WINDOWS:
        assert ref in spectrum and ref in summary
        rows = [(utc, v) for utc,v in sorted(spectrum.items()) if start <= utc < end]
        assert len(rows) > 80
        csvout(
            out, f"{key}.csv",
            ("utc","sep_hz","summary_exact","total_m","swell_m","swell_s","wind_m","wind_s",*frequencies),
            (
                (utc+"Z", sep, int(utc in summary), *summary.get(utc, ("",)*5), *values)
                for utc, (sep, _, values) in rows
            ),
        )
    csvout(out, "sources.csv", ("file", "url", "raw_sha256"), source)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("raw", type=Path)
    parser.add_argument("out", type=Path)
    arg = parser.parse_args()
    extract(arg.raw, arg.out)
