"""Poor man's sampling profiler for hosts where perf_event_open is not allowed.

Use through gdb_sample.sh as the oracle's PROFILE_HOOK. Every tick it notes which
threads are on a CPU, stops the process, and records their leaf symbol.
"""
import collections
import os
import subprocess

import gdb

pid = int(os.environ["SAMPLE_PID"])
out = os.environ["SAMPLE_OUT"]
running = out + ".running"
interval = float(os.environ.get("SAMPLE_INTERVAL", "0.05"))
# Snapshot the on-CPU threads first: once stopped, every thread looks idle.
tick = (
    f"sleep {interval}; "
    f"awk '$3 == \"R\" {{print $1}}' /proc/{pid}/task/*/stat > '{running}' 2>/dev/null; "
    f"kill -INT {pid}"
)

counts = collections.Counter()
total = 0


def report():
    with open(out, "w") as f:
        f.write(f"on-CPU samples: {total}\n")
        for name, n in counts.most_common(40):
            f.write(f"{100 * n / total:6.2f}%  {name}\n")


gdb.execute("set pagination off")
gdb.execute("handle SIGINT stop print nopass")
gdb.execute("handle SIGPIPE SIGUSR1 SIGSEGV SIGILL SIGBUS SIGFPE nostop pass noprint")
while True:
    timer = subprocess.Popen(["sh", "-c", tick])
    try:
        gdb.execute("continue", to_string=True)
        timer.wait()
        with open(running) as f:
            tids = {int(line) for line in f if line.strip()}
        for thread in gdb.selected_inferior().threads():
            if thread.ptid[1] in tids:
                thread.switch()
                name = gdb.newest_frame().name() or "??"
                if "syscall" in name:  # say who entered the kernel
                    caller = gdb.newest_frame().older()
                    while caller and "syscall" in (caller.name() or ""):
                        caller = caller.older()
                    name += f" <- {(caller and caller.name()) or '??'}"
                counts[name] += 1
                total += 1
        if total:
            report()
    except (gdb.error, FileNotFoundError):
        break  # the process exited
