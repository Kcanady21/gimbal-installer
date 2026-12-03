// SPDX-License-Identifier: GPL-3.0-or-later
//! The installer window: nine pages in a stack, with Back and Continue.
//!
//! Welcome → Keyboard → Network (only when offline) → Disk → About you →
//! Region → Summary → Installing → Done or Failed.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gi_core::answers::{self, Answers, Keyboard, Secrets};
use gi_core::backend::Backend;
use gi_core::events::{InstallState, Outcome};
use gi_core::lists::{self, Layout};
use gi_core::probe::{Disk, Probe};
use gi_core::strength;
use gi_core::summary;
use gtk::{gio, glib};

use crate::runner::{self, Install};

pub const PAGES: [&str; 9] = [
    "welcome",
    "keyboard",
    "network",
    "disk",
    "account",
    "region",
    "summary",
    "installing",
    "done",
];

pub struct Model {
    pub backend: Backend,
    pub probe: Option<Probe>,
    pub probe_error: Option<String>,
    pub keyboards: Vec<Layout>,
    pub timezones: Vec<String>,
    pub locales: Vec<String>,
    pub disk_choices: Vec<Disk>,
    pub install: Option<Install>,
    pub state: InstallState,
    pub username_edited: bool,
    pub hostname_edited: bool,
    /// The first click on "Erase disk and install" arms the second.
    pub armed: bool,
}

