#!/usr/bin/env python3
"""Exercise cybercenter's TTY lifecycle without third-party Python packages."""

from __future__ import annotations

import argparse
from contextlib import ExitStack
import fcntl
import os
import pty
import shutil
import signal
import struct
import subprocess
import tempfile
import termios
import time
from pathlib import Path


SIGNALS = {"SIGTERM": signal.SIGTERM, "SIGINT": signal.SIGINT, "SIGHUP": signal.SIGHUP}
BAD_OUTPUT = (b"panicked at", b"thread 'main' panicked", b"Traceback (most recent call last)")


def set_size(fd: int, columns: int, rows: int) -> None:
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))


def proc_stats(pid: int) -> tuple[int, int] | None:
    try:
        status = Path(f"/proc/{pid}/status").read_text()
        stat = Path(f"/proc/{pid}/stat").read_text().split()
        rss_kb = int(next(line.split()[1] for line in status.splitlines() if line.startswith("VmRSS:")))
        cpu_ticks = int(stat[13]) + int(stat[14])
        return rss_kb, cpu_ticks
    except (OSError, StopIteration, ValueError, IndexError):
        return None


def drain(fd: int, output: bytearray, timeout: float = 0.05) -> None:
    import select

    if not select.select([fd], [], [], timeout)[0]:
        return
    try:
        output.extend(os.read(fd, 65536))
    except OSError:
        pass  # Linux reports EIO after the child closes the PTY slave.


def restored(attrs: list, original: list) -> bool:
    # Mask kernel-managed PENDIN (transient BSD/macOS input-retype bit on mode switch).
    pendin = getattr(termios, "PENDIN", 0)
    lhs = [attrs[0], attrs[1], attrs[2], attrs[3] & ~pendin, attrs[4], attrs[5], attrs[6]]
    rhs = [original[0], original[1], original[2], original[3] & ~pendin, original[4], original[5], original[6]]
    return lhs == rhs


def check_case(binary: str, initial_size: tuple[int, int], exit_kind: str,
               duration: float = 0.35, trace_path: str | None = None,
               resize_during_run: bool = False, navigate: bool = True) -> dict:
    with ExitStack() as stack:
        return run_case(stack, binary, initial_size, exit_kind, duration, trace_path, resize_during_run, navigate)


def reap(process):
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGKILL)
    process.wait()


