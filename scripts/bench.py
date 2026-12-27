#!/usr/bin/env python3
"""Measure sdoc: size, time to first text, memory and idle CPU. Linux only.

    scripts/bench.py target/dist/sdoc [URL ...]

Runs each page three times in a private pseudo-terminal and prints medians as Markdown.
Uses temporary directories, so nothing of yours is read or changed.
"""
import fcntl, os, pty, select, shutil, signal, statistics, struct, sys, tempfile, termios, time

RUNS, SETTLE, IDLE = 3, 2.0, 2.0
FIXTURES = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "fixtures")


def start(binary, args, home):
    pid, master = pty.fork()
    if pid == 0:
        env = {k: v for k, v in os.environ.items() if k not in ("TMUX", "STY", "NO_COLOR", "COLORFGBG")}
        env.update(TERM="xterm-256color", XDG_CACHE_HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home)
        os.execve(binary, [binary, *args], env)
    fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
    return pid, master


def read_until(master, done, limit):
    """Read the screen until `done(bytes)`. Answers the terminal query as a plain terminal."""
    seen, end = b"", time.monotonic() + limit
    while time.monotonic() < end:
        if select.select([master], [], [], 0.05)[0]:
            try:
                data = os.read(master, 65536)
            except OSError:
                break
            seen += data
            if b"\x1b[c" in data:
                os.write(master, b"\x1b[?62c")
        if done(seen):
            return True
    return False


def status(pid, field):
    with open(f"/proc/{pid}/status") as f:
        return int(next(line for line in f if line.startswith(field)).split()[1])


def ticks(pid):
    with open(f"/proc/{pid}/stat") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


def measure(binary, args, text, home):
    begin = time.monotonic()
    pid, master = start(binary, args, home)
    try:
        if not read_until(master, lambda seen: text in seen, 30):
            return None
        first = (time.monotonic() - begin) * 1000
        # Let the page finish before calling it idle.
        read_until(master, lambda _: False, SETTLE)
        before = ticks(pid)
        read_until(master, lambda _: False, IDLE)
        cpu = (ticks(pid) - before) / os.sysconf("SC_CLK_TCK") / IDLE * 100
        return first, status(pid, "VmRSS") / 1024, cpu, status(pid, "Threads")
    finally:
        os.kill(pid, signal.SIGTERM)
        os.waitpid(pid, 0)
        os.close(master)


def report(label, rows):
    if not rows:
        print(f"| {label} | failed | | | |", flush=True)
        return
    first, memory, cpu, threads = (statistics.median(column) for column in zip(*rows))
    print(f"| {label} | {first:.0f} ms | {memory:.0f} MB | {cpu:.2f} % | {threads:.0f} |", flush=True)


def bench(binary, label, args, text, saved=None):
    """Each run gets a fresh home, or a copy of `saved`. Returns the last home if it worked."""
    rows, last = [], None
    for _ in range(RUNS):
        home = tempfile.mkdtemp(prefix="sdoc-bench-", dir=WORK)
        if saved:
            shutil.copytree(saved, home, dirs_exist_ok=True)
        if row := measure(binary, args, text, home):
            rows.append(row)
            last = home
    report(label, rows)
    return last


def main():
    binary = os.path.abspath(sys.argv[1])
    print(f"Binary: {os.path.getsize(binary) / 1e6:.1f} MB\n")
    print("| Page | First text | Memory | Idle CPU | Threads |\n| --- | --- | --- | --- | --- |")
    bench(binary, "Local file", [os.path.join(FIXTURES, "static.html")], b"Plain")
    for url in sys.argv[2:]:
        # The line under the page's title.
        title = "═".encode()
        if saved := bench(binary, url, [url], title):
            bench(binary, f"{url}, saved copy, offline", ["--offline", url], title, saved)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="sdoc-bench-") as WORK:
        main()