/// Every widget the pages read or change. Tests reach in through this.
pub struct Ui {
    pub window: adw::ApplicationWindow,
    pub stack: gtk::Stack,
    pub back: gtk::Button,
    pub next: gtk::Button,
    pub problem: gtk::Label,
    pub try_button: gtk::Button,
    pub install_button: gtk::Button,
    pub keyboard: adw::ComboRow,
    pub network_status: adw::StatusPage,
    pub recheck: gtk::Button,
    pub disks: gtk::ListBox,
    pub disk_checks: RefCell<Vec<gtk::CheckButton>>,
    pub disk_note: gtk::Label,
    pub profile: adw::ComboRow,
    pub encrypt: adw::SwitchRow,
    pub reuse_password: adw::SwitchRow,
    pub passphrase: adw::PasswordEntryRow,
    pub passphrase_again: adw::PasswordEntryRow,
    pub strength: gtk::Label,
    pub snapshots: adw::SwitchRow,
    pub full_name: adw::EntryRow,
    pub username: adw::EntryRow,
    pub password: adw::PasswordEntryRow,
    pub password_again: adw::PasswordEntryRow,
    pub hostname: adw::EntryRow,
    pub timezone: adw::ComboRow,
    pub locale: adw::ComboRow,
    pub summary: gtk::ListBox,
    pub erase_card: gtk::Label,
    pub erase_button: gtk::Button,
    pub step: gtk::Label,
    pub progress: gtk::ProgressBar,
    pub detail: gtk::Label,
    pub log: gtk::TextView,
    pub cancel: gtk::Button,
    pub done_status: adw::StatusPage,
    pub restart: gtk::Button,
    pub save_log: gtk::Button,
    pub try_again: gtk::Button,
    pub model: RefCell<Model>,
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .build();
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn page_box(title: &str, intro: &str) -> (gtk::Box, gtk::Box) {
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scroller = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let clamp = adw::Clamp::builder().maximum_size(640).build();
    let inner = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build();
    inner.append(&label(title, &["title-1"]));
    if !intro.is_empty() {
        inner.append(&label(intro, &["dim-label"]));
    }
    clamp.set_child(Some(&inner));
    scroller.set_child(Some(&clamp));
    outer.append(&scroller);
    (outer, inner)
}

fn group(title: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(title).build()
}

fn string_list(items: impl IntoIterator<Item = String>) -> gtk::StringList {
    let list = gtk::StringList::new(&[]);
    for i in items {
        list.append(&i);
    }
    list
}

fn searchable(row: &adw::ComboRow) {
    row.set_enable_search(true);
    // Match anywhere: "Workman" finds "English (Workman)", "London" finds
    // "Europe/London". The default matches only from the start.
    row.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    row.set_expression(Some(gtk::PropertyExpression::new(
        gtk::StringObject::static_type(),
        None::<gtk::Expression>,
        "string",
    )));
}

pub fn build(app: &adw::Application, backend: Backend) -> Rc<Ui> {
    let keyboards = lists::parse_keyboards(&lists::read(lists::evdev_lst_path().as_deref()));
    let keyboards = if keyboards.is_empty() {
        vec![Layout {
            layout: "us".into(),
            variant: String::new(),
            description: "English (US)".into(),
        }]
    } else {
        keyboards
    };
    let timezones = lists::parse_timezones(&lists::read(lists::zone_tab_path().as_deref()));
    let mut locales = lists::parse_locales(&lists::read(lists::locales_path().as_deref()));
    if locales.is_empty() {
        locales.push("en_US.UTF-8".into());
    }

    // --- Welcome
    let (welcome, w) = page_box("Welcome to Gimbal OS", "");
    w.append(&label(
        "You can try Gimbal OS from this USB stick without changing anything on this computer, or install it now.",
        &[],
    ));
    let try_button = gtk::Button::builder().label("Try Gimbal OS").build();
    let install_button = gtk::Button::builder().label("Install Gimbal OS").build();
    install_button.add_css_class("suggested-action");
    install_button.add_css_class("pill");
    try_button.add_css_class("pill");
    let welcome_buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .margin_top(12)
        .build();
    welcome_buttons.append(&try_button);
    welcome_buttons.append(&install_button);
    w.append(&welcome_buttons);
    w.append(&label(
        "If you try it first, open \"Install Gimbal OS\" from the app launcher when you're ready.",
        &["dim-label", "caption"],
    ));

    // --- Keyboard
    let (keyboard_page, k) = page_box(
        "Keyboard",
        "Choose your keyboard layout. Type in the box below to test it.",
    );
    let kb_group = group("");
    let keyboard = adw::ComboRow::builder().title("Layout").build();
    keyboard.set_model(Some(&string_list(
        keyboards.iter().map(|l| l.description.clone()),
    )));
    searchable(&keyboard);
    let us = keyboards
        .iter()
        .position(|l| l.layout == "us" && l.variant.is_empty())
        .unwrap_or(0);
    keyboard.set_selected(us as u32);
    kb_group.add(&keyboard);
    k.append(&kb_group);
    let keyboard_test = gtk::Entry::builder()
        .placeholder_text("Type here to test the layout")
        .build();
    k.append(&keyboard_test);
    k.append(&label(
        "This layout is used for your password and on the installed system.",
        &["dim-label", "caption"],
    ));

    // --- Network
    let (network_page, n) = page_box("Internet", "");
    let network_status = adw::StatusPage::builder()
        .icon_name("network-wireless-offline-symbolic")
        .title("Connect to the internet")
        .description(
            "Gimbal OS downloads itself while it installs. Join a Wi-Fi network from the network menu in the top bar, or plug in a network cable, then check again.",
        )
        .build();
    let recheck = gtk::Button::builder()
        .label("Check again")
        .halign(gtk::Align::Center)
        .build();
    recheck.add_css_class("pill");
    network_status.set_child(Some(&recheck));
    n.append(&network_status);

    // --- Disk
    let (disk_page, d) = page_box(
        "Where to install",
        "Gimbal OS uses the whole disk you choose.",
    );
    let disks = gtk::ListBox::new();
    disks.add_css_class("boxed-list");
    disks.set_selection_mode(gtk::SelectionMode::None);
    d.append(&disks);
    let disk_note = label("", &["dim-label", "caption"]);
    d.append(&disk_note);
    let options = group("Options");
    let profile = adw::ComboRow::builder()
        .title("This computer is a")
        .subtitle("A laptop can hibernate; a desktop doesn't need to.")
        .build();
    profile.set_model(Some(&gtk::StringList::new(&["Laptop", "Desktop"])));
    options.add(&profile);
    let snapshots = adw::SwitchRow::builder()
        .title("Daily snapshots of your files")
        .subtitle("Get back a deleted file or an earlier version of it. Kept for a month on the same disk.")
        .active(false)
        .build();
    options.add(&snapshots);
    d.append(&options);
    let enc = group("Encryption");
    // D4 (Kyle, 2026-12-02): off by default, recommended in writing, and
    // honest about the second password.
    let encrypt = adw::SwitchRow::builder()
        .title("Encrypt the disk")
        .subtitle(
            "Recommended, especially on a laptop: nobody can read your files if the computer is lost or stolen. You'll type two passwords when the computer starts or wakes from hibernation: the disk's, then your own at the login screen.",
        )
        .active(false)
        .build();
    enc.add(&encrypt);
    let reuse_password = adw::SwitchRow::builder()
        .title("Use my account password for the disk too")
        .subtitle("You still type it twice when the computer starts.")
        .active(false)
        .visible(false)
        .build();
    enc.add(&reuse_password);
    let passphrase = adw::PasswordEntryRow::builder()
        .title("Disk passphrase")
        .visible(false)
        .build();
    let passphrase_again = adw::PasswordEntryRow::builder()
        .title("Disk passphrase again")
        .visible(false)
        .build();
    enc.add(&passphrase);
    enc.add(&passphrase_again);
    d.append(&enc);
    let strength_label = label("", &["caption"]);
    strength_label.set_visible(false);
    d.append(&strength_label);
    d.append(&label(
        "If you forget the disk passphrase, there is no way to get your files back.",
        &["dim-label", "caption"],
    ));

    // --- About you
    let (account_page, a) = page_box("About you", "");
    let you = group("");
    let full_name = adw::EntryRow::builder().title("Your name").build();
    let username = adw::EntryRow::builder().title("User name").build();
    let password = adw::PasswordEntryRow::builder().title("Password").build();
    let password_again = adw::PasswordEntryRow::builder()
        .title("Password again")
        .build();
    you.add(&full_name);
    you.add(&username);
    you.add(&password);
    you.add(&password_again);
    a.append(&you);
    let pc = group("This computer");
    let hostname = adw::EntryRow::builder().title("Computer name").build();
    pc.add(&hostname);
    a.append(&pc);
    a.append(&label(
        "Your password unlocks the login screen and lets you change system settings.",
        &["dim-label", "caption"],
    ));

    // --- Region
    let (region_page, r) = page_box("Region", "");
    let region = group("");
    let timezone = adw::ComboRow::builder().title("Time zone").build();
    timezone.set_model(Some(&string_list(timezones.iter().cloned())));
    searchable(&timezone);
    let locale = adw::ComboRow::builder()
        .title("Language and formats")
        .build();
    locale.set_model(Some(&string_list(
        locales.iter().map(|l| lists::locale_name(l)),
    )));
    searchable(&locale);
    let en_us = locales.iter().position(|l| l == "en_US.UTF-8").unwrap_or(0);
    locale.set_selected(en_us as u32);
    region.add(&timezone);
    region.add(&locale);
    r.append(&region);
    r.append(&label(
        "Formats are dates, times, numbers and currency.",
        &["dim-label", "caption"],
    ));

    // --- Summary
    let (summary_page, s) = page_box(
        "Ready to install",
        "Check your choices. Nothing has changed yet.",
    );
    let summary_list = gtk::ListBox::new();
    summary_list.add_css_class("boxed-list");
    summary_list.set_selection_mode(gtk::SelectionMode::None);
    s.append(&summary_list);
    let erase_card = label("", &["heading", "error"]);
    s.append(&erase_card);
    let erase_button = gtk::Button::builder()
        .label("Erase disk and install")
        .halign(gtk::Align::Center)
        .build();
    erase_button.add_css_class("destructive-action");
    erase_button.add_css_class("pill");
    s.append(&erase_button);

    // --- Installing (D5: words and a bar; the log stays under Details)
    let (installing_page, i) = page_box("Installing Gimbal OS", "");
    let step = label("Starting", &["title-3"]);
    let progress = gtk::ProgressBar::new();
    let detail = label("", &["dim-label"]);
    i.append(&step);
    i.append(&progress);
    i.append(&detail);
    let log = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar)
        .build();
    let log_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(240)
        .child(&log)
        .build();
    let details = gtk::Expander::builder()
        .label("Details")
        .child(&log_scroll)
        .build();
    i.append(&details);
    let cancel = gtk::Button::builder()
        .label("Cancel")
        .halign(gtk::Align::Center)
        .build();
    cancel.add_css_class("pill");
    i.append(&cancel);