def run_case(stack, binary, initial_size, exit_kind, duration, trace_path, resize_during_run, navigate):
    master, slave = pty.openpty()
    master_stack = stack.enter_context(ExitStack())
    master_stack.callback(os.close, master)
    stack.callback(os.close, slave)
    columns, rows = initial_size
    set_size(slave, columns, rows)
    original = termios.tcgetattr(slave)
    command = [binary, "--demo", "--fps", "30", "--seed", "42"]
    if trace_path:
        tracer = shutil.which("strace")
        if tracer:
            command = [tracer, "-f", "-e", "trace=connect", "-o", trace_path, *command]
    isolated = stack.enter_context(tempfile.TemporaryDirectory(prefix="cybercenter-pty-config-"))
    child_env = os.environ.copy()
    child_env["XDG_CONFIG_HOME"] = str(Path(isolated) / "config")
    child_env["XDG_CACHE_HOME"] = str(Path(isolated) / "cache")
    started = time.monotonic()
    process = subprocess.Popen(command, stdin=slave, stdout=slave, stderr=slave,
                               close_fds=True, start_new_session=True, env=child_env)
    stack.callback(reap, process)
    output = bytearray()
    first_output = None
    stats = []
    deadline = duration
    resized = False
    navigated = False
    action_sent = False
    while process.poll() is None:
        drain(master, output, 0.05)
        if b"\x1b[1;1H" in output and first_output is None:
            first_output = time.monotonic() - started
        age = time.monotonic() - started
        if navigate and not navigated and age >= 0.12:
            os.write(master, b"~\t\t")  # switch to Configurations and back
            os.write(master, b"engage\r")  # engage widget from command palette
            os.write(master, b"8fCC201\rt")  # find a demo flight, lock, resume tour
            os.write(master, b"\t\r")  # select next panel and expand it
            os.write(master, b"x\x1b")  # open/close source inspector
            navigated = True
        if resize_during_run and not resized and age >= 0.22:
            next_size = (80, 24) if initial_size != (80, 24) else (160, 50)
            set_size(slave, *next_size)
            os.kill(process.pid, signal.SIGWINCH)
            resized = True
        if age >= deadline:
            if process.poll() is not None:
                break
            if first_output is None:
                raise RuntimeError(f"no frame rendered before {exit_kind}")
            action_sent = True
            if exit_kind == "disconnect":
                master_stack.close()
                process.wait(timeout=2)
                if process.returncode:
                    raise RuntimeError(f"closed terminal returned {process.returncode}")
                return {}
            if exit_kind == "q":
                os.write(master, b"qq")
            else:
                os.kill(process.pid, SIGNALS[exit_kind])
            deadline = float("inf")
        if age >= duration + 3.0 and process.poll() is None:
            raise RuntimeError(f"child did not exit after {exit_kind}")
        measured = proc_stats(process.pid)
        if measured:
            stats.append(measured)
    process.wait(timeout=2)
    while True:
        before = len(output)
        drain(master, output, 0.01)
        if len(output) == before:
            break
    final_attrs = termios.tcgetattr(slave)
    if not action_sent:
        raise RuntimeError(f"child exited before {exit_kind} was sent (code {process.returncode})")
    if first_output is None:
        raise RuntimeError(f"no terminal frame was rendered before {exit_kind}")
    if process.returncode != 0:
        raise RuntimeError(f"{exit_kind} exit returned {process.returncode}: {bytes(output[-500:])!r}")
    if not restored(final_attrs, original):
        raise RuntimeError(
            f"terminal settings were not restored after {exit_kind}: "
            f"original={original[:6]!r} final={final_attrs[:6]!r} "
            f"cc_diff={[(i, original[6][i], final_attrs[6][i]) for i in range(len(original[6])) if original[6][i] != final_attrs[6][i]]!r}"
        )
    if b"\x1b[?1049l" not in output or b"\x1b[?25h" not in output:
        raise RuntimeError(f"screen/cursor restoration sequence missing after {exit_kind}")
    if any(phrase in output for phrase in BAD_OUTPUT):
        raise RuntimeError(f"panic/traceback output after {exit_kind}: {bytes(output[-500:])!r}")
    return {"startup": first_output, "output": bytes(output), "stats": stats,
            "command": command, "returncode": process.returncode}


def summarize(samples: list[tuple[int, int]], elapsed: float) -> str:
    if not samples:
        return "RSS/CPU unavailable"
    rss = max(sample[0] for sample in samples)
    ticks = max(1, os.sysconf("SC_CLK_TCK"))
    cpu_seconds = (samples[-1][1] - samples[0][1]) / ticks
    return f"peak RSS {rss} KiB, CPU {cpu_seconds:.2f}s / {elapsed:.1f}s ({100 * cpu_seconds / elapsed:.1f}%)"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", default="target/release/cybercenter", help="built executable")
    parser.add_argument("--strace", action="store_true", help="check demo has no connect(2) network calls")
    args = parser.parse_args()
    binary = str(Path(args.binary).resolve())
    if not os.path.isfile(binary) or not os.access(binary, os.X_OK):
        parser.error(f"executable not found or not executable: {binary}")

    trace_file = None
    with tempfile.TemporaryDirectory(prefix="cybercenter-pty-") as tmpdir:
        if args.strace and shutil.which("strace"):
            trace_file = str(Path(tmpdir) / "strace.log")
        elif args.strace:
            print("strace unavailable; network syscall check skipped")
        started = time.monotonic()
        main_case = check_case(binary, (160, 50), "q", 3.0, trace_file, navigate=False)
        elapsed = time.monotonic() - started
        print(f"160x50 demo @30fps: first frame {main_case['startup']!s}s; {summarize(main_case['stats'], elapsed)}")
        check_case(binary, (80, 24), "disconnect", navigate=False)
        print("terminal disconnect: dashboard exited")
        for name in SIGNALS:
            size = (80, 24) if name != "SIGTERM" else (160, 50)
            check_case(binary, size, name, resize_during_run=(name == "SIGTERM"), navigate=True)
            print(f"{name}: terminal settings and screen restored")
        if trace_file:
            try:
                trace = Path(trace_file).read_text()
            except OSError as exc:
                print(f"strace unavailable at runtime ({exc}); network syscall check skipped")
            else:
                connects = [line for line in trace.splitlines() if "connect(" in line]
                if connects:
                    raise RuntimeError("demo made connect(2) calls: " + "; ".join(connects[:3]))
                print("strace: no connect(2) calls in demo")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
