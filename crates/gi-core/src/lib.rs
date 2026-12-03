// SPDX-License-Identifier: GPL-3.0-or-later
//! Gimbal Installer's model. It drives `gimbal-install` (gimbal-nix handoff
//! 11): `probe --json` describes the computer, and `run --answers FILE
//! --confirm-erase DISK --events` installs, reading the secrets as one JSON
//! line on stdin and printing one JSON event per line. Nothing here touches
//! a disk or GTK.
#![forbid(unsafe_code)]

pub mod answers;
pub mod backend;
pub mod events;
pub mod lists;
pub mod probe;
pub mod strength;
pub mod summary;
pub mod wifi;