    // --- Done or Failed
    let done = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let done_status = adw::StatusPage::builder().vexpand(true).build();
    let done_buttons = gtk::Box::builder()
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    let restart = gtk::Button::builder().label("Restart now").build();
    restart.add_css_class("suggested-action");
    restart.add_css_class("pill");
    let save_log = gtk::Button::builder()
        .label("Save the install log…")
        .build();
    save_log.add_css_class("pill");
    let try_again = gtk::Button::builder().label("Back to the summary").build();
    try_again.add_css_class("pill");
    done_buttons.append(&save_log);
    done_buttons.append(&try_again);
    done_buttons.append(&restart);
    done_status.set_child(Some(&done_buttons));
    done.append(&done_status);

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .build();
    for (name, page) in PAGES.iter().zip([
        &welcome,
        &keyboard_page,
        &network_page,
        &disk_page,
        &account_page,
        &region_page,
        &summary_page,
        &installing_page,
        &done,
    ]) {
        stack.add_named(page, Some(name));
    }

    let back = gtk::Button::builder().label("Back").build();
    let next = gtk::Button::builder().label("Continue").build();
    next.add_css_class("suggested-action");
    let problem = label("", &["dim-label", "caption"]);
    problem.set_hexpand(true);
    problem.set_xalign(1.0);
    let bottom = gtk::ActionBar::new();
    bottom.pack_start(&back);
    bottom.pack_end(&next);
    bottom.pack_end(&problem);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(
        &adw::HeaderBar::builder()
            .title_widget(&adw::WindowTitle::new("Install Gimbal OS", ""))
            .build(),
    );
    toolbar.set_content(Some(&stack));
    toolbar.add_bottom_bar(&bottom);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Install Gimbal OS")
        .default_width(820)
        .default_height(680)
        .content(&toolbar)
        .build();

