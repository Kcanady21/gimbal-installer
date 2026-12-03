// SPDX-License-Identifier: GPL-3.0-or-later
//! Wi-Fi through NetworkManager's D-Bus API (system bus), for the Internet
//! page. The live user is in the `networkmanager` group, so NetworkManager's
//! polkit rules let it scan and connect without a password.
//!
//! The Wi-Fi password goes inside the D-Bus call (AddAndActivateConnection's
//! settings), never on a command line. `nmcli --ask` was tried first and
//! re-prompts on the terminal after a wrong password, which a GUI app has
//! none of (Dec 2, live VM).
//!
//! D-Bus API: NetworkManager's introspection XML
//! (org.freedesktop.NetworkManager{,.Device,.Device.Wireless,.AccessPoint,
//! .Connection.Active,.Settings.Connection}).
//!
//! The tests use a fake instead (`Source::Fake`): a text file, one network
//! per line, `name|strength|open/psk/sae/owe/wep/enterprise|connected`, or
//! the single line `radio-off` or `no-device`. The fake accepts the password
//! `correct horse`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gi_core::wifi::{self, AccessPoint, Network, Security};
use gtk::prelude::*;
use gtk::{gio, glib};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const SETTINGS_CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// NM_DEVICE_TYPE_WIFI.
const DEVICE_TYPE_WIFI: u32 = 2;
/// NM_ACTIVE_CONNECTION_STATE_*.
const ACTIVATED: u32 = 2;
const DEACTIVATING: u32 = 3;
const DEACTIVATED: u32 = 4;
/// NM_DEVICE_STATE_IP_CONFIG: past authentication, so the password was
/// right; the device is waiting for an address.
const DEVICE_IP_CONFIG: u32 = 70;
/// How long a connection may take before the page gives up on it.
/// NetworkManager's own DHCP timeout is 45 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);

/// The password the fake accepts.
pub const FAKE_PASSWORD: &str = "correct horse";

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    NetworkManager,
    Fake(PathBuf),
    /// The tests' fake installer backend without a Wi-Fi fixture: no Wi-Fi,
    /// and never the real NetworkManager.
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scan {
    pub networks: Vec<Network>,
    /// Wi-Fi is switched off (NetworkManager's WirelessEnabled).
    pub radio_off: bool,
    /// No Wi-Fi card at all.
    pub no_device: bool,
}

fn msg(e: glib::Error) -> String {
    e.message().to_string()
}

async fn bus() -> Result<gio::DBusConnection, String> {
    gio::bus_get_future(gio::BusType::System).await.map_err(msg)
}

async fn call(
    bus: &gio::DBusConnection,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<glib::Variant>,
    reply: &str,
) -> Result<glib::Variant, String> {
    let reply = glib::VariantTy::new(reply).map_err(|e| e.to_string())?;
    bus.call_future(
        Some(NM),
        path,
        interface,
        method,
        args.as_ref(),
        Some(reply),
        gio::DBusCallFlags::NONE,
        30_000,
    )
    .await
    .map_err(msg)
}

async fn get(
    bus: &gio::DBusConnection,
    path: &str,
    interface: &str,
    property: &str,
) -> Result<glib::Variant, String> {
    let reply = call(
        bus,
        path,
        PROPERTIES,
        "Get",
        Some((interface, property).to_variant()),
        "(v)",
    )
    .await?;
    reply
        .child_value(0)
        .as_variant()
        .ok_or_else(|| "NetworkManager sent an unexpected reply".to_string())
}

fn paths(v: &glib::Variant) -> Vec<String> {
    v.iter()
        .filter_map(|c| c.str().map(str::to_owned))
        .collect()
}

async fn wifi_device(bus: &gio::DBusConnection) -> Result<Option<String>, String> {
    let devices = call(bus, NM_PATH, NM, "GetDevices", None, "(ao)").await?;
    for dev in paths(&devices.child_value(0)) {
        if get(bus, &dev, DEVICE, "DeviceType").await?.get::<u32>() == Some(DEVICE_TYPE_WIFI) {
            return Ok(Some(dev));
        }
    }
    Ok(None)
}

