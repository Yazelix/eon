"""Unit tests for lab/bench/eonbase_scale.py (pure functions; nothing is spawned)."""

from __future__ import annotations

import base64
import contextlib
import io
import json
import socket
import struct
import sys
import tempfile
import unittest
import zlib
from pathlib import Path
from unittest import mock

import eonbase_scale as mod

# Owner-encoded wire bytes from orbit-protocol at edge 851e5bb3 (encode_client_message,
# encode_server_message, encode_frame): Hello, Resize 80x24 (640x384 surface, 8x16
# cells), Paste "P0001\n", Attached, and a 4x2 frame "EONé" / "A→B" whose "A" links to
# "https://example.test/ü", once per (cursor color, cursor viewport) presence pair.
FIXTURES = dict(
    line.split("=", 1)
    for line in zlib.decompress(
        base64.b64decode(
            "eNrtmMtuwjAQRff5mpnxk0W/pTKJLSpRtYKs+HrsmAgCVZugik3uceTE77GyuFezi/v915tO"
            "RrQYxZQZqkpziMePU5yOWyLRddyU6Z4oP1Laflzt6/jNVr/SfIdjf3eMqUfVT1ULU2hC34d2"
            "F7vJbH8bdDqEz/jOPJ2RQ1ZEQ+C1X9vSQe4uljJjuMx4utOtCslp21oz9klpd668/fWWaSC3"
            "A2uOBAAAYJ3wpebZOjh/V9Jm8Yq0eMV8DauKSVkpN0/chfmiwtY7nQs5pYIkSdY4b7kobVFf"
            "iVl1jVNOS2rVtv1zf1VfUbzdyOKo5NlfNDoQenAgsoUDAQAA8DIHAt+xJt9Bj5kP6V7iOwAA"
            "ACDngZzHKr3HDzkPD+8BAAAA2Q44jn9yHGephrAv"
        )
    )
    .decode()
    .splitlines()
)
WIRE = {k: bytes.fromhex(v) for k, v in FIXTURES.items()}
FRAMES = ("frame_11", "frame_10", "frame_01", "frame_00")
BASE = ["--eon", "e", "--eonbase", "b", "--orbit", "o"]


def proc(pid: int, ppid: int, role: str, rss: int, pss: int) -> mod.ProcInfo:
    return mod.ProcInfo(pid, ppid, role, rss, pss, 3, ())


class TestWire(unittest.TestCase):
    def test_client_messages_match_owner_encoder(self) -> None:
        self.assertEqual(mod.encode_orbs(mod.CLIENT_HELLO), WIRE["hello"])
        self.assertEqual(mod.encode_resize(80, 24), WIRE["resize"])
        paste = mod.encode_orbs(mod.CLIENT_PASTE, b"P0001\n")
        self.assertEqual(paste, WIRE["paste"])

    def test_recv_orbs_reads_owner_messages_and_rejects_bad_headers(self) -> None:
        a, b = socket.socketpair()
        b.settimeout(2.0)  # a length regression fails instead of hanging
        with a, b:
            a.sendall(WIRE["attached"] + WIRE["frame_10"])
            self.assertEqual(mod.recv_orbs(b), (mod.SERVER_ATTACHED, b""))
            kind, payload = mod.recv_orbs(b)
            self.assertEqual(kind, mod.SERVER_FRAME)
            self.assertEqual(mod.decode_orbf_text(payload), "EONé\nA→B")
            a.sendall(b"ORBS" + struct.pack("<HBBI", 15, mod.SERVER_ATTACHED, 0, 0))
            with self.assertRaises(ValueError):
                mod.recv_orbs(b)
            a.sendall(
                b"ORBS" + struct.pack("<HBBI", 16, mod.SERVER_FRAME, 0, 64) + b"x"
            )
            a.shutdown(socket.SHUT_WR)
            with self.assertRaises(EOFError):
                mod.recv_orbs(b)

    def test_decode_orbf_text_for_every_cursor_flag_pair(self) -> None:
        for name in FRAMES:
            with self.subTest(name):
                frame = WIRE[name]
                self.assertIn("https://example.test/ü".encode(), frame)
                self.assertEqual(mod.decode_orbf_text(frame[12:]), "EONé\nA→B")
        good = WIRE["frame_00"][12:]
        with self.assertRaises(ValueError):
            mod.decode_orbf_text(b"BAD!" + good[4:])
        with self.assertRaises(ValueError):
            mod.decode_orbf_text(good[:4] + struct.pack("<H", 99) + good[6:])


