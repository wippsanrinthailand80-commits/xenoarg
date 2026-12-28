#!/usr/bin/env python3
"""PTY smoke test: เปิด Xenoarg UI (TypeScript) + แกน Rust ผ่านเทอร์มินัลจำลอง
แล้วกดปุ่มเหมือนผู้ใช้จริง: Tab×2 เข้าโหมด build (โมเดลปิด -> คำเตือน),
Enter รับทราบ, /help, ALT+F ถามงาน subagent, Ctrl+C ออก
วิธีรัน: python3 tests/pty_smoke.py <path-to-xenoarg-binary> <path-to-ui.js>
"""
import fcntl
import json
import os
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


def strip_ansi(text: str) -> str:
    out = []
    i = 0
    while i < len(text):
        if text[i] == "\x1b" and i + 1 < len(text) and text[i + 1] == "[":
            j = i + 2
            while j < len(text) and not ("@" <= text[j] <= "~"):
                j += 1
            i = j + 1
            continue
        out.append(text[i])
        i += 1
    return "".join(out)


class Expect:
    def __init__(self, fd):
        self.fd = fd
        self.buf = ""

    def pump(self, seconds=0.3):
        end = time.time() + seconds
        while time.time() < end:
            r, _, _ = select.select([self.fd], [], [], 0.1)
            if not r:
                continue
            try:
                data = os.read(self.fd, 65536)
            except OSError:
                break
            if not data:
                break
            self.buf += data.decode("utf-8", "ignore")

    def wait(self, needle, timeout=15):
        end = time.time() + timeout
        while time.time() < end:
            if needle in strip_ansi(self.buf):
                return True
            self.pump(0.3)
        return False

    def wait_any(self, needles, timeout=15):
        end = time.time() + timeout
        while time.time() < end:
            text = strip_ansi(self.buf)
            if any(n in text for n in needles):
                return True
            self.pump(0.3)
        return False

    def text(self):
        return strip_ansi(self.buf)


def main():
    if len(sys.argv) < 3:
        print("usage: pty_smoke.py <xenoarg-binary> <ui.js>")
        return 2
    binary, ui_js = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
    home = tempfile.mkdtemp(prefix="xenoarg-pty-home-")
    work = tempfile.mkdtemp(prefix="xenoarg-pty-work-")
    config = {
        "default_provider": "testopenai",
        "default_mode": "vibe",
        "default_effort": "medium",
        "max_steps": 10,
        "providers": [
            {"name": "testopenai", "type": "openai", "base_url": "http://127.0.0.1:9/v1",
             "api_key_env": "TEST_OPENAI_KEY", "supports_effort": True, "default_model": "gpt-test"},
            {"name": "ollama", "type": "ollama", "base_url": "http://127.0.0.1:9", "supports_effort": False},
        ],
    }
    with open(os.path.join(home, "config.json"), "w", encoding="utf-8") as f:
        json.dump(config, f)
    with open(os.path.join(home, "secrets.json"), "w") as f:
        f.write("{}")

    master, slave = pty.openpty()
    # จอแคบแนวตั้ง 40x22
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 22, 40, 0, 0))
    env = dict(os.environ)
    env.update({
        "TERM": "xterm-256color",
        "XENOARG_HOME": home,
        "XENOARG_CORE_BIN": binary,
        "XENOARG_UI": ui_js,
        "NO_COLOR": "",
    })
    proc = subprocess.Popen(
        [binary], stdin=slave, stdout=slave, stderr=slave,
        cwd=work, env=env, close_fds=True,
    )
    os.close(slave)
    ex = Expect(master)
    failures = []

    def check(label, cond):
        print(("PASS " if cond else "FAIL ") + label)
        if not cond:
            failures.append(label)

    try:
        check("เปิดจอเห็น XENOARG และแถบสถานะ Vibe coding", ex.wait("XENOARG") and ex.wait("Vibe coding"))
        # Tab: vibe -> build + โมเดลปิด (gpt-test) ต้องมีคำเตือน
        os.write(master, b"\t")
        check("เข้า AI build engineer ด้วยโมเดลปิดแล้วเห็นคำเตือน", ex.wait_any(["AI build engineer", "คุณกำลังใช้โมเดลปิด"]))
        check("เห็นข้อความคำเตือนโมเดลปิด", ex.wait("คุณกำลังใช้โมเดลปิด"))
        check("เห็นปุ่ม ok understood", ex.wait("ok understood"))
        # Enter = รับทราบ
        os.write(master, b"\r")
        ex.pump(2.0)
        # /help (พิมพ์ทีละตัวและรอคำเตือนปิดสนิทก่อน กันจังหวะเครื่องช้า)
        for ch in b"/help":
            os.write(master, bytes([ch])); ex.pump(0.25)
        os.write(master, b"\r")
        check("/help เปิดหน้าวิธีใช้ปุ่มลัด", ex.wait_any(["วิธีใช้งาน Xenoarg", "ปุ่มลัด Xenoarg", "สลับภาษาหน้าจอ"]))
        os.write(master, b"\x1b")
        ex.pump(0.5)
        # ALT+F ช่องว่าง -> ต้องถามว่าจะให้ทำอะไร
        os.write(master, b"\x1bf")
        check("ALT+F ช่องว่างถามงาน subagent", ex.wait("จะให้ subagent ทำอะไร"))
        os.write(master, b"\x1b")
        ex.pump(0.8)
        # ALT+A: กรอบตรวจ subagent
        os.write(master, b"\x1ba")
        check("ALT+A เปิดกรอบตรวจ subagent", ex.wait_any(["subagent ที่กำลังทำงาน", "กำลังรันอยู่"]))
        os.write(master, b"\x1b")
        ex.pump(0.8)
        # ออกด้วย Ctrl+C
        os.write(master, b"\x03")
        try:
            proc.wait(timeout=10)
            check("Ctrl+C ออกโปรแกรมได้", proc.returncode == 0)
        except subprocess.TimeoutExpired:
            check("Ctrl+C ออกโปรแกรมได้", False)
            proc.kill()
    finally:
        if proc.poll() is None:
            proc.kill()
        dump = os.environ.get("PTY_DUMP")
        if dump:
            with open(dump, "w", encoding="utf-8") as f:
                f.write(ex.text())
        os.close(master)

    if failures:
        print(f"PTY SMOKE FAIL: {len(failures)} จุด")
        return 1
    print("PTY SMOKE PASS (จอแคบ 40x22, Tab/คำเตือน, /help, ALT+F, ออกโปรแกรม)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
