#!/usr/bin/env python3
"""Check live mic and speaker routing in a private, hardware-free PipeWire graph."""
import array
import fcntl
import json
import math
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
from contextlib import ExitStack

def launch(stack, env, args, **kwargs):
    process = subprocess.Popen(args, env=env, start_new_session=True, **kwargs)
    def close():
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
    stack.callback(close)
    return process

def eventually(check, description, seconds=5):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = check()
        if value:
            return value
        time.sleep(0.06)
    raise RuntimeError(description)

def tone(stack, env, sink, frequency, amplitude):
    rate = 16000
    samples = array.array('h', (round(amplitude * 32767 * math.sin(2 * math.pi * frequency * i / rate)) for i in range(rate)))
    fd = os.memfd_create("scope-test-tone")
    stack.callback(os.close, fd)
    for _ in range(14):
        os.write(fd, samples.tobytes())
    os.lseek(fd, 0, os.SEEK_SET)
    launch(stack, env, ["pacat", "--playback", "--raw", "--device", sink, "--format=s16le", "--rate=16000", "--channels=1"],
           stdin=fd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

def exercise(binary, root, stack):
    env = dict(os.environ, XDG_RUNTIME_DIR=str(root), PIPEWIRE_RUNTIME_DIR=str(root),
               XDG_CONFIG_HOME=str(root / "config"), XDG_CACHE_HOME=str(root / "cache"),
               XDG_STATE_HOME=str(root / "state"), PULSE_SERVER="unix:" + str(root / "pulse/native"),
               DBUS_SESSION_BUS_ADDRESS="unix:path=" + str(root / "dbus"))
    quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    # A private bus without activation directories cannot start desktop services.
    bus = root / "bus.conf"
    bus.write_text('<busconfig><type>session</type><auth>EXTERNAL</auth><listen>' +
                   env["DBUS_SESSION_BUS_ADDRESS"] + '</listen><policy context="default">' +
                   '<allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/>' +
                   '</policy></busconfig>')
    env["GIO_USE_VFS"] = "local"
    launch(stack, env, ["dbus-daemon", "--config-file=" + str(bus), "--nofork"], **quiet)
    launch(stack, env, ["pipewire"], **quiet)
    eventually(lambda: (root / "pipewire-0").is_socket(), "private PipeWire socket missing")
    launch(stack, env, ["wireplumber", "--profile", "policy"], **quiet)
    launch(stack, env, ["pipewire-pulse"], **quiet)
    eventually(lambda: (root / "pulse/native").is_socket(), "private Pulse socket missing")
    def pulse(*args):
        return subprocess.check_output(["pactl", *args], env=env, timeout=3, text=True)
    for sink in ["speaker_bus", "mic_bus"]:
        pulse("load-module", "module-null-sink", "sink_name=" + sink)
    pulse("load-module", "module-remap-source", "source_name=fixture_mic", "master=mic_bus.monitor")
    eventually(lambda: "fixture_mic" in pulse("list", "short", "sources"), "virtual microphone missing")
    expected = {row["index"] for row in json.loads(pulse("--format=json", "list", "sources"))
                if row["name"] in {"fixture_mic", "speaker_bus.monitor"}}
    assert len(expected) == 2, "virtual input pair missing"
    pulse("set-default-source", "fixture_mic")
    pulse("set-default-sink", "speaker_bus")
    for sink, freq, amp in [("mic_bus", 250, 0.25), ("speaker_bus", 1000, 0.50)]:
        tone(stack, env, sink, freq, amp)

    config = root / "desk.toml"
    widgets = []
    for i in range(12):
        kind = "scope" if i == 3 else "matrix"
        widgets.append(f'[[dashboards.widgets]]\nid="widget-{i}"\nkind="{kind}"\ntitle=""\naccent="green"\nanimation=true\nspeed=1.0\nsymbols=[]\ncities=[]\nsatellites=[]\n[ dashboards.widgets.refresh ]\n')
    config.write_text('[rotation]\nenabled=false\nseconds=12\n[[dashboards]]\nid="desk"\nname="Audio fixture"\n' + ''.join(widgets))
    master, slave = pty.openpty()
    stack.callback(os.close, master)
    stack.callback(os.close, slave)
    def size(w):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, w, 0, 0))
    size(90)
    app = launch(stack, env, [binary, "--live", "--ascii", "--fps", "10", "--config", str(config)],
                 stdin=slave, stdout=slave, stderr=slave)
    transcript = bytearray()
    def drain():
        while select.select([master], [], [], 0.005)[0]:
            transcript.extend(os.read(master, 65536))
        return bytes(transcript)
    def streams():
        drain()
        rows = json.loads(pulse("--format=json", "list", "source-outputs"))
        return [row for row in rows if "Cybercenter" in row["properties"].get("application.name", "")]
    def routed():
        active = streams()
        return len(active) == 2 and {row["source"] for row in active} == expected
    eventually(lambda: b"CYBERCENTER" in drain(), "dashboard startup failed")
    assert not streams()
    os.write(master, b"4")
    try:
        eventually(routed, "capture streams did not attach to the two virtual inputs")
    except RuntimeError:
        print(re.sub(rb'\x1b\[[0-9;?]*[A-Za-z]', b'', transcript)[-2200:].decode(errors='replace'), file=sys.stderr)
        raise
    time.sleep(0.4)
    drain()
    size(94)
    os.kill(app.pid, signal.SIGWINCH)
    def levels():
        text = re.sub(rb'\x1b\[[0-9;?]*[A-Za-z]', b'', drain())
        peaks = [float(p) for p in re.findall(rb'PK\s+(-?\d+\.\d+) dBFS', text)]
        return peaks if all(any(abs(p - v) < 0.3 for p in peaks) for v in [-6.0, -12.0]) else None
    eventually(levels, "independent reference levels missing from the scope")
    os.write(master, b"5")
    eventually(lambda: not streams(), "audio inputs stayed open after changing channel")
    os.write(master, b"4")
    eventually(routed, "audio did not reopen on both virtual inputs")
    os.write(master, b"q")
    app.wait(timeout=4)
    assert app.returncode == 0
    eventually(lambda: not streams(), "audio inputs stayed open after exit")
    print("Verified independent microphone and speaker peaks, channel changes and exit cleanup.")

if __name__ == "__main__":
    exe = str(Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/cybercenter").resolve())
    with tempfile.TemporaryDirectory(prefix="cybercenter-audio-") as temp, ExitStack() as stack:
        exercise(exe, Path(temp), stack)
