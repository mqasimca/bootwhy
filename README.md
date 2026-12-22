# bootwhy

Find common Linux boot problems in kernel and systemd messages. Each finding
shows how many lines matched and suggests a check you can run locally.

## Build and try it

Use stable Rust with edition 2024 support. Live scans require Linux, systemd
and permission to read the relevant journal entries. Try a synthetic message
without accessing the journal first.

```sh
cargo build --release --locked
printf '%s\n' 'cfg80211: failed to load regulatory.db' | target/release/bootwhy wifi --input -
```

```text
Bootwhy | input | 1 nonempty line

Wireless regulatory database load failed (matches 1)
  Check wireless-regdb and iw reg get. If the driver loads early, check for regulatory.db in the initramfs.
```

Install for your user with `cargo install --path . --locked`.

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

Live scans read kernel and PID 1 messages for the entire selected boot,
including events after startup. Check `journalctl --list-boots` for retained
history. For files and stdin, use raw English message lines as produced by
`journalctl -o cat`. The limit per line is 1 MiB including the newline.

A single incident can produce several matches. A failed request may later
succeed. Compare counts with care when boots differ in duration or journal
coverage. A clean report only means the available lines matched no selected
rule. Bootwhy cannot confirm a root cause or inspect initramfs contents.

## Privacy and automation

Bootwhy reads messages locally, keeps aggregate counts, and writes no logs.
It makes no network requests or system changes. Reports contain fixed
descriptions, categories and counts. Treat exported journals as sensitive.
Use synthetic messages in bug reports.

JSON includes the source, optional topic, nonempty line totals and findings.
Each finding has an ID, summary, suggested next check, match count and a
previous count (null outside comparison mode). A zero current count can
appear when a symptom matched only in the previous boot.

Exit codes are 0 for a completed scan including findings, 1 for a runtime
error such as empty input, and 2 for invalid arguments.

## Development

The library owns the matching rules and comparison logic. The binary
handles arguments, input sources and rendering. Integration tests use a
simulated journal command and synthetic messages.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```
