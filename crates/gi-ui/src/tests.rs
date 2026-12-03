// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages against tests/fake-gimbal-install, on a private display
//! (scripts/headless.sh). Nothing here touches a disk.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gi_core::backend::Backend;
use gi_core::events::Outcome;
use gtk::{gio, glib};

use crate::ui::{self, Ui};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scratch(name: &str) -> PathBuf {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "gimbal-installer-test-{name}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A backend program: the fake, with these FAKE_* settings.
fn fake(dir: &Path, env: &[(&str, &str)]) -> Backend {
    let mut script = String::from("#!/usr/bin/env bash\n");
    for (k, v) in env {
        script.push_str(&format!("export {k}='{v}'\n"));
    }
    script.push_str(&format!(
        "exec '{}' \"$@\"\n",
        repo().join("tests/fake-gimbal-install").display()
    ));
    let path = dir.join("backend");
    std::fs::write(&path, script).unwrap();
    std::process::Command::new("chmod")
        .arg("+x")
        .arg(&path)
        .status()
        .unwrap();
    Backend {
        program: path.to_string_lossy().into(),
        pkexec: false,
        set_live_layout: false,
        fake_wifi: None,
    }
}

fn settle(what: &str, mut done: impl FnMut() -> bool) {
    let ctx = glib::MainContext::default();
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timed out waiting for {what}"
        );
        ctx.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn window(backend: Backend) -> Rc<Ui> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let app = adw::Application::builder()
        .application_id(format!(
            "io.github.kcanady21.GimbalInstaller.Test.Run{unique}"
        ))
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let ui = ui::build(&app, backend);
    ui.window.present();
    settle("the computer check", || {
        ui.model.borrow().probe.is_some() || ui.model.borrow().probe_error.is_some()
    });
    ui
}

fn page(ui: &Ui) -> String {
    ui.stack.visible_child_name().unwrap().to_string()
}

fn next(ui: &Ui) {
    assert!(
        ui.next.is_sensitive(),
        "Continue is blocked on {}: {}",
        page(ui),
        ui.problem.label()
    );
    ui.next.emit_clicked();
}

/// Welcome → Summary with a valid set of answers.
fn fill_to_summary(ui: &Rc<Ui>, password: &str) {
    ui.install_button.emit_clicked();
    assert_eq!(page(ui), "keyboard");
    next(ui);
    assert_eq!(page(ui), "disk", "online: the Internet page is skipped");
    next(ui);
    assert_eq!(page(ui), "account");
    ui.full_name.set_text("Ada Lovelace");
    ui.password.set_text(password);
    ui.password_again.set_text(password);
    next(ui);
    assert_eq!(page(ui), "region");
    next(ui);
    assert_eq!(page(ui), "summary");
}

fn erase_and_install(ui: &Rc<Ui>) {
    ui.erase_button.emit_clicked();
    assert_eq!(page(ui), "summary", "the first click only arms the button");
    assert_eq!(
        ui.erase_button.label().unwrap(),
        "Click again to erase the disk and install"
    );
    ui.erase_button.emit_clicked();
    assert_eq!(page(ui), "installing");
}

#[gtk::test]
fn a_full_install_sends_the_right_answers_and_secrets() {
    let dir = scratch("full");
    let record = dir.join("rec");
    let ui = window(fake(&dir, &[("FAKE_RECORD", &record.to_string_lossy())]));
    fill_to_summary(&ui, "a \"b\" c:d\\e");

    // The only usable disk was picked, and the names followed the full name.
    assert_eq!(ui.username.text(), "ada");
    assert_eq!(ui.hostname.text(), "ada-laptop");
    assert!(
        ui.erase_card
            .label()
            .contains("Samsung SSD 990 PRO 1TB (nvme0n1, 1 TB)")
    );
    assert!(ui.erase_card.label().contains("including Windows"));

    erase_and_install(&ui);
    settle("the done page", || page(&ui) == "done");
    assert_eq!(ui.model.borrow().state.outcome, Outcome::Succeeded);
    assert_eq!(ui.done_status.title(), "Gimbal OS is installed");
    assert!(ui.restart.is_visible());
    assert_eq!(ui.progress.fraction(), 1.0);

    let answers: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(record.with_extension("answers")).unwrap())
            .unwrap();
    assert_eq!(
        answers["disk"],
        "/dev/disk/by-id/nvme-Samsung_SSD_990_PRO_1TB_S6Z1NJ0W123456"
    );
    assert_eq!(answers["user"], "ada");
    assert_eq!(answers["full_name"], "Ada Lovelace");
    assert_eq!(answers["profile"], "laptop");
    assert_eq!(answers["encrypt"], false);
    assert_eq!(answers["keyboard"]["layout"], "us");
    assert_eq!(answers["locale"], "en_US.UTF-8");
    let confirm = std::fs::read_to_string(record.with_extension("confirm")).unwrap();
    assert_eq!(
        confirm.trim(),
        "/dev/disk/by-id/nvme-Samsung_SSD_990_PRO_1TB_S6Z1NJ0W123456"
    );
    let secrets: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(record.with_extension("secrets"))
            .unwrap()
            .trim(),
    )
    .unwrap();
    assert_eq!(secrets["password"], "a \"b\" c:d\\e");
    assert!(secrets.get("passphrase").is_none());
    // The secrets never reach the answers file.
    assert!(
        !std::fs::read_to_string(record.with_extension("answers"))
            .unwrap()
            .contains("c:d")
    );
}