class TestParsing(unittest.TestCase):
    def test_percentile_nearest_rank(self) -> None:
        samples = [10.0, 2.0, 4.0, 8.0, 6.0, 12.0, 14.0, 16.0, 18.0, 20.0]
        self.assertEqual(mod.percentile(samples, 50), 10.0)
        self.assertEqual(mod.percentile(samples, 95), 20.0)
        self.assertEqual(mod.percentile(samples, 0), 2.0)
        self.assertEqual(mod.percentile([3.5], 99), 3.5)
        with self.assertRaises(IndexError):
            mod.percentile([], 50)

    def test_smaps_rollup_and_proc_stat(self) -> None:
        rollup = "Rss:     1024 kB\nPss:      512 kB\nPss_Anon:  256 kB\n"
        self.assertEqual(mod.parse_smaps_rollup(rollup), (1048576, 524288))
        # a comm with spaces and parentheses must still parse ppid and utime + stime
        stat = "42 (eon (test) 1) S 7 42 42 0 -1 0 0 0 0 0 15 25 0 0 20 0 1 0 999"
        self.assertEqual(mod.stat_ticks(stat), (7, 40))

    def test_classify_roles_matches_argv0_and_parent(self) -> None:
        rows = [
            (10, 1, ("/nix/store/x/bin/eon", "--dir", "/t"), "supervisor"),
            (16, 1, ("/bin/eonbase", "--", "/t/wl.sh", "probe"), "supervisor"),
            (11, 10, ("/x/bin/eon-orbit", "serve", "/r/orbit.sock"), "orbit_host"),
            (12, 11, ("/x/eon-orbit/eon-orbit-worker", "+RTS", "-RTS"), "bend_worker"),
            (13, 10, ("/x/eon-orbit/eon-orbit-worker",), "child"),  # no host parent
            (14, 11, ("/tmp/eonbase-run/wl.sh", "idle"), "child"),  # "eonbase" in path
            (17, 1, ("/x/bin/eon-orbit", "list"), "child"),  # not `serve`
            (
                15,
                10,
                ("python3", "s.py", "--venus-stub", "/c", "/s"),
                "presentation_stub",
            ),
        ]
        roles = mod.classify_roles([(p, pp, a) for p, pp, a, _ in rows])
        self.assertEqual(roles, {p: r for p, _, _, r in rows})

    def test_summarize_memory_counts_each_eon_role_once(self) -> None:
        procs = [
            proc(10, 1, "supervisor", 1024, 512),
            proc(11, 10, "orbit_host", 8192, 2048),
            proc(12, 11, "bend_worker", 65536, 16384),
            proc(13, 11, "child", 1 << 20, 1 << 18),
            proc(14, 10, "presentation_stub", 1 << 24, 1 << 22),
        ]
        out = mod.summarize_memory(procs, live_n=2)
        self.assertEqual(out["eon_total_rss_bytes"], 74752)
        self.assertEqual(out["eon_total_pss_bytes"], 18944)
        self.assertEqual(out["rss_per_terminal_kib"], 36.5)
        self.assertEqual(out["pss_per_terminal_kib"], 9.25)
        self.assertEqual(out["by_role"]["bend_worker"]["fds"], 3)


class TestRunControl(unittest.TestCase):
    def test_failure_tags(self) -> None:
        cases = {
            "orbit: No space left on device (os error 28)": "env-limit",
            "[Errno 24] Too many open files": "env-limit",
            "bash: fork: retry: EAGAIN": "env-limit",
            '{"error":{"code":"terminal-start","detail":"session is limited to 256 terminals"}}': "eon-limit",
            "timeout: 3 of 32 terminals ready": "unclassified",
            "RuntimeError: probe failed": "unclassified",
        }
        for error, tag in cases.items():
            with self.subTest(error):
                self.assertEqual(mod.classify_failure(error), tag)

    def test_probe_files_are_atomic_and_consumed_even_when_corrupt(self) -> None:
        with tempfile.TemporaryDirectory() as d:
            ctl = Path(d)
            mod.put_json(ctl / "venus.json", {"pid": 1})
            self.assertEqual(json.loads((ctl / "venus.json").read_text()), {"pid": 1})
            (ctl / "probe.cmd").write_text('{"s": "/x", "h": ')
            mod.serve_probe(ctl)
            out = json.loads((ctl / "probe.out").read_text())
            self.assertFalse(out["ok"])
            self.assertIn("JSONDecodeError", out["error"])
            self.assertEqual(
                sorted(p.name for p in ctl.iterdir()), ["probe.out", "venus.json"]
            )

    def test_cli_rejects_bad_arguments_before_spawning(self) -> None:
        bad = [
            [],
            [*BASE, "--tracks", "orbit,bogus"],
            [*BASE, "--modes", "busy"],
            [*BASE, "--tracks", ","],
            [*BASE, "--steps", "100,0"],
            [*BASE, "--steps", "10,x"],
            [*BASE, "--probes", "0"],
            [*BASE, "--attach-cycles", "-1"],
        ]
        for argv in bad:
            with self.subTest(argv), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as ctx:
                    mod.main(argv)
                self.assertEqual(ctx.exception.code, 2)

    def test_refuses_laptop_and_non_linux_before_spawning(self) -> None:
        expected = 3 if sys.platform == "linux" else 2
        with (
            mock.patch.object(mod.socket, "gethostname", return_value="pop-os"),
            mock.patch.object(mod, "run_step") as run_step,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(mod.main(BASE), expected)
            with mock.patch.object(mod.sys, "platform", "darwin"):
                self.assertEqual(mod.main(BASE), 2)
        run_step.assert_not_called()


if __name__ == "__main__":
    unittest.main()
