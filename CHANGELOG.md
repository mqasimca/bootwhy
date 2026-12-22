# Bootwhy 1.0.0

Bootwhy reads Linux kernel and systemd messages, ranks likely problems and
suggests checks. It leaves system settings unchanged.

## Highlights

- Browse startup phases, the critical chain, findings and history in the terminal.
- Inspect PCIe, NVMe, GPU, Wi-Fi, storage, memory, crash and power events.
- Compare boots and check for a slower startup against saved local timings.
- Export JSON or standalone HTML without copying raw journal messages.

This release adds support for plain-text systemd activation data, protects
concurrent history writes and includes additional diagnostic fixtures.
Related messages suggest what to investigate and cannot establish causation.

## Installation

Download both release assets into an empty directory on x86-64 Linux with
glibc. Verify the archive and install for your user.

```sh
sha256sum -c checksums.txt &&
  tar -xzf bootwhy-linux-x86_64.tar.gz &&
  install -Dm755 bootwhy "$HOME/.local/bin/bootwhy"
"$HOME/.local/bin/bootwhy" --tui
```

Live scans require access to the systemd journal. Use `--input` for exported
message lines. History is opt-in with `--timing --record`.

The archive includes a manual, five shell completions, documentation
and third-party notices.