#[gtk::test]
fn encryption_needs_matching_passphrases_or_the_account_password() {
    let dir = scratch("encrypt");
    let record = dir.join("rec");
    let ui = window(fake(&dir, &[("FAKE_RECORD", &record.to_string_lossy())]));
    ui.install_button.emit_clicked();
    next(&ui);
    assert_eq!(page(&ui), "disk");
    assert!(!ui.encrypt.is_active(), "D4: encryption is off by default");
    assert!(ui.encrypt.subtitle().unwrap().contains("two passwords"));
    ui.encrypt.set_active(true);
    assert!(ui.passphrase.is_visible());
    assert!(!ui.next.is_sensitive());
    ui.passphrase.set_text("correct horse battery");
    ui.passphrase_again.set_text("correct horse batterY");
    assert_eq!(ui.problem.label(), "The disk passphrases don't match.");
    ui.passphrase_again.set_text("correct horse battery");
    assert!(ui.next.is_sensitive());
    assert_eq!(ui.strength.label(), "Strong.");
    // Using the account password hides the passphrase rows.
    ui.reuse_password.set_active(true);
    assert!(!ui.passphrase.is_visible());
    next(&ui);
    ui.full_name.set_text("Bea");
    ui.password.set_text("pw");
    ui.password_again.set_text("pw");
    next(&ui);
    next(&ui);
    erase_and_install(&ui);
    settle("the done page", || page(&ui) == "done");
    let secrets: serde_json::Value = serde_json::from_str(
        std::fs::read_to_string(record.with_extension("secrets"))
            .unwrap()
            .trim(),
    )
    .unwrap();
    assert_eq!(secrets["passphrase"], "pw");
}

#[gtk::test]
fn the_account_page_checks_names_and_passwords() {
    let dir = scratch("account");
    let ui = window(fake(&dir, &[]));
    ui.install_button.emit_clicked();
    next(&ui);
    next(&ui);
    assert_eq!(page(&ui), "account");
    assert_eq!(ui.problem.label(), "Enter a user name.");
    ui.full_name.set_text("Zoë Ångström");
    assert_eq!(ui.username.text(), "zoe");
    ui.password.set_text("x");
    ui.password_again.set_text("y");
    assert_eq!(ui.problem.label(), "The passwords don't match.");
    ui.password_again.set_text("x");
    assert!(ui.next.is_sensitive());
    ui.full_name.set_text("a:b");
    assert_eq!(ui.problem.label(), "The full name can't contain a colon.");
}

#[gtk::test]
fn unusable_disks_are_shown_with_their_reason() {
    let dir = scratch("disks");
    let ui = window(fake(&dir, &[]));
    ui.install_button.emit_clicked();
    next(&ui);
    assert_eq!(page(&ui), "disk");
    let mut rows = Vec::new();
    let mut child = ui.disks.first_child();
    while let Some(row) = child {
        let r = row.clone().downcast::<adw::ActionRow>().unwrap();
        rows.push((
            r.title().to_string(),
            r.subtitle().unwrap_or_default().to_string(),
            r.is_sensitive(),
        ));
        child = row.next_sibling();
    }
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0].1,
        "This is the USB stick Gimbal OS is running from."
    );
    assert!(!rows[0].2);
    assert_eq!(
        rows[1],
        (
            "Samsung SSD 990 PRO 1TB (nvme0n1, 1 TB)".into(),
            "Now: Windows".into(),
            true
        )
    );
    assert!(!rows[2].2);
    assert_eq!(ui.disk_checks.borrow().len(), 1);
    assert!(
        ui.disk_checks.borrow()[0].is_active(),
        "the only usable disk is chosen"
    );
    // Toggling the chosen disk off (Space on a focused box) keeps it chosen.
    ui.disk_checks.borrow()[0].set_active(false);
    assert!(ui.disk_checks.borrow()[0].is_active());
    assert!(ui.next.is_sensitive());
}

