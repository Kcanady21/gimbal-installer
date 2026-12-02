# Gimbal Installer

The graphical installer for [Gimbal OS](https://github.com/Kcanady21/gimbal-nix).
It opens on the Gimbal OS live USB, asks a few questions (keyboard, disk,
your account, region) and installs Gimbal OS, showing its progress in plain
words.

It does no disk work itself. It runs gimbal-nix's `gimbal-install` script
through `pkexec`: `gimbal-install probe --json` to see the computer, then
`gimbal-install run --answers FILE --confirm-erase DISK --events`, with the
passwords as one JSON line on stdin and one JSON event per line back.

Rust, GTK4 and libadwaita, for Wayland.

## Building

```sh
nix build            # the package
scripts/check.sh     # fmt, clippy, tests (on a private display), release build, cargo deny
```

The tests drive every page against `tests/fake-gimbal-install`, which replays
recorded output and never touches a disk.

## License

GPL-3.0-or-later.
