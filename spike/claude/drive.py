#!/usr/bin/env python3
"""python3 -I drive.py --cwd DIR [--log FILE] --send-after SECONDS TEXT [--send-after S T ...] -- <argv>
Runs argv in a PTY, types each TEXT + '\\r' after its delay (seconds from start),
mirrors output to log, prints child's exit code. --total SECONDS caps runtime."""
import argparse, os, pty, select, sys, time, signal
p = argparse.ArgumentParser()
p.add_argument("--cwd", required=True)
p.add_argument("--log", default="drive.log")
p.add_argument("--total", type=float, default=120)
p.add_argument("--send-after", nargs=2, action="append", default=[], metavar=("SECONDS", "TEXT"))
p.add_argument("--kill-after", type=float, default=None, help="SIGKILL child after N seconds")
p.add_argument("argv", nargs=argparse.REMAINDER)
a = p.parse_args()
argv = a.argv[1:] if a.argv and a.argv[0] == "--" else a.argv
sends = sorted((float(s), t) for s, t in a.send_after)
pid, fd = pty.fork()
if pid == 0:
    os.chdir(a.cwd)
    os.execvp(argv[0], argv)
import fcntl, termios, struct
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 160, 0, 0))
log = open(a.log, "wb")
t0 = time.time(); status = None; killed = False
while True:
    now = time.time() - t0
    while sends and sends[0][0] <= now:
        _, t = sends.pop(0)
        os.write(fd, t.encode()); time.sleep(0.3); os.write(fd, b"\r")
    if a.kill_after is not None and now >= a.kill_after and not killed:
        os.kill(pid, signal.SIGKILL); killed = True
    if now > a.total:
        os.kill(pid, signal.SIGKILL)
    r, _, _ = select.select([fd], [], [], 0.2)
    if r:
        try:
            d = os.read(fd, 65536)
        except OSError:
            d = b""
        if d:
            log.write(d); log.flush()
    done, st = os.waitpid(pid, os.WNOHANG)
    if done:
        status = st; break
log.close()
code = os.waitstatus_to_exitcode(status)
print(f"exit_code={code}")
sys.exit(0)