async fn access_point(bus: &gio::DBusConnection, path: &str) -> Result<AccessPoint, String> {
    let all = call(
        bus,
        path,
        PROPERTIES,
        "GetAll",
        Some((AP,).to_variant()),
        "(a{sv})",
    )
    .await?;
    let dict = glib::VariantDict::new(Some(&all.child_value(0)));
    let u = |key: &str| dict.lookup::<u32>(key).ok().flatten().unwrap_or(0);
    Ok(AccessPoint {
        path: path.to_string(),
        ssid: dict
            .lookup::<Vec<u8>>("Ssid")
            .ok()
            .flatten()
            .unwrap_or_default(),
        strength: dict.lookup::<u8>("Strength").ok().flatten().unwrap_or(0),
        flags: u("Flags"),
        wpa_flags: u("WpaFlags"),
        rsn_flags: u("RsnFlags"),
    })
}

/// The networks in range. With `rescan`, asks the card to look again first
/// and waits a few seconds for the results.
pub async fn scan(source: &Source, rescan: bool) -> Result<Scan, String> {
    match source {
        Source::Nothing => Ok(Scan {
            no_device: true,
            ..Scan::default()
        }),
        Source::Fake(path) => Ok(fake_scan(
            &std::fs::read_to_string(path).unwrap_or_default(),
        )),
        Source::NetworkManager => {
            let bus = bus().await?;
            if get(&bus, NM_PATH, NM, "WirelessEnabled")
                .await?
                .get::<bool>()
                == Some(false)
            {
                return Ok(Scan {
                    radio_off: true,
                    ..Scan::default()
                });
            }
            let Some(dev) = wifi_device(&bus).await? else {
                return Ok(Scan {
                    no_device: true,
                    ..Scan::default()
                });
            };
            if rescan {
                // Refused when the card scanned a moment ago; the list it has
                // is fresh enough then.
                let _ = call(
                    &bus,
                    &dev,
                    WIRELESS,
                    "RequestScan",
                    Some((HashMap::<String, glib::Variant>::new(),).to_variant()),
                    "()",
                )
                .await;
                glib::timeout_future(Duration::from_secs(4)).await;
            }
            let mut aps = Vec::new();
            for ap in paths(&get(&bus, &dev, WIRELESS, "AccessPoints").await?) {
                // An access point can vanish between the list and the read.
                if let Ok(ap) = access_point(&bus, &ap).await {
                    aps.push(ap);
                }
            }
            let active = get(&bus, &dev, WIRELESS, "ActiveAccessPoint")
                .await
                .ok()
                .and_then(|v| v.str().map(str::to_owned))
                .filter(|p| p != "/");
            Ok(Scan {
                networks: wifi::networks(&aps, active.as_deref()),
                ..Scan::default()
            })
        }
    }
}

fn object_path(path: &str) -> Result<glib::Variant, String> {
    glib::variant::ObjectPath::try_from(path.to_string())
        .map(|p| p.to_variant())
        .map_err(|_| format!("not a D-Bus object path: {path}"))
}