#[gtk::test]
fn offline_shows_the_internet_page() {
    let dir = scratch("offline");
    let probe = std::fs::read_to_string(repo().join("crates/gi-core/tests/fixtures/probe.json"))
        .unwrap()
        .replace("\"cache_nixos_org\": true", "\"cache_nixos_org\": false");
    let probe_path = dir.join("probe.json");
    std::fs::write(&probe_path, probe).unwrap();
    let ui = window(fake(&dir, &[("FAKE_PROBE", &probe_path.to_string_lossy())]));
    ui.install_button.emit_clicked();
    next(&ui);
    assert_eq!(page(&ui), "network");
    assert!(!ui.next.is_sensitive());
    assert_eq!(ui.problem.label(), "Connect to the internet first.");
}

/// Offline, with these fake Wi-Fi networks (gi-ui `wifi.rs`), on the
/// Internet page.
fn offline_with_wifi(name: &str, networks: &str) -> (Rc<Ui>, PathBuf) {
    let dir = scratch(name);
    let probe = std::fs::read_to_string(repo().join("crates/gi-core/tests/fixtures/probe.json"))
        .unwrap()
        .replace("\"cache_nixos_org\": true", "\"cache_nixos_org\": false");
    let probe_path = dir.join("probe.json");
    std::fs::write(&probe_path, probe).unwrap();
    let wifi_path = dir.join("wifi");
    std::fs::write(&wifi_path, networks).unwrap();
    let mut backend = fake(&dir, &[("FAKE_PROBE", &probe_path.to_string_lossy())]);
    backend.fake_wifi = Some(wifi_path.to_string_lossy().into());
    let ui = window(backend);
    ui.install_button.emit_clicked();
    next(&ui);
    assert_eq!(page(&ui), "network");
    settle("the Wi-Fi list", || !ui.model.borrow().scanning);
    (ui, wifi_path)
}

fn wifi_rows(ui: &Ui) -> Vec<adw::ActionRow> {
    let mut rows = Vec::new();
    let mut child = ui.wifi_list.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        rows.push(c.downcast::<adw::ActionRow>().unwrap());
    }
    rows
}

#[gtk::test]
fn the_internet_page_lists_wifi_networks_strongest_first() {
    let (ui, _) = offline_with_wifi(
        "wifi-list",
        "Neighbour|20|psk|0\nHome|80|psk|0\nCafe|60|open|0\nWork|90|enterprise|0\n",
    );
    assert!(ui.wifi_list.is_visible());
    let rows = wifi_rows(&ui);
    let names: Vec<String> = rows.iter().map(|r| r.title().to_string()).collect();
    assert_eq!(names, ["Work", "Home", "Cafe", "Neighbour"]);
    assert_eq!(rows[1].subtitle().unwrap(), "Needs a password");
    assert!(
        !rows[0].is_activatable(),
        "enterprise Wi-Fi goes through the top bar"
    );
    assert_eq!(ui.wifi_note.label(), "Choose a network.");
}

#[gtk::test]
fn joining_an_open_network_checks_the_internet_again() {
    let (ui, _) = offline_with_wifi("wifi-open", "Cafe|60|open|0\n");
    wifi_rows(&ui)[0].emit_by_name::<()>("activated", &[]);
    assert_eq!(ui.wifi_note.label(), "Connecting to “Cafe”…");
    // The fake probe stays offline, so the page says the Wi-Fi is up but the
    // internet isn't yet.
    settle("the probe after connecting", || {
        ui.wifi_note.label().contains("isn't reachable yet")
    });
    assert_eq!(page(&ui), "network");
}

#[gtk::test]
fn a_wrong_wifi_password_says_so_and_the_right_one_connects() {
    let (ui, _) = offline_with_wifi("wifi-psk", "Home|80|psk|0\n");
    let password_dialog = |ui: &Ui| {
        let dialog = ui
            .wifi_dialog
            .borrow()
            .clone()
            .expect("the password dialog");
        let entry = dialog
            .extra_child()
            .unwrap()
            .downcast::<gtk::ListBox>()
            .unwrap()
            .row_at_index(0)
            .unwrap()
            .downcast::<adw::PasswordEntryRow>()
            .unwrap();
        (dialog, entry)
    };

    wifi_rows(&ui)[0].emit_by_name::<()>("activated", &[]);
    let (dialog, entry) = password_dialog(&ui);
    assert_eq!(dialog.heading().unwrap(), "Connect to “Home”");
    entry.set_text("short");
    assert!(!dialog.is_response_enabled("connect"), "under 8 characters");
    entry.set_text("wrong password");
    assert!(dialog.is_response_enabled("connect"));
    dialog.emit_by_name::<()>("response", &[&"connect"]);
    assert_eq!(entry.text(), "", "the password isn't kept in the dialog");
    settle("the wrong password", || {
        ui.wifi_note.label().contains("Check the password")
    });
    settle("the list refresh after it", || !ui.model.borrow().scanning);
    assert!(
        ui.wifi_note.label().contains("Check the password"),
        "the refresh keeps the error: {}",
        ui.wifi_note.label()
    );

    wifi_rows(&ui)[0].emit_by_name::<()>("activated", &[]);
    let (dialog, entry) = password_dialog(&ui);
    entry.set_text(crate::wifi::FAKE_PASSWORD);
    dialog.emit_by_name::<()>("response", &[&"connect"]);
    settle("the right password", || {
        ui.wifi_note.label().contains("Connected to “Home”")
    });
}

