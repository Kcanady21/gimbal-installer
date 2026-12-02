// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs `gimbal-install` (gi_core::backend) as a child process: `probe` once
//! at start, and `run` for the install, whose JSON events arrive line by line
//! on stdout. The secrets go on stdin, never in arguments or files.

use std::ffi::OsStr;

use gi_core::answers::{Answers, Secrets};
use gi_core::backend::{Backend, CANCEL_LINE};
use gi_core::events::{Event, parse_line};
use gi_core::probe::Probe;
use gtk::gio;
use gtk::gio::prelude::*;
use gtk::glib;

fn spawn(argv: &[String], flags: gio::SubprocessFlags) -> Result<gio::Subprocess, String> {
    let args: Vec<&OsStr> = argv.iter().map(OsStr::new).collect();
    gio::Subprocess::newv(&args, flags)
        .map_err(|e| format!("Couldn't start the installer ({}): {e}", argv.join(" ")))
}

/// `gimbal-install probe --json`, parsed.
pub async fn probe(backend: &Backend) -> Result<Probe, String> {
    let proc = spawn(
        &backend.probe_argv(),
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    )?;
    let (out, err) = proc
        .communicate_utf8_future(None)
        .await
        .map_err(|e| format!("The computer check failed: {e}"))?;
    if !proc.is_successful() {
        let err = err.map(|s| s.to_string()).unwrap_or_default();
        return Err(format!("The computer check failed. {}", err.trim()));
    }
    Probe::parse(out.as_deref().unwrap_or(""))
}

/// A running install. Drop it only after the done event.
pub struct Install {
    _proc: gio::Subprocess,
    stdin: Option<gio::OutputStream>,
}

impl Install {
    /// Starts `gimbal-install run` and calls `on_event` for every event, then
    /// `on_exit` once stdout closes.
    pub fn start(
        backend: &Backend,
        answers: &Answers,
        secrets: Secrets,
        mut on_event: impl FnMut(Event) + 'static,
        on_exit: impl FnOnce() + 'static,
    ) -> Result<Install, String> {
        let dir = glib::user_runtime_dir();
        let answers_path = dir.join("gimbal-installer-answers.json");
        std::fs::write(&answers_path, answers.to_json())
            .map_err(|e| format!("Couldn't write the answers file: {e}"))?;
        let argv = backend.run_argv(&answers_path.to_string_lossy(), &answers.disk);
        let proc = spawn(
            &argv,
            gio::SubprocessFlags::STDIN_PIPE
                | gio::SubprocessFlags::STDOUT_PIPE
                | gio::SubprocessFlags::STDERR_MERGE,
        )?;
        let stdin = proc.stdin_pipe();
        if let Some(stdin) = &stdin {
            let mut line = secrets.line();
            let written = stdin.write_all(line.as_bytes(), gio::Cancellable::NONE);
            // Don't keep the secrets in memory longer than needed.
            line.clear();
            drop(secrets);
            written.map_err(|e| format!("Couldn't pass the passwords to the installer: {e}"))?;
            let _ = stdin.flush(gio::Cancellable::NONE);
        }
        let stdout = proc.stdout_pipe().ok_or("The installer has no output.")?;
        let data = gio::DataInputStream::new(&stdout);
        glib::spawn_future_local(async move {
            while let Ok(Some(line)) = data.read_line_utf8_future(glib::Priority::DEFAULT).await {
                on_event(parse_line(&line));
            }
            on_exit();
        });
        Ok(Install { _proc: proc, stdin })
    }

    /// Asks the installer to stop: a "cancel" line on stdin (the live user
    /// can't signal a root process).
    pub fn cancel(&self) {
        if let Some(stdin) = &self.stdin {
            let _ = stdin.write_all(CANCEL_LINE.as_bytes(), gio::Cancellable::NONE);
            let _ = stdin.flush(gio::Cancellable::NONE);
        }
    }
}