    let ui = Rc::new(Ui {
        window,
        stack,
        back,
        next,
        problem,
        try_button,
        install_button,
        keyboard,
        network_status,
        recheck,
        disks,
        disk_checks: RefCell::new(Vec::new()),
        disk_note,
        profile,
        encrypt,
        reuse_password,
        passphrase,
        passphrase_again,
        strength: strength_label,
        snapshots,
        full_name,
        username,
        password,
        password_again,
        hostname,
        timezone,
        locale,
        summary: summary_list,
        erase_card,
        erase_button,
        step,
        progress,
        detail,
        log,
        cancel,
        done_status,
        restart,
        save_log,
        try_again,
        model: RefCell::new(Model {
            backend,
            probe: None,
            probe_error: None,
            keyboards,
            timezones,
            locales,
            disk_choices: Vec::new(),
            install: None,
            state: InstallState::default(),
            username_edited: false,
            hostname_edited: false,
            armed: false,
        }),
    });
    connect(&ui);
    show_page(&ui, "welcome");
    start_probe(&ui);
    ui
}

fn connect(ui: &Rc<Ui>) {
    let u = ui.clone();
    ui.try_button.connect_clicked(move |_| u.window.close());
    let u = ui.clone();
    ui.install_button
        .connect_clicked(move |_| show_page(&u, "keyboard"));
    let u = ui.clone();
    ui.back.connect_clicked(move |_| go(&u, -1));
    let u = ui.clone();
    ui.next.connect_clicked(move |_| go(&u, 1));
    let u = ui.clone();
    ui.recheck.connect_clicked(move |_| start_probe(&u));
    let u = ui.clone();
    ui.keyboard
        .connect_selected_notify(move |_| set_live_layout(&u));

    let u = ui.clone();
    ui.full_name.connect_changed(move |row| {
        let edited = u.model.borrow().username_edited;
        if !edited {
            u.username.set_text(&answers::suggest_username(&row.text()));
        }
        refresh(&u);
    });
    let u = ui.clone();
    ui.username.connect_changed(move |row| {
        if row.has_focus() {
            u.model.borrow_mut().username_edited = true;
        }
        let edited = u.model.borrow().hostname_edited;
        if !edited {
            u.hostname
                .set_text(&answers::suggest_hostname(&row.text(), laptop(&u)));
        }
        refresh(&u);
    });
    let u = ui.clone();
    ui.hostname.connect_changed(move |row| {
        if row.has_focus() {
            u.model.borrow_mut().hostname_edited = true;
        }
        refresh(&u);
    });
    for row in [
        &ui.password,
        &ui.password_again,
        &ui.passphrase,
        &ui.passphrase_again,
    ] {
        let u = ui.clone();
        row.connect_changed(move |_| refresh(&u));
    }
    let u = ui.clone();
    ui.encrypt.connect_active_notify(move |_| refresh(&u));
    let u = ui.clone();
    ui.reuse_password
        .connect_active_notify(move |_| refresh(&u));
    let u = ui.clone();
    ui.profile.connect_selected_notify(move |_| {
        let edited = u.model.borrow().hostname_edited;
        if !edited {
            u.hostname
                .set_text(&answers::suggest_hostname(&u.username.text(), laptop(&u)));
        }
        fill_disks(&u);
        refresh(&u);
    });

    let u = ui.clone();
    ui.erase_button.connect_clicked(move |b| {
        let armed = u.model.borrow().armed;
        if armed {
            start_install(&u);
        } else {
            u.model.borrow_mut().armed = true;
            b.set_label("Click again to erase the disk and install");
        }
    });
    let u = ui.clone();
    ui.cancel.connect_clicked(move |_| ask_cancel(&u));
    let u = ui.clone();
    ui.restart.connect_clicked(move |_| {
        let _ = gio::Subprocess::newv(
            &["systemctl".as_ref(), "reboot".as_ref()],
            gio::SubprocessFlags::NONE,
        );
        u.window.close();
    });
    let u = ui.clone();
    ui.save_log.connect_clicked(move |_| save_log(&u));
    let u = ui.clone();
    ui.try_again.connect_clicked(move |_| {
        u.model.borrow_mut().state = InstallState::default();
        show_page(&u, "summary");
    });
}

