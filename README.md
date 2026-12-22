# Bootwhy

[![CI](https://github.com/mqasimca/bootwhy/actions/workflows/ci.yml/badge.svg)](https://github.com/mqasimca/bootwhy/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/mqasimca/bootwhy)](https://github.com/mqasimca/bootwhy/releases/latest)

Find out where Linux startup time went and which failures deserve a closer
look. Bootwhy reads kernel and systemd messages, groups related symptoms,
and suggests the next check. Use the terminal dashboard for exploration,
JSON for scripts, or offline HTML reports for sharing.

![Bootwhy timing dashboard showing a selected initrd phase and the systemd critical chain](docs/timeline.png)

*Dashboard examples use synthetic messages and timings.*

## Install on x86-64 Linux

Download the archive and checksum from the [latest GitHub release](https://github.com/mqasimca/bootwhy/releases/latest).
From an empty directory, run the following commands as your normal user.

```sh
base=https://github.com/mqasimca/bootwhy/releases/latest/download
curl -fLO "$base/bootwhy-linux-x86_64.tar.gz" &&
  curl -fLO "$base/checksums.txt" &&
  sha256sum -c checksums.txt &&
  tar -xzf bootwhy-linux-x86_64.tar.gz &&
  install -Dm755 bootwhy "$HOME/.local/bin/bootwhy"
"$HOME/.local/bin/bootwhy" --version
```

Add `~/.local/bin` to your PATH if needed. The archive includes
`man/bootwhy.1` and completions for five shells. Run
`man -l man/bootwhy.1` to read the manual without installing it.

The release targets glibc Linux. Live scans need journal access and
systemd. Offline scans only need the binary and plain message lines.

## Start here

```sh
bootwhy                 # prioritize findings for this boot
bootwhy --tui           # explore the timing and hardware tabs
bootwhy --compare       # check which symptoms changed since the last boot
bootwhy --timing        # inspect startup phases and service activation
bootwhy --html > findings.html
```

![A PCIe error followed by storage and mount failures in the findings dashboard](docs/findings.png)

## Build from source

Clone the repository and use current stable Rust. This example reads a
synthetic message without accessing your journal.

```sh
git clone https://github.com/mqasimca/bootwhy.git
cd bootwhy
cargo build --release --locked
printf '%s\n' 'cfg80211: failed to load regulatory.db' | target/release/bootwhy wifi --input -
```

```text
Bootwhy | input | 1 nonempty line

[warning] Wireless regulatory database load failed (matches 1) | high confidence in symptom
  Check wireless-regdb and iw reg get. If the driver loads early, check for regulatory.db in the initramfs.
```

Install for your user with `cargo install --path . --locked`.

## Interactive dashboard

Run `bootwhy --tui` in a terminal. Use Tab or the left and right arrows to
switch between findings, startup timing, hardware and history. Scroll with
the up and down arrows, press **r** to refresh, and **q** to quit.
Opening a tab reads fresh data and never records a sample.

In **Timing**, press `[` and `]` to select a phase. Horizontal bars show
the order and duration of the reported phases. The selected phase shows
its cumulative start and end in milliseconds and its share of startup.
Systemd rounds these values. The History chart reads left to right from
oldest to newest, scaled to the longest saved boot in the displayed window.

`bootwhy --hardware --json` reports the CPU vendor and counts of PCI display
and NVMe controllers. The inventory reads /proc/cpuinfo and Linux sysfs.
Device names, addresses and serial numbers stay out of reports.

## Usage

```sh
bootwhy                         # current boot
bootwhy services --previous     # previous boot
bootwhy --compare               # current and previous counts side by side
bootwhy firmware --json         # structured report
bootwhy storage --input boot.log
journalctl -k -b -o cat --no-pager | bootwhy memory --input -
```

| Topic | Symptoms |
| --- | --- |
| wifi | Wireless regulatory database load failure |
| firmware | Regulatory database failure or failed direct firmware request |
| services | Failed unit start, dependency or mount |
| storage | Failed mount or block I/O error |
| memory | Kernel out-of-memory kill |
| kernel | Initialization calls taking at least 100 ms |
| drivers | Slow initialization calls, driver probe timeouts and GPU events |
| gpu | NVIDIA Xid and adapter failures, AMD GPU initialization failures and ring timeouts |
| sleep | Suspend interruptions and device resume errors |
| pcie | Fatal PCIe errors, link training and readiness failures |
| nvme | Controller initialization failures and command timeouts |
| crash | Kernel panic, oops and watchdog lockup messages |

Findings appear in descending severity order from critical through high,
warning and notice. A possible link appears when a recognized precursor
occurs within the previous 20 nonempty lines of the same input. For example,
an NVMe timeout followed by a block I/O error suggests checking whether
both messages refer to the same drive. Bootwhy retains no device identifiers.
Use one boot per input file. Correlations can include evidence outside the
selected topic and never span separate scans.

For crash analysis, try `bootwhy crash --previous` or supply saved messages
with `--input`. A panic may interrupt journal writes. This command reads
message text and cannot recover missing entries or decode memory dumps.

Run `bootwhy drivers` to check how many kernel initialization timings are
available. Zero means no usable initcall timings were found. The kernel
must have logged these details for the duration check to work.

Confidence describes the message match. High means a direct event or
measured threshold. Medium flags patterns with more ambiguity, including
early wake events and probe timeouts. These labels are rule-based.
They do not estimate the probability of a root cause.

Live scans read kernel and PID 1 messages for the entire selected boot,
including events after startup. Check `journalctl --list-boots` for retained
history. For files and stdin, use raw English message lines as produced by
`journalctl -o cat`. The limit per line is 1 MiB including the newline.

A single incident can produce several matches. A failed request may later
succeed. Compare counts with care when boots differ in duration or journal
coverage. A clean report only means the available lines matched no selected
rule. Bootwhy cannot confirm a root cause from these messages alone.

## Startup timing

```sh
bootwhy --timing
bootwhy --timing --json
```

This separate current-boot report requires `systemd-analyze time` and
`systemd-analyze blame`. Bootwhy uses plain output when the installed version
rejects the JSON flag. It shows the total and available phases
in milliseconds. Each service activation lasting at least one second is
identified by its one-based row in the full blame output. Unit names can
contain personal information, so they stay out of both report formats.
Run `systemd-analyze blame --no-pager` locally to look up the rows. Order
can change as more services start.

Activation times can overlap and include services started later. Bootwhy
also runs `systemd-analyze critical-chain` and ranks explicitly timed
activations by duration in JSON. The text report draws the dependency
chain with anonymized unit types. It shows the systemd critical path,
which can omit parallel branches of the full dependency graph. Row numbers count units from the top, starting
at one and excluding the legend. A unit can wait for dependencies without
showing a long activation. Timing JSON includes `total_ms`, `phases_ms`,
`slow_services` and `critical_chain` (null when unavailable).

## Local timing history

```sh
bootwhy --timing --record
bootwhy --history
bootwhy --history --json
```

Record once after each boot to compare startup performance. Each invocation
with `--record` adds a separate sample, even during the same boot. History
shows the latest 30 samples in recording order. The change column compares
total milliseconds with the preceding displayed sample.

Recording uses a directory lock and hard links on a local filesystem.
Files live in `$XDG_STATE_HOME/bootwhy` or `~/.local/state/bootwhy`.
Each new `timing-N.json` file is owner-only and contains numeric durations
and counts, with null for unavailable values. Older files remain until you
remove them. Boot IDs, dates, unit names and journal lines are omitted.

### Check for a slower boot

Run `bootwhy --regression` **before** recording the current boot. It compares
the current total to the median of the latest 30 saved samples, requiring
at least three. An increase of at least 10% and at least 1,000 ms flags a
possible regression. Use `--json` for the boolean `regression` field.
Repeated samples of one boot count separately.

## Wireless firmware evidence

```sh
bootwhy wifi --initramfs /boot/initramfs-linux.img
```

Supply a trusted, readable image corresponding to the selected boot.
Bootwhy runs `lsinitcpio --list --nocolor` and checks for regulatory.db
under lib/firmware or usr/lib/firmware, including .xz and .zst variants.
The result appears as `regulatory_db_listed` in JSON. If the journal also
reports a failed load, the advice reflects the listing. A missing entry
matters most when the driver starts before the root filesystem is available.
The check cannot verify which image booted, resolve symlinks or validate
the database signature. Each external timing or image listing is limited
to 16 MiB.

## Standalone HTML reports

```sh
bootwhy --html > findings.html
bootwhy crash --input saved.log --html > crash.html
bootwhy --timing --html > startup.html
bootwhy --history --html > history.html
```

Open the generated file locally. Each document contains its own styles,
uses no scripts or network resources, and includes only the selected report.
Review the symptoms and timing details before sharing. Shell redirection
replaces an existing file with the same name.

## Privacy and automation

Bootwhy reads messages locally, keeps aggregate results, and writes no logs.
Only `--record` saves timing samples. Bootwhy makes no network requests
and leaves system settings untouched. Treat exported journals as sensitive.
Use synthetic messages in bug reports.

JSON includes the source, optional topic, nonempty line totals and findings.
Each finding has an ID, severity, confidence, correlations, summary, suggested next check, match count and a
previous count (null outside comparison mode). A zero current count can
appear when a symptom matched only in the previous boot.

Exit codes are 0 for a completed scan including findings, 1 for a runtime
error such as empty input, and 2 for invalid arguments.

## Packaging

Generate a manual with `bootwhy --man > bootwhy.1` and shell completions
with `bootwhy --completions zsh > _bootwhy`. Bash, Fish, Elvish and
PowerShell are also supported.

On Linux x86-64, `scripts/package.sh` creates a tarball and SHA-256 checksum
file in `target/dist`. GitHub Actions tests pushes to main and pull requests.
Publishing a GitHub release with a matching version tag builds the archive
and attaches the files to the release.

For Arch Linux and CachyOS, copy `packaging/arch/PKGBUILD` to an empty
directory and run `makepkg` there. The development package builds from the
latest main branch. Review the source before building.

## Development and verification

The library streams input and evaluates rules from `src/rules.rs`.
`src/source.rs` owns external commands. `src/history.rs` owns local storage.
The CLI, TUI and HTML renderers consume the same typed findings.
Integration tests use synthetic messages under `tests/fixtures` and
stand-in commands under `tests/bin`.

The 1.0 release candidate was exercised against the live journal and
timing tools on CachyOS. Offline JSON and HTML scans also ran with Debian
13 and Ubuntu 24.04 runtime libraries. Those isolated checks do not
exercise a running systemd instance.

To reproduce the scan benchmark, run `scripts/package.sh` and then
`python3 scripts/benchmark.py`. It measures the median of ten runs after
two warmups, including startup and JSON output. A local x86-64 Linux run
took about 1.1 ms for 2,000 synthetic lines, 7.7 ms for 20,000 and 36.5 ms
for 100,000. These measurements exclude journal collection and vary by host.

Run the checks below with Rustfmt, Clippy and cargo-audit installed.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo audit
```