/// Joins `network`. A failed attempt leaves no saved connection behind, so
/// the next try with another password starts clean.
pub async fn connect(source: &Source, network: &Network, password: &str) -> Result<(), String> {
    let failed = || {
        if network.security.needs_password() {
            format!(
                "Couldn't connect to “{}”. Check the password and try again.",
                network.name
            )
        } else {
            format!("Couldn't connect to “{}”.", network.name)
        }
    };
    match source {
        Source::Nothing => Err(failed()),
        Source::Fake(_) => {
            glib::timeout_future(Duration::from_millis(50)).await;
            if !network.security.needs_password() || password == FAKE_PASSWORD {
                Ok(())
            } else {
                Err(failed())
            }
        }
        Source::NetworkManager => {
            let bus = bus().await?;
            let Some(dev) = wifi_device(&bus).await? else {
                return Err(failed());
            };
            let mut settings: HashMap<String, HashMap<String, glib::Variant>> = HashMap::new();
            if let Some(key_mgmt) = network.security.key_mgmt() {
                let mut security = HashMap::new();
                security.insert("key-mgmt".to_string(), key_mgmt.to_variant());
                if network.security.needs_password() {
                    security.insert("psk".to_string(), password.to_variant());
                }
                settings.insert("802-11-wireless-security".to_string(), security);
            }
            let args = glib::Variant::tuple_from_iter([
                settings.to_variant(),
                object_path(&dev)?,
                object_path(&network.ap_path)?,
            ]);
            let reply = call(
                &bus,
                NM_PATH,
                NM,
                "AddAndActivateConnection",
                Some(args),
                "(oo)",
            )
            .await
            .map_err(|_| failed())?;
            let saved = reply.child_value(0).str().unwrap_or("/").to_string();
            let active = reply.child_value(1).str().unwrap_or("/").to_string();
            let start = std::time::Instant::now();
            // The furthest the card got: once it is getting an address, the
            // password was right and a failure is the network's.
            let mut furthest = 0;
            let outcome = loop {
                glib::timeout_future(Duration::from_millis(500)).await;
                if let Ok(Some(state)) = get(&bus, &dev, DEVICE, "State")
                    .await
                    .map(|v| v.get::<u32>())
                {
                    furthest = furthest.max(state);
                }
                let failure = || {
                    if furthest >= DEVICE_IP_CONFIG {
                        format!(
                            "“{}” took the password but didn't give this computer an address. Try again, or choose another network.",
                            network.name
                        )
                    } else {
                        failed()
                    }
                };
                match get(&bus, &active, ACTIVE, "State")
                    .await
                    .map(|v| v.get::<u32>())
                {
                    Ok(Some(ACTIVATED)) => break Ok(()),
                    Ok(Some(DEACTIVATING | DEACTIVATED)) | Err(_) => break Err(failure()),
                    _ if start.elapsed() > CONNECT_TIMEOUT => break Err(failure()),
                    _ => {}
                }
            };
            if outcome.is_err() && saved != "/" {
                let _ = call(&bus, &saved, SETTINGS_CONNECTION, "Delete", None, "()").await;
            }
            outcome
        }
    }
}

/// Switches Wi-Fi on (NetworkManager's WirelessEnabled).
pub async fn turn_on(source: &Source) -> Result<(), String> {
    match source {
        Source::NetworkManager => {
            let bus = bus().await?;
            call(
                &bus,
                NM_PATH,
                PROPERTIES,
                "Set",
                Some((NM, "WirelessEnabled", true.to_variant()).to_variant()),
                "()",
            )
            .await
            .map(|_| ())
        }
        Source::Fake(path) => {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            if text.trim() == "radio-off" {
                let _ = std::fs::write(path, "Cafe|70|open|0\n");
            }
            Ok(())
        }
        Source::Nothing => Ok(()),
    }
}

/// The fake's list (see the module comment).
pub fn fake_scan(text: &str) -> Scan {
    match text.trim() {
        "radio-off" => {
            return Scan {
                radio_off: true,
                ..Scan::default()
            };
        }
        "no-device" => {
            return Scan {
                no_device: true,
                ..Scan::default()
            };
        }
        _ => {}
    }
    let mut networks = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let f: Vec<&str> = line.split('|').collect();
        if f.len() != 4 {
            continue;
        }
        let security = match f[2] {
            "open" => Security::Open,
            "owe" => Security::Owe,
            "psk" => Security::Psk,
            "sae" => Security::Sae,
            "wep" => Security::Wep,
            _ => Security::Enterprise,
        };
        networks.push(Network {
            name: f[0].to_string(),
            strength: f[1].parse().unwrap_or(0),
            security,
            ap_path: format!("/fake/ap/{i}"),
            connected: f[3] == "1",
        });
    }
    wifi::sort(&mut networks);
    Scan {
        networks,
        ..Scan::default()
    }
}