/// Switch the live session's keyboard to the chosen layout, so the test box
/// and the password use it. Mango re-applies the keymap on `setoption`.
fn set_live_layout(ui: &Ui) {
    let (enabled, layout) = {
        let m = ui.model.borrow();
        (
            m.backend.set_live_layout,
            m.keyboards.get(ui.keyboard.selected() as usize).cloned(),
        )
    };
    let Some(layout) = layout else { return };
    if !enabled {
        return;
    }
    // Keep the choice across Mango's config reloads (see LIVE_KEYBOARD_CONF);
    // setoption below applies it right away.
    if let Err(err) = gi_core::backend::write_live_keyboard_conf(
        &glib::user_config_dir(),
        &layout.layout,
        &layout.variant,
    ) {
        eprintln!("gimbal-installer: couldn't save the live layout: {err}");
    }
    // mmsg needs the Mango instance; the autostarted app may not have it.
    let signature = gi_core::backend::mango_signature();
    glib::spawn_future_local(async move {
        for argv in gi_core::backend::mango_layout_commands(&layout.layout, &layout.variant) {
            let args: Vec<&std::ffi::OsStr> = argv.iter().map(std::ffi::OsStr::new).collect();
            let launcher = gio::SubprocessLauncher::new(
                gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE,
            );
            if let Some(sig) = &signature {
                launcher.setenv("MANGO_INSTANCE_SIGNATURE", sig, true);
            }
            if let Ok(p) = launcher.spawn(&args) {
                let _ = p.wait_future().await;
            }
        }
    });
}

fn laptop(ui: &Ui) -> bool {
    ui.profile.selected() == 0
}

