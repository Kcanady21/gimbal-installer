// SPDX-License-Identifier: GPL-3.0-or-later
//! Gimbal Installer: the graphical front end of `gimbal-install` (gimbal-nix
//! handoff 11). It asks the questions, then runs the script and shows its
//! progress. All disk work happens in the script.

mod runner;
mod ui;
mod wifi;

use adw::prelude::*;
use gi_core::backend::Backend;

pub const APP_ID: &str = "io.github.kcanady21.GimbalInstaller";

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        let ui = ui::build(app, Backend::from_env());
        ui.window.present();
    });
    app.run()
}

#[cfg(test)]
mod tests;
