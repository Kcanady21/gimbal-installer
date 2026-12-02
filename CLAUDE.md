# Gimbal Installer: rules for agents

Gimbal Installer is the graphical installer on the Gimbal OS live USB: Rust,
GTK4 + libadwaita, for Wayland. It asks the questions, then runs gimbal-nix's
`gimbal-install` script and shows its progress. **It does no disk work
itself.** The script's interface (probe JSON, answers file, secrets line,
events) is in `../gimbal-nix-prompts/HANDOFF-11-report.md`; the plan is
`../gimbal-installer-prompts/SCOPE.md`. Kyle owns it and approves every change.

## Layout

```
crates/gi-core   probe, answers, events, lists, strength, summary, backend. No GTK.
crates/gi-ui     the app (binary gimbal-installer): ui.rs (pages), runner.rs (child process)
tests/           fake-gimbal-install (the tests' backend), the Mango fixture for headless.sh
nix/             the NixOS module (pkexec polkit rule); flake.nix builds the package
packaging/       the .desktop file
scripts/         check.sh, headless.sh
```

- `gi-core` has `#![forbid(unsafe_code)]` and never depends on GTK
  (`deny.toml` enforces this).

## Paths and toolchain

```
PROJ="/home/kyle/Documents/03.) Code-Projects/gimbal-installer"
T="$HOME/.rustup/toolchains/1.95.0-x86_64-unknown-linux-gnu/bin"
```

Quote every path. Run cargo with `PATH="$T:$PATH"`.

## Done means

`scripts/check.sh` passes: fmt, clippy `-D warnings`, the tests on a private
display (`scripts/headless.sh`), the release build and `cargo deny check`.
Never run the UI tests on the desktop's own display: their windows take the
keyboard focus.

## Rules

- **The app never touches a disk.** Everything goes through `gimbal-install`.
  The checks in `gi_core::answers` mirror `installer/install.sh`; when the
  script changes, change them too.
- **Secrets travel only on the child's stdin** (one JSON line), never in
  arguments, files, logs or the environment. Clear them after writing.
- **Tests use `tests/fake-gimbal-install`.** Never point a test at the real
  script.
- **Every user-facing string is plain words** (D5: as little terminal as
  possible). The log stays behind "Details".
- Only Claude and ChatGPT run git commands; changes to git state need Kyle's
  approval; push only when Kyle says "push". No sudo.
- Every source file starts with `// SPDX-License-Identifier: GPL-3.0-or-later`.
