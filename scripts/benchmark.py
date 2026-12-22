"""Measure complete local scans including process startup and JSON rendering."""
import json
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

binary = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/bootwhy").resolve()
for lines in (2_000, 20_000, 100_000):
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "sample.txt"
        block = b"Started example.service - synthetic startup event\n" * 99
        block += b"Failed to start example.service\n"
        path.write_bytes(block * (lines // 100))
        elapsed = []
        for _ in range(12):
            start = time.perf_counter_ns()
            output = subprocess.check_output([binary, "--input", path, "--json"])
            elapsed.append((time.perf_counter_ns() - start) / 1_000_000)
            report = json.loads(output)
            assert report["lines"] == lines
            assert report["findings"][0]["matches"] == lines // 100
        median = statistics.median(elapsed[2:])
        print(f"{lines:>7,} lines   {median:>7.2f} ms median   {lines * 1000 / median:,.0f} lines/s")