fn current(ui: &Ui) -> String {
    ui.stack
        .visible_child_name()
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn online(ui: &Ui) -> bool {
    ui.model.borrow().probe.as_ref().is_some_and(Probe::online)
}

/// Back or Continue, skipping the Internet page when already online.
fn go(ui: &Rc<Ui>, step: i32) {
    let now = current(ui);
    let Some(mut idx) = PAGES.iter().position(|p| *p == now) else {
        return;
    };
    loop {
        let next = idx as i32 + step;
        if next < 0 || next as usize >= PAGES.len() {
            return;
        }
        idx = next as usize;
        if PAGES[idx] == "network" && online(ui) {
            continue;
        }
        break;
    }
    show_page(ui, PAGES[idx]);
}

pub fn show_page(ui: &Rc<Ui>, name: &str) {
    if name == "summary" {
        fill_summary(ui);
    }
    if name == "disk" {
        fill_disks(ui);
    }
    ui.stack.set_visible_child_name(name);
    refresh(ui);
}

/// The answers the pages hold now.
pub fn answers(ui: &Ui) -> Answers {
    let m = ui.model.borrow();
    let layout = m
        .keyboards
        .get(ui.keyboard.selected() as usize)
        .cloned()
        .unwrap_or(Layout {
            layout: "us".into(),
            variant: String::new(),
            description: String::new(),
        });
    let disk = ui
        .disk_checks
        .borrow()
        .iter()
        .position(|c| c.is_active())
        .and_then(|i| m.disk_choices.get(i))
        .map(|d| d.target().to_string())
        .unwrap_or_default();
    Answers {
        disk,
        profile: if laptop(ui) { "laptop" } else { "desktop" }.into(),
        full_name: ui.full_name.text().to_string(),
        user: ui.username.text().to_string(),
        hostname: ui.hostname.text().to_string(),
        keyboard: Keyboard {
            layout: layout.layout,
            variant: layout.variant,
        },
        timezone: m
            .timezones
            .get(ui.timezone.selected() as usize)
            .cloned()
            .unwrap_or_default(),
        locale: m
            .locales
            .get(ui.locale.selected() as usize)
            .cloned()
            .unwrap_or_default(),
        snapshots: ui.snapshots.is_active(),
        encrypt: ui.encrypt.is_active(),
    }
}

/// What blocks Continue on the current page, in plain words.
pub fn page_problem(ui: &Ui) -> Option<String> {
    let a = answers(ui);
    match current(ui).as_str() {
        "network" => {
            if ui.model.borrow().probe_error.is_some() {
                Some("Check again, or restart from the USB stick.".to_string())
            } else {
                (!online(ui)).then(|| "Connect to the internet first.".to_string())
            }
        }
        "disk" => {
            if ui.model.borrow().probe.is_none() {
                return Some("Checking this computer's disks…".to_string());
            }
            if a.disk.is_empty() {
                return Some("Choose a disk.".to_string());
            }
            if ui.encrypt.is_active() && !ui.reuse_password.is_active() {
                let p = ui.passphrase.text();
                if let Err(e) = answers::check_secret(&p, "disk passphrase") {
                    return Some(e);
                }
                if p != ui.passphrase_again.text() {
                    return Some("The disk passphrases don't match.".to_string());
                }
            }
            None
        }
        "account" => {
            if let Err(e) = answers::check_full_name(&a.full_name) {
                return Some(e);
            }
            if let Err(e) = answers::check_username(&a.user) {
                return Some(e);
            }
            let p = ui.password.text();
            if let Err(e) = answers::check_secret(&p, "password") {
                return Some(e);
            }
            if p != ui.password_again.text() {
                return Some("The passwords don't match.".to_string());
            }
            answers::check_hostname(&a.hostname).err()
        }
        "region" => {
            if a.timezone.is_empty() {
                Some("Choose a time zone.".to_string())
            } else if a.locale.is_empty() {
                Some("Choose a language.".to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Buttons, visibility and hints for the current page.
pub fn refresh(ui: &Ui) {
    let page = current(ui);
    let encrypt = ui.encrypt.is_active();
    ui.reuse_password.set_visible(encrypt);
    let own = encrypt && !ui.reuse_password.is_active();
    ui.passphrase.set_visible(own);
    ui.passphrase_again.set_visible(own);
    ui.strength
        .set_visible(own && !ui.passphrase.text().is_empty());
    ui.strength
        .set_label(strength::hint(strength::strength(&ui.passphrase.text())));

    let flow = !matches!(page.as_str(), "welcome" | "summary" | "installing" | "done");
    ui.next.set_visible(flow);
    ui.back
        .set_visible(!matches!(page.as_str(), "welcome" | "installing" | "done"));
    let problem = page_problem(ui);
    ui.next.set_sensitive(problem.is_none());
    ui.problem.set_label(problem.as_deref().unwrap_or(""));
}

fn start_probe(ui: &Rc<Ui>) {
    let u = ui.clone();
    let backend = ui.model.borrow().backend.clone();
    ui.recheck.set_sensitive(false);
    glib::spawn_future_local(async move {
        let result = runner::probe(&backend).await;
        {
            let mut m = u.model.borrow_mut();
            match result {
                Ok(p) => {
                    m.probe = Some(p);
                    m.probe_error = None;
                }
                Err(e) => m.probe_error = Some(e),
            }
        }
        u.recheck.set_sensitive(true);
        let (suggested, err) = {
            let m = u.model.borrow();
            (
                m.probe.as_ref().map(|p| p.profile.suggested.clone()),
                m.probe_error.clone(),
            )
        };
        if let Some(s) = suggested {
            u.profile.set_selected(if s == "laptop" { 0 } else { 1 });
        }
        if let Some(e) = err {
            u.network_status
                .set_icon_name(Some("dialog-warning-symbolic"));
            u.network_status.set_title("Couldn't check this computer");
            u.network_status
                .set_description(Some(&glib::markup_escape_text(&e)));
        } else {
            u.network_status
                .set_icon_name(Some("network-wireless-offline-symbolic"));
            u.network_status.set_title("Connect to the internet");
        }
        if current(&u) == "network" && online(&u) {
            go(&u, 1);
        }
        fill_disks(&u);
        refresh(&u);
    });
}

fn fill_disks(ui: &Rc<Ui>) {
    while let Some(row) = ui.disks.first_child() {
        ui.disks.remove(&row);
    }
    let previous = answers(ui).disk;
    let laptop = laptop(ui);
    let mut checks: Vec<gtk::CheckButton> = Vec::new();
    let mut choices = Vec::new();
    let probe = ui.model.borrow().probe.clone();
    let Some(probe) = probe else {
        let err = ui.model.borrow().probe_error.clone();
        ui.disk_note
            .set_label(err.as_deref().unwrap_or("Checking this computer's disks…"));
        ui.disks.set_visible(false);
        ui.disk_checks.replace(checks);
        ui.model.borrow_mut().disk_choices = choices;
        return;
    };
    ui.disks.set_visible(true);
    for disk in &probe.disks {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&summary::disk_title(disk)))
            .build();
        let fits = disk.fits(laptop);
        if disk.usable && fits {
            row.set_subtitle(&glib::markup_escape_text(&format!(
                "Now: {}",
                disk.contents()
            )));
            let check = gtk::CheckButton::new();
            if let Some(first) = checks.first() {
                check.set_group(Some(first));
            }
            check.set_active(disk.target() == previous);
            let u = ui.clone();
            check.connect_toggled(move |c| {
                // One disk is always chosen once one has been: a keyboard
                // toggle on the chosen disk must not leave none.
                if !c.is_active() && !u.disk_checks.borrow().iter().any(|o| o.is_active()) {
                    c.set_active(true);
                }
                refresh(&u);
            });
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            checks.push(check);
            choices.push(disk.clone());
        } else {
            let reason = if !disk.usable {
                disk.reason
                    .clone()
                    .unwrap_or_else(|| "This disk can't be used.".into())
            } else {
                format!(
                    "Too small for a {} install.",
                    if laptop { "laptop" } else { "desktop" }
                )
            };
            row.set_subtitle(&glib::markup_escape_text(&reason));
            row.set_sensitive(false);
        }
        ui.disks.append(&row);
    }
    if checks.len() == 1 && previous.is_empty() {
        checks[0].set_active(true);
    }
    ui.disk_note.set_label(if checks.is_empty() {
        "No disk here can hold Gimbal OS. It needs an internal disk of at least 25 GB (more on a laptop, for hibernation)."
    } else {
        ""
    });
    ui.disk_checks.replace(checks);
    ui.model.borrow_mut().disk_choices = choices;
}

fn fill_summary(ui: &Rc<Ui>) {
    while let Some(row) = ui.summary.first_child() {
        ui.summary.remove(&row);
    }
    let a = answers(ui);
    let m = ui.model.borrow();
    let disk = m
        .disk_choices
        .iter()
        .find(|d| d.target() == a.disk)
        .cloned();
    let keyboard = m
        .keyboards
        .get(ui.keyboard.selected() as usize)
        .map(|l| l.description.clone())
        .unwrap_or_default();
    drop(m);
    let you = if a.full_name.is_empty() {
        a.user.clone()
    } else {
        format!("{} ({})", a.full_name, a.user)
    };
    let rows = [
        (
            "Disk",
            disk.as_ref().map(summary::disk_title).unwrap_or_default(),
        ),
        (
            "This computer",
            format!(
                "{}, named {}",
                if laptop(ui) { "Laptop" } else { "Desktop" },
                a.hostname
            ),
        ),
        ("You", you),
        (
            "Encryption",
            if a.encrypt {
                "On: two passwords at start-up".into()
            } else {
                "Off".to_string()
            },
        ),
        (
            "Snapshots",
            if a.snapshots {
                "Daily".into()
            } else {
                "Off".to_string()
            },
        ),
        ("Keyboard", keyboard),
        (
            "Region",
            format!("{}, {}", a.timezone, lists::locale_name(&a.locale)),
        ),
    ];
    for (title, value) in rows {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(glib::markup_escape_text(&value))
            .subtitle_selectable(true)
            .build();
        ui.summary.append(&row);
    }
    ui.erase_card.set_label(
        &disk
            .as_ref()
            .map(summary::erase_warning)
            .unwrap_or_default(),
    );
    ui.model.borrow_mut().armed = false;
    ui.erase_button.set_label("Erase disk and install");
}

fn start_install(ui: &Rc<Ui>) {
    let a = answers(ui);
    let problems = a.problems();
    if let Some(p) = problems.first() {
        ui.erase_card.set_label(p);
        return;
    }
    let password = ui.password.text().to_string();
    let passphrase = a.encrypt.then(|| {
        if ui.reuse_password.is_active() {
            password.clone()
        } else {
            ui.passphrase.text().to_string()
        }
    });
    let secrets = Secrets {
        password,
        passphrase,
    };
    ui.model.borrow_mut().state = InstallState::default();
    ui.log.buffer().set_text("");
    ui.progress.set_fraction(0.0);
    ui.cancel.set_sensitive(true);
    show_page(ui, "installing");

    let backend = ui.model.borrow().backend.clone();
    let u = ui.clone();
    let u2 = ui.clone();
    let started = Install::start(
        &backend,
        &a,
        secrets,
        move |event| {
            u.model.borrow_mut().state.apply(event.clone());
            if let gi_core::events::Event::Log { line }
            | gi_core::events::Event::Notice { message: line } = &event
            {
                let buffer = u.log.buffer();
                let mut end = buffer.end_iter();
                buffer.insert(&mut end, &format!("{line}\n"));
            }
            update_installing(&u);
        },
        move || {
            u2.model.borrow_mut().state.ended_without_done();
            u2.model.borrow_mut().install = None;
            update_installing(&u2);
        },
    );
    match started {
        Ok(install) => ui.model.borrow_mut().install = Some(install),
        Err(e) => {
            ui.model.borrow_mut().state.outcome = Outcome::Failed {
                code: "install-failed".into(),
                message: e,
            };
            update_installing(ui);
        }
    }
}

fn update_installing(ui: &Rc<Ui>) {
    let (step, fraction, detail, outcome) = {
        let m = ui.model.borrow();
        (
            m.state.step.clone(),
            m.state.fraction,
            m.state.detail.clone(),
            m.state.outcome.clone(),
        )
    };
    ui.step.set_label(&step);
    ui.progress.set_fraction(fraction);
    ui.detail.set_label(detail.as_deref().unwrap_or(""));
    match outcome {
        Outcome::Running => {}
        Outcome::Succeeded => {
            ui.done_status.set_icon_name(Some("object-select-symbolic"));
            ui.done_status.set_title("Gimbal OS is installed");
            ui.done_status.set_description(Some(
                "Restart the computer and remove the USB stick when the screen goes dark. You can also keep using this live session.",
            ));
            ui.restart.set_visible(true);
            ui.try_again.set_visible(false);
            ui.save_log.set_visible(true);
            show_page(ui, "done");
        }
        Outcome::Failed { code, message } => {
            let title = if code == "cancelled" {
                "The install was cancelled"
            } else {
                "The install didn't finish"
            };
            ui.done_status
                .set_icon_name(Some("dialog-warning-symbolic"));
            ui.done_status.set_title(title);
            ui.done_status
                .set_description(Some(&glib::markup_escape_text(&message)));
            ui.restart.set_visible(false);
            ui.try_again.set_visible(true);
            ui.save_log.set_visible(true);
            show_page(ui, "done");
        }
    }
}

fn ask_cancel(ui: &Rc<Ui>) {
    let erased = ui.model.borrow().state.erased;
    let body = if erased {
        "The disk has already been erased. If you stop now, this computer can't start Gimbal OS until you install again."
    } else {
        "Nothing on the disk has changed yet."
    };
    let dialog = adw::AlertDialog::new(Some("Stop the install?"), Some(body));
    dialog.add_response("keep", "Keep installing");
    dialog.add_response("stop", "Stop");
    dialog.set_response_appearance("stop", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("keep"));
    let u = ui.clone();
    glib::spawn_future_local(async move {
        if dialog.choose_future(Some(&u.window)).await == "stop" {
            if let Some(install) = u.model.borrow().install.as_ref() {
                install.cancel();
            }
            u.cancel.set_sensitive(false);
            u.step.set_label("Stopping");
        }
    });
}

fn save_log(ui: &Rc<Ui>) {
    let text = {
        let b = ui.log.buffer();
        b.text(&b.start_iter(), &b.end_iter(), false).to_string()
    };
    let dialog = gtk::FileDialog::builder()
        .title("Save the install log")
        .initial_name("gimbal-install.log")
        .build();
    let window = ui.window.clone();
    glib::spawn_future_local(async move {
        if let Ok(file) = dialog.save_future(Some(&window)).await {
            let _ = file.replace_contents(
                text.as_bytes(),
                None,
                false,
                gio::FileCreateFlags::REPLACE_DESTINATION,
                gio::Cancellable::NONE,
            );
        }
    });
}
