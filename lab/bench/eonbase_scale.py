#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.11"
# dependencies = []
# ///
"""Reproducible Eon supervisor / eonbase / Orbit terminal scale benchmark (Linux only)."""

from __future__ import annotations

import argparse
import contextlib
import json
import math
import os
import platform
import resource
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from collections import namedtuple
from pathlib import Path
from subprocess import DEVNULL
from typing import Any

ORBS_MAGIC, ORBS_VER, ORBF_MAGIC, ORBF_VER = b"ORBS", 16, b"ORBF", 3
CLIENT_HELLO, CLIENT_PASTE, CLIENT_RESIZE = 1, 5, 6
SERVER_ATTACHED, SERVER_FRAME = 129, 132
SERVER_FAILURE, SERVER_EXITED = 134, 135
TAG_ENV = "EON_SCALE_TAG"
ERRS = (OSError, RuntimeError, ValueError, EOFError, struct.error, LookupError)
EON_ROLES = ("supervisor", "orbit_host", "bend_worker")
SUPERVISOR_NAMES = {"eon", "eonbase", ".eon-wrapped", ".eonbase-wrapped"}
HOST_NAMES, WORKER_NAME = {"eon-orbit", ".eon-orbit-wrapped"}, "eon-orbit-worker"
# Scale runs never start on the maintainer laptop (lead ruling, eon-uu133.1).
REFUSED_HOSTS = frozenset({"pop-os"})
ENV_LIMIT_MARKERS = ("Too many open files", "Resource temporarily unavailable")
ENV_LIMIT_MARKERS += ("EAGAIN", "Cannot allocate memory", "No space left on device")
EON_LIMIT_MARKERS = ("is limited to", '"code":"capacity"')  # Eon capacity refusals


ProcInfo = namedtuple("ProcInfo", "pid ppid role rss pss fds argv")


def encode_orbs(kind: int, payload: bytes = b"") -> bytes:
    return struct.pack("<4sHBBI", ORBS_MAGIC, ORBS_VER, kind, 0, len(payload)) + payload


def encode_resize(cols: int = 80, rows: int = 24) -> bytes:
    b = struct.pack("<HH8I", cols, rows, cols * 8, rows * 16, 8, 16, 0, 0, 0, 0)
    return encode_orbs(CLIENT_RESIZE, b)


def decode_orbf_text(payload: bytes) -> str:
    if len(payload) < 19 or payload[:4] != ORBF_MAGIC:
        raise ValueError("invalid ORBF magic")
    if struct.unpack_from("<H", payload, 4)[0] != ORBF_VER:
        raise ValueError("unsupported ORBF version")
    cols, rows = struct.unpack_from("<HH", payload, 14)
    pos = 19
    for _ in range(2):
        pos += 4 + struct.unpack_from("<I", payload, pos)[0]
    pos += 9 + (3 if payload[pos + 8] else 0) + 772
    pos += 17 + (5 if payload[pos] else 0)
    lines: list[str] = []
    for _ in range(rows):
        pos += 1
        chars: list[str] = []
        for _ in range(cols):
            tl = struct.unpack_from("<I", payload, pos + 16)[0]
            pos += 20
            chars.append(payload[pos : pos + tl].decode("utf-8", "replace"))
            pos += tl + 4 + struct.unpack_from("<I", payload, pos + tl)[0]
        lines.append("".join(chars).rstrip())
    return "\n".join(lines)


def percentile(values: list[float], pct: float) -> float:  # nearest rank
    s = sorted(values)
    return round(s[max(0, min(len(s) - 1, math.ceil(pct / 100.0 * len(s)) - 1))], 3)


def recv_orbs(sock: socket.socket) -> tuple[int, bytes]:
    def rd(n: int) -> bytes:
        buf = bytearray()
        while len(buf) < n:
            if not (c := sock.recv(n - len(buf))):
                raise EOFError("EOF on ORBS socket")
            buf.extend(c)
        return bytes(buf)

    magic, ver, kind, flags, length = struct.unpack("<4sHBBI", rd(12))
    if magic != ORBS_MAGIC or ver != ORBS_VER or flags != 0:
        raise ValueError(f"bad ORBS header: {magic!r} v{ver} flags={flags}")
    return kind, rd(length) if length else b""


