#!/usr/bin/env python3
"""Compare two previously built Cybercenter examples/bench binaries."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import sys

SAMPLE = re.compile(
    r"^(?P<scene>\S+)\s+wall\s+(?P<wall>\d+(?:\.\d+)?)\s+us"
    r"\s+\([^\n]+\)\s+\|[^\n]+\|\s+(?P<bytes>\d+)\s+B\s*$\n"
    r"\s*frame tails \(us\):\s+p50\s+(?P<p50>\d+(?:\.\d+)?)"
    r"\s+\|\s+p95\s+(?P<p95>\d+(?:\.\d+)?)"
    r"\s+\|\s+p99\s+(?P<p99>\d+(?:\.\d+)?)"
    r"\s+\|\s+max\s+(?P<max>\d+(?:\.\d+)?)",
    re.MULTILINE,
)
METRICS = ("wall", "p50", "p95", "p99", "max", "bytes")


def read_sample(report, case):
    matching = [row for row in SAMPLE.finditer(report) if row["scene"] == case]
    if len(matching) != 1:
        raise ValueError(f"expected one complete '{case}' sample; found {len(matching)}")
    return {key: float(matching[0][key]) for key in METRICS}


def run_order(blocks):
    return ("base", "new", "new", "base") * blocks


def summarize(samples):
    if not samples:
        raise ValueError("no samples to summarize")
    return {key: statistics.median(row[key] for row in samples) for key in METRICS}


def file_hash(path):
    digest = hashlib.sha256()
    with path.open("rb") as binary:
        for block in iter(lambda: binary.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def positive(value):
    n = int(value)
    if n < 1:
        raise argparse.ArgumentTypeError("expected a positive integer")
    return n


def compare(args):
    paths = {"base": args.base.resolve(strict=True), "new": args.candidate.resolve(strict=True)}
    if not all(path.is_file() and os.access(path, os.X_OK) for path in paths.values()):
        raise ValueError("both paths must be executable benchmark binaries")
    hashes = {label: file_hash(path) for label, path in paths.items()}
    if len(set(hashes.values())) == 1:
        raise ValueError("the two binaries are byte-for-byte identical")
    if not re.fullmatch(r"[1-9]\d*x[1-9]\d*", args.size):
        raise ValueError("size must be formatted as WIDTHxHEIGHT, for example 80x24")
    if args.frames > 100_000:
        raise ValueError("frames must not exceed the benchmark's 100,000-frame limit")
    if args.cpu is not None and (args.cpu < 0 or not shutil.which("taskset")):
        raise ValueError("CPU pinning requires a non-negative CPU number and taskset")
    prefix = ["taskset", "-c", str(args.cpu)] if args.cpu is not None else []
    env = dict(os.environ, BENCH_FILTER=args.scene, BENCH_SIZE=args.size, BENCH_MODE=args.mode,
               BENCH_FRAMES=str(args.frames), BENCH_FLUSH="0" if args.mode == "unicode" else "1")
    print(f"{args.scene} {args.size} {args.mode}, {args.frames} frames per trial")
    for label in paths:
        print(f"{label}: {hashes[label]}")
    results = {label: [] for label in paths}
    benchmark_header = None
    for label in run_order(args.blocks):
        process = subprocess.run([*prefix, str(paths[label])], env=env, capture_output=True,
                                 text=True, timeout=180, check=False)
        if process.returncode:
            raise ValueError(f"{label} exited {process.returncode}: {process.stderr.strip()}")
        engine = {"unicode": "Unicode", "direct": "KittyDirect", "shm": "KittyShm"}[args.mode]
        expected = f"Bench {args.size} | mode={engine} | flush={'false' if args.mode == 'unicode' else 'true'}"
        header = next((line for line in process.stdout.splitlines() if line.startswith(expected)), None)
        if header is None:
            raise ValueError(f"{label} did not report the expected terminal mode and size")
        configuration = header.split(" | empty floor=", 1)[0]
        if benchmark_header is None:
            benchmark_header = configuration
            print(benchmark_header)
        elif configuration != benchmark_header:
            raise ValueError(f"{label} reported a different benchmark configuration")
        sample = read_sample(process.stdout, args.scene)
        results[label].append(sample)
        print(f"{label:4} {sample['wall']:8.1f} us mean  {sample['p95']:8.1f} us p95"
              f"  {sample['p99']:8.1f} us p99  {sample['bytes']:9.0f} B/frame", flush=True)
    if any(file_hash(path) != hashes[label] for label, path in paths.items()):
        raise ValueError("a benchmark binary changed during the comparison")
    base, new = (summarize(results[label]) for label in ("base", "new"))
    print("Medians across trials (not pooled frame percentiles):")
    for key in METRICS:
        unit = "B/frame" if key == "bytes" else "us"
        delta = "" if not base[key] else f" ({(new[key] / base[key] - 1) * 100:+.1f}%)"
        print(f"{key:5} {base[key]:10.1f} -> {new[key]:10.1f} {unit}{delta}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--scene", required=True, help="exact example benchmark case")
    parser.add_argument("--mode", choices=("unicode", "direct", "shm"), default="unicode")
    parser.add_argument("--size", default="80x24")
    parser.add_argument("--frames", type=positive, default=150)
    parser.add_argument("--blocks", type=positive, default=1, help="number of ABBA blocks")
    parser.add_argument("--cpu", type=int, help="optional Linux CPU affinity")
    try:
        compare(parser.parse_args())
    except (OSError, ValueError, subprocess.TimeoutExpired) as err:
        print(f"bench comparison: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
