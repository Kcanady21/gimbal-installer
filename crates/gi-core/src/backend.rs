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
    /// GIMBAL_INSTALLER_FAKE_WIFI: a file of fake Wi-Fi networks for the
    /// Internet page (gi-ui `wifi.rs`). Without it, the real installer talks
    /// to NetworkManager and a fake backend has no Wi-Fi at all.
    pub fake_wifi: Option<String>,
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
                fake_wifi: std::env::var("GIMBAL_INSTALLER_FAKE_WIFI")
                    .ok()
                    .filter(|p| !p.is_empty()),
            },
            _ => Backend {
                program: std::env::var("GIMBAL_INSTALL")
                    .ok()
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "gimbal-install".into()),
                pkexec: true,
                set_live_layout: true,
                fake_wifi: None,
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

/// The file, under the config folder, that the live session's Mango config
/// sources last (gimbal-nix `desktop/mango.nix`, live USB only). Mango
/// reloads its config whenever one of its files changes (the display plugin
/// saving `monitors.conf`, Noctalia rewriting its colours), and a reload goes
/// back to the config's layout. With the choice in this file, a reload keeps
/// it.
pub const LIVE_KEYBOARD_CONF: &str = "mango/live-keyboard.conf";

/// The contents of [`LIVE_KEYBOARD_CONF`], or `None` for a name that isn't a
/// plain XKB name. No variant line when the variant is empty: Mango refuses
/// `key=` with no value (src/config/load.c `parse_config_line`), and a reload
/// starts from no variant.
pub fn live_keyboard_conf(layout: &str, variant: &str) -> Option<String> {
    let plain = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ','))
    };
    if layout.is_empty() || !plain(layout) || !plain(variant) {
        return None;
    }
    let mut text = format!(
        "# Written by Gimbal Installer: the layout chosen in the live session.\n\
         xkb_rules_layout={layout}\n"
    );
    if !variant.is_empty() {
        text.push_str(&format!("xkb_rules_variant={variant}\n"));
    }
    Some(text)
}

/// Writes [`LIVE_KEYBOARD_CONF`] under `config_dir`, through a temporary
/// file and a rename so Mango never reads half a file.
pub fn write_live_keyboard_conf(
    config_dir: &std::path::Path,
    layout: &str,
    variant: &str,
) -> std::io::Result<()> {
    let Some(text) = live_keyboard_conf(layout, variant) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a plain XKB layout name",
        ));
    };
    let path = config_dir.join(LIVE_KEYBOARD_CONF);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("conf.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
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
    fn the_live_keyboard_file_holds_the_layout_and_any_variant() {
        assert_eq!(
            live_keyboard_conf("us", "workman").unwrap(),
            "# Written by Gimbal Installer: the layout chosen in the live session.\n\
             xkb_rules_layout=us\nxkb_rules_variant=workman\n"
        );
        let plain = live_keyboard_conf("us", "").unwrap();
        assert!(plain.ends_with("xkb_rules_layout=us\n"));
        assert!(!plain.contains("variant"));
        assert!(live_keyboard_conf("", "x").is_none());
        assert!(live_keyboard_conf("us\nexec=x", "").is_none());
        assert!(live_keyboard_conf("us", "a b").is_none());
    }

    #[test]
    fn the_live_keyboard_file_is_written_and_replaced() {
        let dir = std::env::temp_dir().join(format!("gi-live-kb-{}", std::process::id()));
        write_live_keyboard_conf(&dir, "us", "workman").unwrap();
        let path = dir.join(LIVE_KEYBOARD_CONF);
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("variant=workman")
        );
        write_live_keyboard_conf(&dir, "de", "").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("layout=de") && !text.contains("variant"));
        assert!(!path.with_extension("conf.tmp").exists());
        assert!(write_live_keyboard_conf(&dir, "us;x", "").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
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
            fake_wifi: None,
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
            fake_wifi: None,
        };
        assert_eq!(fake.probe_argv(), ["/t/fake", "probe", "--json"]);
    }
}