def probe_pane(sock: Path, host_pid: int, probes: int, cycles: int) -> dict[str, Any]:
    def frame(s: socket.socket, needle: str = "", to: float = 10.0) -> str:
        end = time.monotonic() + to
        while (rem := end - time.monotonic()) > 0:
            s.settimeout(rem)
            kind, payload = recv_orbs(s)
            if kind == SERVER_FRAME and needle in (t := decode_orbf_text(payload)):
                return t
            if kind in (SERVER_FAILURE, SERVER_EXITED):
                raise RuntimeError(f"ORBS error tag={kind}")
        raise TimeoutError(f"timeout waiting for {needle!r}")

    def attach() -> tuple[socket.socket, str]:  # Busy is an error here
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(10.0)
        try:
            s.connect(str(sock))
            s.sendall(encode_orbs(CLIENT_HELLO))
            if (k := recv_orbs(s)[0]) != SERVER_ATTACHED:
                raise RuntimeError(f"ORBS Hello answered tag={k}")
            s.sendall(encode_resize())
            return s, frame(s)
        except BaseException:
            s.close()
            raise

    def host_fds() -> int:
        try:
            return len(os.listdir(f"/proc/{host_pid}/fd"))
        except FileNotFoundError:
            raise RuntimeError(f"probe host {host_pid} exited") from None

    base, att, det, lat, ns = host_fds(), [], [], [], time.perf_counter_ns
    for _ in range(cycles):
        t0 = ns()
        s, _ = attach()
        att.append((ns() - t0) / 1e6)
        if host_fds() <= base:
            s.close()
            raise RuntimeError("attach did not show in the probe host's fds")
        t1, end = ns(), time.monotonic() + 5.0
        s.close()
        while host_fds() > base:  # detach = the host released the client's fd
            if time.monotonic() >= end:
                raise TimeoutError("probe host kept the detached fd for 5 s")
            time.sleep(0.0005)
        det.append((ns() - t1) / 1e6)
    s, init = attach()
    try:
        if "EONREADY" not in init:
            frame(s, "EONREADY", 5.0)
        for i in range(-2, probes):
            tok = f"W{-i}" if i < 0 else f"P{i:04d}"
            t0 = ns()
            s.sendall(encode_orbs(CLIENT_PASTE, f"{tok}\n".encode()))
            frame(s, f"EONACK:{tok}", 10.0)
            if i >= 0:
                lat.append((ns() - t0) / 1e6)
                time.sleep(0.015)
    finally:
        s.close()
    p = percentile
    echo = {"probes": len(lat), "min": p(lat, 0), "p50": p(lat, 50)}
    echo.update(p99=p(lat, 99), max=p(lat, 100))
    out: dict[str, Any] = {"attach_ms_median": p(att, 50), "attach_ms_p95": p(att, 95)}
    out.update(detach_ms_median=p(det, 50), detach_ms_p95=p(det, 95))
    return {**out, "echo_latency_ms": echo}


def parse_smaps_rollup(text: str) -> tuple[int, int]:
    v = {"Rss:": 0, "Pss:": 0}
    for ln in text.splitlines():
        if len(h := ln.split()) >= 2 and h[0] in v:
            v[h[0]] = int(h[1]) * 1024
    return v["Rss:"], v["Pss:"]


def stat_ticks(text: str) -> tuple[int, int]:
    r = text.rsplit(") ", 1)[1].split()
    return int(r[1]), int(r[11]) + int(r[12])


# Roles by argv[0] name; a Bend worker is the worker binary under an Orbit host.
def classify_roles(rows: list[tuple[int, int, tuple[str, ...]]]) -> dict[int, str]:
    name = {pid: Path(a[0]).name if a else "" for pid, _, a in rows}
    hosts = {p for p, _, a in rows if name[p] in HOST_NAMES and a[1:2] == ("serve",)}
    roles: dict[int, str] = {}
    for pid, ppid, argv in rows:
        if "--venus-stub" in argv:
            roles[pid] = "presentation_stub"
        elif pid in hosts:
            roles[pid] = "orbit_host"
        elif ppid in hosts and name[pid] == WORKER_NAME:
            roles[pid] = "bend_worker"
        else:
            roles[pid] = "supervisor" if name[pid] in SUPERVISOR_NAMES else "child"
    return roles


# `env-limit`: an OS resource ran out; `eon-limit`: Eon refused for capacity.
def classify_failure(error: str) -> str:
    if any(m in error for m in ENV_LIMIT_MARKERS):
        return "env-limit"
    return "eon-limit" if any(m in error for m in EON_LIMIT_MARKERS) else "unclassified"


