// SPDX-License-Identifier: GPL-3.0-or-later
//! How the app runs `gimbal-install`. On the live USB it goes through pkexec
//! (the polkit action lets the live user run it without a password); pkexec
//! passes only stdin, stdout and stderr through (polkit 128,
//! src/programs/pkexec.c:1024), which is why the secrets travel on stdin.
//!
//! GIMBAL_INSTALLER_BACKEND names another program to run instead, without
//! pkexec: the tests' fake backend, or a development copy.
//!
//! Both programs are run by absolute path where possible: on NixOS pkexec is
//! the setuid wrapper in /run/wrappers/bin, which an autostarted app's PATH
//! may not have yet, and polkit's rule names gimbal-install's real path (the
//! live USB exports it as GIMBAL_INSTALL).

#[derive(Debug, Clone, PartialEq)]
pub struct Backend {
    pub program: String,
    pub pkexec: bool,
    /// Switch the live session's keyboard (Mango) to the chosen layout, so
    /// the password is typed with the layout the installed system will use.
    /// Off for the tests' fake backend.
    pub set_live_layout: bool,
}

/// NixOS's setuid wrapper first, then whatever `pkexec` is on PATH.
pub fn pkexec_path() -> String {
    let wrapper = "/run/wrappers/bin/pkexec";
    if std::path::Path::new(wrapper).exists() {
        wrapper.to_string()
    } else {
        "pkexec".to_string()
    }
}

impl Backend {
    pub fn from_env() -> Backend {
        match std::env::var("GIMBAL_INSTALLER_BACKEND") {
            Ok(program) if !program.is_empty() => Backend {
                program,
                pkexec: false,
                set_live_layout: false,
            },
            _ => Backend {
                program: std::env::var("GIMBAL_INSTALL")
                    .ok()
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "gimbal-install".into()),
                pkexec: true,
                set_live_layout: true,
            },
        }
    }

    fn argv(&self, args: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        if self.pkexec {
            out.push(pkexec_path());
        }
        out.push(self.program.clone());
        out.extend(args.iter().map(|s| s.to_string()));
        out
    }

    /// As root, so the disk list includes what is on each disk.
    pub fn probe_argv(&self) -> Vec<String> {
        self.argv(&["probe", "--json"])
    }

    pub fn run_argv(&self, answers_file: &str, confirm_erase: &str) -> Vec<String> {
        self.argv(&[
            "run",
            "--answers",
            answers_file,
            "--confirm-erase",
            confirm_erase,
            "--events",
        ])
    }
}

/// The Mango commands that switch the live session to a layout: the variant
/// first, then the layout (each `setoption` re-applies the keymap; Mango's
/// src/dispatch/bind.c `setoption` → reset_option → reset_keyboard_layout).
pub fn mango_layout_commands(layout: &str, variant: &str) -> [Vec<String>; 2] {
    let mmsg = if std::path::Path::new("/run/current-system/sw/bin/mmsg").exists() {
        "/run/current-system/sw/bin/mmsg"
    } else {
        "mmsg"
    };
    [
        vec![
            mmsg.into(),
            "dispatch".into(),
            format!("setoption,xkb_rules_variant,{variant}"),
        ],
        vec![
            mmsg.into(),
            "dispatch".into(),
            format!("setoption,xkb_rules_layout,{layout}"),
        ],
    ]
}

/// The Mango instance `mmsg` talks to. `mmsg` reads only
/// MANGO_INSTANCE_SIGNATURE, which an app started by a systemd user service
/// (the live USB's autostart) doesn't have, so fall back to Mango's socket in
/// the runtime folder: `mango-<pid>.sock`, the newest if there are several.
pub fn mango_signature() -> Option<String> {
    if let Ok(sig) = std::env::var("MANGO_INSTANCE_SIGNATURE")
        && !sig.is_empty()
    {
        return Some(sig);
    }
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
    find_mango_socket(std::path::Path::new(&runtime))
}

pub fn find_mango_socket(dir: &std::path::Path) -> Option<String> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("mango-") && name.ends_with(".sock")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(time, _)| *time)
        .map(|(_, path)| path.to_string_lossy().into_owned())
}

/// What the app writes on stdin after the secrets line to cancel.
pub const CANCEL_LINE: &str = "cancel\n";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_commands_set_the_variant_then_the_layout() {
        let [v, l] = mango_layout_commands("de", "nodeadkeys");
        assert_eq!(
            &v[1..],
            ["dispatch", "setoption,xkb_rules_variant,nodeadkeys"]
        );
        assert_eq!(&l[1..], ["dispatch", "setoption,xkb_rules_layout,de"]);
    }

    #[test]
    fn the_newest_mango_socket_is_found() {
        let dir = std::env::temp_dir().join(format!("gi-mango-sock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(find_mango_socket(&dir), None);
        std::fs::write(dir.join("mango-10.sock"), "").unwrap();
        std::fs::write(dir.join("wayland-0"), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("mango-20.sock"), "").unwrap();
        assert_eq!(
            find_mango_socket(&dir),
            Some(dir.join("mango-20.sock").to_string_lossy().into_owned())
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn argv_with_and_without_pkexec() {
        let real = Backend {
            program: "gimbal-install".into(),
            pkexec: true,
            set_live_layout: false,
        };
        assert_eq!(
            real.probe_argv(),
            [pkexec_path().as_str(), "gimbal-install", "probe", "--json"]
        );
        assert_eq!(
            real.run_argv("/tmp/a.json", "/dev/disk/by-id/x"),
            [
                pkexec_path().as_str(),
                "gimbal-install",
                "run",
                "--answers",
                "/tmp/a.json",
                "--confirm-erase",
                "/dev/disk/by-id/x",
                "--events"
            ]
        );
        let fake = Backend {
            program: "/t/fake".into(),
            pkexec: false,
            set_live_layout: false,
        };
        assert_eq!(fake.probe_argv(), ["/t/fake", "probe", "--json"]);
    }
}