#[gtk::test]
fn wifi_that_is_off_can_be_turned_on() {
    let (ui, _) = offline_with_wifi("wifi-off", "radio-off\n");
    assert_eq!(ui.wifi_note.label(), "Wi-Fi is off.");
    assert!(ui.wifi_on.is_visible() && !ui.wifi_list.is_visible());
    ui.wifi_on.emit_clicked();
    settle("Wi-Fi turned on", || ui.wifi_list.is_visible());
    assert_eq!(wifi_rows(&ui)[0].title(), "Cafe");
    assert!(!ui.wifi_on.is_visible());
}

#[gtk::test]
fn no_wifi_card_points_at_the_cable() {
    let (ui, _) = offline_with_wifi("wifi-none", "no-device\n");
    assert!(ui.wifi_note.label().contains("no Wi-Fi"));
    assert!(!ui.rescan.is_visible() && ui.recheck.is_visible());
}

#[gtk::test]
fn a_failure_shows_the_message_and_offers_the_log() {
    let dir = scratch("fail");
    let ui = window(fake(&dir, &[("FAKE_RESULT", "fail")]));
    fill_to_summary(&ui, "pw");
    erase_and_install(&ui);
    settle("the failed page", || page(&ui) == "done");
    assert_eq!(ui.done_status.title(), "The install didn't finish");
    assert!(
        ui.done_status
            .description()
            .unwrap()
            .contains("needs the internet")
    );
    assert!(ui.save_log.is_visible());
    assert!(ui.try_again.is_visible());
    assert!(!ui.restart.is_visible());
    ui.try_again.emit_clicked();
    assert_eq!(page(&ui), "summary");
}

#[gtk::test]
fn cancel_sends_the_cancel_line() {
    let dir = scratch("cancel");
    let ui = window(fake(&dir, &[("FAKE_DELAY", "0.3")]));
    fill_to_summary(&ui, "pw");
    erase_and_install(&ui);
    settle("the first step", || {
        ui.model.borrow().state.step != "Starting"
    });
    ui.model.borrow().install.as_ref().unwrap().cancel();
    settle("the cancelled page", || page(&ui) == "done");
    assert_eq!(ui.done_status.title(), "The install was cancelled");
}

#[gtk::test]
fn the_installing_page_shows_steps_progress_and_the_app_building() {
    let dir = scratch("progress");
    let ui = window(fake(&dir, &[("FAKE_DELAY", "0.05")]));
    fill_to_summary(&ui, "pw");
    erase_and_install(&ui);
    let mut saw_detail = false;
    let mut saw_step = false;
    let mut last = 0.0;
    settle("the done page", || {
        let f = ui.progress.fraction();
        assert!(f >= last, "the bar went backwards");
        last = f;
        saw_detail |= ui.detail.label() == "Building Gimbal Text";
        saw_step |= ui.step.label() == "Downloading Gimbal OS";
        page(&ui) == "done"
    });
    assert!(saw_detail && saw_step);
    let b = ui.log.buffer();
    assert!(
        b.text(&b.start_iter(), &b.end_iter(), false)
            .contains("mkfs.fat")
    );
}

#[gtk::test]
fn searches_match_anywhere_so_workman_is_found() {
    let dir = scratch("search");
    let ui = window(fake(&dir, &[]));
    for row in [&ui.keyboard, &ui.timezone, &ui.locale] {
        assert!(row.enables_search());
        assert_eq!(
            row.search_match_mode(),
            gtk::StringFilterMatchMode::Substring
        );
    }
    // The real list (this host's evdev.lst) has Workman, and US QWERTY
    // stays the default after sorting.
    let m = ui.model.borrow();
    if m.keyboards.len() > 1 {
        assert!(m.keyboards.iter().any(|l| l.variant == "workman"));
        let chosen = &m.keyboards[ui.keyboard.selected() as usize];
        assert_eq!(
            (chosen.layout.as_str(), chosen.variant.as_str()),
            ("us", "")
        );
    }
}