def raise_nofile() -> dict[str, int]:
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    with contextlib.suppress(ValueError, OSError):
        resource.setrlimit(resource.RLIMIT_NOFILE, (hard, hard))
    now = resource.getrlimit(resource.RLIMIT_NOFILE)[0]
    return {"soft_before": soft, "soft": now, "hard": hard}


def _run(cmd: list[str], env: dict[str, str] | None = None) -> Any:
    kw: dict[str, Any] = {"env": env, "stdin": DEVNULL, "text": True}
    return subprocess.run(cmd, capture_output=True, timeout=30, check=False, **kw)


def put_json(path: Path, obj: Any) -> None:  # by rename: readers never see a partial
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(json.dumps(obj))
    tmp.rename(path)


def tagged_pids(tag: str) -> list[int]:  # every live process owned by this step
    marker, out = f"{TAG_ENV}={tag}".encode(), []
    for e in os.listdir("/proc"):
        if e.isdigit() and int(e) != os.getpid():
            with contextlib.suppress(OSError):
                if marker in Path(f"/proc/{e}/environ").read_bytes().split(b"\0"):
                    out.append(int(e))
    return out


def snapshot_tagged_processes(tag: str) -> list[ProcInfo]:
    seen: dict[int, tuple[int, tuple[str, ...], tuple[int, int], int]] = {}
    for pid in tagged_pids(tag):
        d = Path(f"/proc/{pid}")
        with contextlib.suppress(OSError, ValueError, IndexError):
            ppid = stat_ticks((d / "stat").read_text())[0]
            raw = (d / "cmdline").read_bytes().decode("utf-8", "replace")
            argv = tuple(raw.rstrip("\0").split("\0"))
            mem = parse_smaps_rollup((d / "smaps_rollup").read_text())
            seen[pid] = (ppid, argv, mem, len(os.listdir(d / "fd")))
    roles = classify_roles([(pid, v[0], v[1]) for pid, v in seen.items()])
    return [ProcInfo(k, p, roles[k], *m, f, a) for k, (p, a, m, f) in seen.items()]


def sample_cpu_pct(procs: list[ProcInfo], window_s: float) -> dict[str, float]:
    clk = os.sysconf("SC_CLK_TCK")

    def ticks() -> dict[int, int]:
        d: dict[int, int] = {}
        for p in procs:
            with contextlib.suppress(OSError, ValueError, IndexError):
                d[p.pid] = stat_ticks(Path(f"/proc/{p.pid}/stat").read_text())[1]
        return d

    t0, b = time.monotonic(), ticks()
    time.sleep(window_s)
    a, dt, by = ticks(), max(0.001, time.monotonic() - t0), dict[str, float]()
    for p in procs:
        if p.pid in b and p.pid in a:
            by[p.role] = by.get(p.role, 0.0) + 100.0 * (a[p.pid] - b[p.pid]) / clk / dt
    eon = sum(by.get(r, 0.0) for r in EON_ROLES)
    out = {f"{k}_pct": round(by.get(k, 0.0), 2) for k in (*EON_ROLES, "child")}
    out["window_s"], out["eon_total_pct"] = round(dt, 3), round(eon, 2)
    return out


def summarize_memory(procs: list[ProcInfo], live_n: int) -> dict[str, Any]:
    roles: dict[str, dict[str, int]] = {}
    z = {"count": 0, "rss": 0, "pss": 0, "fds": 0}
    for p in procs:
        b = roles.setdefault(p.role, dict(z))
        b["count"] += 1
        for f in ("rss", "pss", "fds"):
            b[f] += getattr(p, f)
    e_r = sum(roles.get(r, {}).get("rss", 0) for r in EON_ROLES)
    e_p = sum(roles.get(r, {}).get("pss", 0) for r in EON_ROLES)
    d = max(1, live_n) * 1024.0
    out: dict[str, Any] = {"by_role": roles, "eon_total_rss_bytes": e_r}
    out.update(eon_total_pss_bytes=e_p, rss_per_terminal_kib=round(e_r / d, 2))
    return {**out, "pss_per_terminal_kib": round(e_p / d, 2)}


def _until(ok: Any, what: object, to: float, log: Path) -> Any:
    end = time.monotonic() + to
    while not (v := ok()):
        if time.monotonic() >= end:
            t = log.read_text(errors="replace")[-300:] if log.exists() else ""
            raise TimeoutError(f"timeout waiting for {what}: {t.strip()}")
        time.sleep(0.02)
    return v


def serve_probe(ctl: Path) -> None:  # one probe.cmd -> probe.out; consumed if corrupt
    raw = (cf := ctl / "probe.cmd").read_text()
    cf.unlink()
    try:
        q = json.loads(raw)
        d = probe_pane(Path(q["s"]), int(q["h"]), q["p"], q["c"])
        out: dict[str, Any] = {"ok": True, "data": d}
    except (*ERRS, TypeError) as exc:
        out = {"ok": False, "error": f"{type(exc).__name__}: {exc}"}
    put_json(ctl / "probe.out", out)


def run_venus_stub(ctl: Path, orbit_arg: str) -> int:
    if os.environ.get("EON_VENUS_PRESENTATION_CONTROL") == "stdin-ready-focus-v2":
        os.write(1, b"ready-v1")
    put_json(ctl / "venus.json", {"pid": os.getpid(), "arg": orbit_arg})
    while not (ctl / "stop").exists():
        if (ctl / "probe.cmd").exists():
            serve_probe(ctl)
        time.sleep(0.01)
    return 0


def run_step(track: str, mode: str, n: int, args: Any) -> dict[str, Any]:
    bash = shutil.which("bash") or "/bin/bash"
    tmp = "/tmp" if Path("/tmp").is_dir() and len(tempfile.gettempdir()) > 32 else None
    root = Path(tempfile.mkdtemp(prefix="es-", dir=tmp))
    tag, ctl, kids = f"{os.getpid()}-{time.time_ns()}", root / "ctl", list[Any]()
    log, ok = root / ("s.log" if track == "supervisor" else "eb.log"), root / "ok"
    res: dict[str, Any] = {"track": track, "mode": mode, "target_n": n}
    res.update(status="ok", reached_n=0)

    def ready() -> int:  # terminals whose shell started (after Orbit's PTY) and lives
        return sum(Path(f"/proc/{x}").exists() for x in os.listdir(ok))

    def stop(k: int, err: str) -> None:  # a measured capacity stop, or a harness error
        lim = classify_failure(err)
        st = "error" if lim == "unclassified" else "limit"
        res.update(status=st, failed_at_n=k, error=err, limit=lim)

    def bg(cmd: list[str], out: Path, env: dict[str, str]) -> Any:
        with out.open("wb") as fh:
            p = subprocess.Popen(cmd, stdout=fh, stderr=fh, env=env, stdin=DEVNULL)
        kids.append(p)
        return p

    def spawn_all(env: dict[str, str], wl: Path) -> Path:
        if track == "supervisor":
            cfg = f'[terminal]\ncolumns = 80\nrows = 24\n[anima]\nenabled = false\n[attention]\nnotify = false\n[shell]\ncommand = ["{wl}", "{mode}"]\n'
            (root / "c" / "config.toml").write_text(cfg)
            bg([str(args.eon), "--dir", str(root / "w"), "--no-anima"], log, env)
            _until((ctl / "venus.json").exists, "venus.json", 30.0, log)
            _until(ready, "terminal 1", 20.0, log)
            res["reached_n"], psock = 1, min((root / "r").rglob("orbit.sock"))
            pcmd = [str(args.eon), "pane", "create", "--no-focus", "--json"]
            for k in range(2, n + 1):
                if (cp := _run(pcmd, env)).returncode != 0:
                    stop(k, (cp.stderr or cp.stdout).strip())
                    break
                res["reached_n"] = k
            return psock
        bg([str(args.eonbase), "--", str(wl), "probe"], log, env)
        _until((ctl / "venus.json").exists, "venus.json", 30.0, log)
        psock = Path(json.loads((ctl / "venus.json").read_text())["arg"])
        _until(ready, "terminal 1", 20.0, log)
        res["reached_n"] = 1
        for s_k in range(2, n + 1, 32):
            batch = []
            for k in range(s_k, min(n, s_k + 31) + 1):
                (sd := root / "s" / f"t{k}").mkdir(mode=0o700, exist_ok=True)
                oc = [str(args.orbit), "serve", str(sd / "o.sock"), "--", str(wl), mode]
                batch.append((k, bg(oc, root / f"o{k}.err", env)))
            end, hi = time.monotonic() + 30.0, batch[-1][0]
            while (up := ready()) < hi:  # a socket alone precedes the PTY (host.rs:549)
                dead = [k for k, p in batch if p.poll() is not None]
                if dead or time.monotonic() >= end:
                    k = dead[0] if dead else up + 1
                    msg = (root / f"o{k}.err").read_text(errors="replace").strip()
                    stop(k, msg or f"timeout: {up} of {hi} terminals ready")
                    res["reached_n"] = ready()
                    return psock
                time.sleep(0.01)
            res["reached_n"] = hi
        return psock

    try:
        os.umask(0o077)
        for d in ("h", "c", "rn", "r", "w", "ctl", "s", "ok"):
            (root / d).mkdir(mode=0o700, exist_ok=True)
        wl, vs = root / "wl.sh", root / "vs.sh"
        wl.write_text(
            f'#!{bash}\n: > "{ok}/$$"\nK="${{1:-{mode}}}"\n'
            'case "${EON_TERMINAL:-}:$K" in terminal-1:*|terminal-1.*:*|*:probe)\n'
            '  stty -echo 2>/dev/null || true; printf "EONREADY\\n"\n'
            '  while IFS= read -r l; do printf "EONACK:%s\\n" "$l"; done; exit 0;; esac\n'
            'if [ "$K" = "idle" ]; then exec sleep 86400; fi; n=0\n'
            'while :; do n=$((n+1)); printf "t %06d l %08d\\n" "$$" "$n"; '
            "read -rt 0.5 || true; done\n"  # stdin is the idle PTY: ~2 lines/s
        )
        vs_cmd = f'exec "{sys.executable}" "{Path(__file__).resolve()}"'
        vs.write_text(f'#!{bash}\n{vs_cmd} --venus-stub "{ctl}" "${{@: -1}}"\n')
        for f in (wl, vs):
            f.chmod(0o700)
        env = {k: v for k in ("PATH", "TERMINFO_DIRS") if (v := os.environ.get(k))}
        h, c, r, rn = (str(root / x) for x in ("h", "c", "r", "rn"))
        env.update(LANG="C.UTF-8", TERM="xterm-256color", **{TAG_ENV: tag})
        env.update(EON_ORBIT=str(args.orbit), EON_VENUS=str(vs), XDG_RUNTIME_DIR=rn)
        env.update(HOME=h, XDG_CACHE_HOME=h, XDG_DATA_HOME=h, XDG_STATE_HOME=h)
        env.update(XDG_CONFIG_HOME=c, EON_CONFIG_HOME=c, EON_RUNTIME_DIR=r)
        t0 = time.monotonic()
        psock = spawn_all(env, wl)
        res["spawn_wall_s"] = round(time.monotonic() - t0, 3)
        time.sleep(args.settle)
        if (
            track == "orbit" and res["status"] != "ok"
        ):  # batch peers may finish starting
            res["reached_n"] = ready()
        procs = snapshot_tagged_processes(tag)
        inv = {r: sum(p.role == r for p in procs) for r in EON_ROLES[1:]}
        inv["shells"] = ready()
        res["inventory"], rn = inv, res["reached_n"]
        if set(inv.values()) != {rn}:
            raise RuntimeError(f"live inventory {inv} does not match reached_n={rn}")
        res["memory"] = summarize_memory(procs, rn)
        res["cpu"] = sample_cpu_pct(procs, args.cpu_window)
        ss = str(psock)
        hp = [p.pid for p in procs if p.role == "orbit_host" and ss in " ".join(p.argv)]
        if not hp:
            raise RuntimeError(f"no Orbit host serves the probe socket {ss}")
        q = {"s": ss, "h": hp[0], "p": args.probes, "c": args.attach_cycles}
        put_json(ctl / "probe.cmd", q)
        _until((ctl / "probe.out").exists, "probe", 60.0 + args.probes * 0.5, log)
        out = json.loads((ctl / "probe.out").read_text())
        if not out.get("ok"):
            raise RuntimeError(out.get("error", "probe failed"))
        res["interactive"] = out["data"]
    except ERRS as exc:
        res.update(status="error", error=f"{type(exc).__name__}: {exc}")
    finally:
        with contextlib.suppress(OSError):
            (ctl / "stop").write_text("")
        for sig, grace in ((signal.SIGTERM, 1.5), (signal.SIGKILL, 2.0)):
            for pid in tagged_pids(tag):
                with contextlib.suppress(ProcessLookupError):
                    os.kill(pid, sig)
            end = time.monotonic() + grace
            while tagged_pids(tag) and time.monotonic() < end:
                time.sleep(0.05)
        for p in kids:
            with contextlib.suppress(subprocess.TimeoutExpired):
                p.wait(timeout=1.0)
        res["cleanup_survivors"] = left = len(tagged_pids(tag))  # after the reap
        if left:  # unverified cleanup: main aborts the whole run
            res.update(status="error", cleanup_error=f"{left} processes survived")
        shutil.rmtree(root, ignore_errors=True)
    return res


def collect_host_info(eon: Path, nofile: dict[str, int]) -> dict[str, Any]:
    ci = Path("/proc/cpuinfo").read_text().splitlines()
    mi = Path("/proc/meminfo").read_text().splitlines()
    cpu = next((s.split(":", 1)[1].strip() for s in ci if "model name" in s), "?")
    mem = next((int(s.split()[1]) * 1024 for s in mi if "MemTotal:" in s), 0)
    kern = f"{platform.system()} {platform.release()} {platform.machine()}"
    out: dict[str, Any] = {"kernel": kern, "cpu_model": cpu, "mem_total_bytes": mem}
    out.update(cpu_total=os.cpu_count(), cpu_allowed=len(os.sched_getaffinity(0)))
    out["eon_version"] = _run([str(eon), "--version"]).stdout.strip()
    out["hostname"], out["ulimit_nofile"] = socket.gethostname(), nofile
    for k, f in (("pid_max", "kernel/pid_max"), ("pty_max", "kernel/pty/max")):
        out[k] = int(Path(f"/proc/sys/{f}").read_text())
    return out


def main(argv: list[str] | None = None) -> int:
    """Exit 0: every row ok or a classified capacity stop; 1: any harness error."""
    ap = argparse.ArgumentParser(description="Eon / eonbase terminal scale benchmark")
    ap.add_argument("--venus-stub", nargs=2, metavar=("CTL_DIR", "ORBIT_ARG"))
    for x in ("--eon", "--eonbase", "--orbit", "--out-json"):
        ap.add_argument(x, type=Path)
    for k, d in (("--steps", "100,1000,10000"), ("--tracks", "supervisor,orbit")):
        ap.add_argument(k, default=d)
    for k, d in (("--modes", "idle,active"), ("--commit", "unknown")):
        ap.add_argument(k, default=d)
    for k, t in (("--cpu-window", 5.0), ("--probes", 200), ("--settle", 5.0)):
        ap.add_argument(k, type=type(t), default=t)
    ap.add_argument("--attach-cycles", type=int, default=5)
    args = ap.parse_args(argv)
    if args.venus_stub:
        return run_venus_stub(Path(args.venus_stub[0]), args.venus_stub[1])
    if not (args.eon and args.eonbase and args.orbit):
        ap.error("--eon, --eonbase, and --orbit are required")

    def items(s: str, allowed: set[str] | None = None) -> list[str]:
        xs = [x.strip() for x in s.split(",") if x.strip()]
        if not xs or (allowed and not set(xs) <= allowed):
            ap.error(f"invalid list {s!r} (allowed: {sorted(allowed or [])})")
        return xs

    tracks = items(args.tracks, {"supervisor", "orbit"})
    modes = items(args.modes, {"idle", "active"})
    steps = [int(x) if x.isdigit() else 0 for x in items(args.steps)]
    if min(steps) < 1 or args.probes < 1 or args.attach_cycles < 1:
        ap.error("--steps, --probes and --attach-cycles must be positive integers")
    if sys.platform != "linux":  # /proc sampling and cleanup have no Darwin path
        print("[scale] Linux only: refusing to spawn terminals", file=sys.stderr)
        return 2
    if (host := socket.gethostname()) in REFUSED_HOSTS:
        print(f"[scale] refusing to spawn terminals on {host!r}", file=sys.stderr)
        return 3
    ts = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    rep: dict[str, Any] = {"schema": "eonbase-scale/2", "timestamp_utc": ts, "runs": []}
    rep.update(commit=args.commit, host=collect_host_info(args.eon, raise_nofile()))
    rc = 0
    for track, mode in ((t, m) for t in tracks for m in modes):
        for n in steps:
            row = run_step(track, mode, n, args)
            rep["runs"].append(row)
            st, rn = row["status"], row["reached_n"]
            print(f"[scale] {track}/{mode}/{n}: {st} reached={rn}", file=sys.stderr)
            rc = max(rc, int(st == "error"))
            if st != "ok":
                break
        if rep["runs"][-1]["cleanup_survivors"]:
            break  # cleanup could not be verified: abort the whole run
    text = json.dumps(rep, indent=2) + "\n"
    args.out_json.write_text(text) if args.out_json else sys.stdout.write(text)
    return rc


if __name__ == "__main__":
    raise SystemExit(main())
