// SPDX-License-Identifier: GPL-3.0-or-later
//! Wi-Fi networks for the Internet page: what NetworkManager reports about
//! each access point, turned into one row per network name. The D-Bus calls
//! live in gi-ui (`wifi.rs`); this module is the pure part.
//!
//! The flag values are NetworkManager's `NM80211ApFlags` and
//! `NM80211ApSecurityFlags` (libnm-core-public/nm-dbus-interface.h).

/// `NM_802_11_AP_FLAGS_PRIVACY`: the access point needs some kind of key.
const AP_PRIVACY: u32 = 0x1;
const KEY_MGMT_PSK: u32 = 0x100;
const KEY_MGMT_802_1X: u32 = 0x200;
const KEY_MGMT_SAE: u32 = 0x400;
const KEY_MGMT_OWE: u32 = 0x800;
const KEY_MGMT_OWE_TM: u32 = 0x1000;
const KEY_MGMT_EAP_SUITE_B_192: u32 = 0x2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Security {
    /// No password.
    Open,
    /// Opportunistic Wireless Encryption: no password, still encrypted.
    Owe,
    /// WPA/WPA2 personal (also WPA2/WPA3 mixed networks).
    Psk,
    /// WPA3 personal only.
    Sae,
    /// Old WEP. The installer doesn't offer it.
    Wep,
    /// WPA enterprise (a user name and certificates). The installer doesn't
    /// offer it; the network menu in the top bar does.
    Enterprise,
}

impl Security {
    pub fn from_flags(flags: u32, wpa: u32, rsn: u32) -> Security {
        let both = wpa | rsn;
        if both & (KEY_MGMT_802_1X | KEY_MGMT_EAP_SUITE_B_192) != 0 {
            Security::Enterprise
        } else if both & KEY_MGMT_PSK != 0 {
            Security::Psk
        } else if rsn & KEY_MGMT_SAE != 0 {
            Security::Sae
        } else if rsn & (KEY_MGMT_OWE | KEY_MGMT_OWE_TM) != 0 {
            Security::Owe
        } else if flags & AP_PRIVACY != 0 {
            Security::Wep
        } else {
            Security::Open
        }
    }

    pub fn needs_password(self) -> bool {
        matches!(self, Security::Psk | Security::Sae)
    }

    /// Whether the installer can join it on its own.
    pub fn supported(self) -> bool {
        !matches!(self, Security::Wep | Security::Enterprise)
    }

    /// `802-11-wireless-security.key-mgmt`, or `None` for an open network
    /// (no security section at all).
    pub fn key_mgmt(self) -> Option<&'static str> {
        match self {
            Security::Open => None,
            Security::Owe => Some("owe"),
            Security::Psk => Some("wpa-psk"),
            Security::Sae => Some("sae"),
            Security::Wep => Some("none"),
            Security::Enterprise => Some("wpa-eap"),
        }
    }
}

/// One access point as NetworkManager reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessPoint {
    /// The D-Bus object path, used to connect to this one.
    pub path: String,
    pub ssid: Vec<u8>,
    /// 0–100.
    pub strength: u8,
    pub flags: u32,
    pub wpa_flags: u32,
    pub rsn_flags: u32,
}

/// One row on the Internet page.
#[derive(Debug, Clone, PartialEq)]
pub struct Network {
    pub name: String,
    pub strength: u8,
    pub security: Security,
    /// The strongest access point with this name.
    pub ap_path: String,
    pub connected: bool,
}

/// One network per name: the strongest access point wins, and a name counts
/// as connected when any of its access points is the active one. Hidden
/// networks (no name) are left out. Connected first, then strongest, then
/// by name.
pub fn networks(aps: &[AccessPoint], active_ap: Option<&str>) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for ap in aps {
        let name = String::from_utf8_lossy(&ap.ssid).trim().to_string();
        if name.is_empty() || ap.ssid.iter().all(|b| *b == 0) {
            continue;
        }
        let connected = active_ap == Some(ap.path.as_str());
        let security = Security::from_flags(ap.flags, ap.wpa_flags, ap.rsn_flags);
        match out.iter_mut().find(|n| n.name == name) {
            Some(n) => {
                if ap.strength > n.strength {
                    n.strength = ap.strength;
                    n.ap_path = ap.path.clone();
                    n.security = security;
                }
                n.connected |= connected;
            }
            None => out.push(Network {
                name,
                strength: ap.strength,
                security,
                ap_path: ap.path.clone(),
                connected,
            }),
        }
    }
    sort(&mut out);
    out
}

/// Connected first, then strongest, then by name.
pub fn sort(networks: &mut [Network]) {
    networks.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// The symbolic icon for a signal strength, as GNOME's network menu uses.
pub fn signal_icon(strength: u8) -> &'static str {
    match strength {
        0..=24 => "network-wireless-signal-weak-symbolic",
        25..=49 => "network-wireless-signal-ok-symbolic",
        50..=74 => "network-wireless-signal-good-symbolic",
        _ => "network-wireless-signal-excellent-symbolic",
    }
}

/// The row's second line.
pub fn subtitle(n: &Network) -> &'static str {
    if n.connected {
        "Connected"
    } else {
        match n.security {
            Security::Open => "Open network",
            Security::Owe => "Open, encrypted",
            Security::Psk | Security::Sae => "Needs a password",
            Security::Wep | Security::Enterprise => {
                "Use the network menu in the top bar for this one"
            }
        }
    }
}

/// WPA passwords are 8–63 characters (or 64 hex digits, which is within
/// that range too).
pub fn check_password(password: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n < 8 {
        Err("Wi-Fi passwords are at least 8 characters.".to_string())
    } else if n > 64 {
        Err("That's longer than a Wi-Fi password can be.".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(path: &str, ssid: &str, strength: u8, rsn: u32) -> AccessPoint {
        AccessPoint {
            path: path.into(),
            ssid: ssid.as_bytes().to_vec(),
            strength,
            flags: if rsn != 0 { AP_PRIVACY } else { 0 },
            wpa_flags: 0,
            rsn_flags: rsn,
        }
    }

    #[test]
    fn security_from_networkmanager_flags() {
        assert_eq!(Security::from_flags(0, 0, 0), Security::Open);
        assert_eq!(Security::from_flags(1, 0, KEY_MGMT_PSK), Security::Psk);
        // WPA2/WPA3 mixed: PSK works for both.
        assert_eq!(
            Security::from_flags(1, 0, KEY_MGMT_PSK | KEY_MGMT_SAE),
            Security::Psk
        );
        assert_eq!(Security::from_flags(1, 0, KEY_MGMT_SAE), Security::Sae);
        assert_eq!(Security::from_flags(0, 0, KEY_MGMT_OWE), Security::Owe);
        assert_eq!(Security::from_flags(1, 0, 0), Security::Wep);
        assert_eq!(
            Security::from_flags(1, KEY_MGMT_802_1X, KEY_MGMT_802_1X),
            Security::Enterprise
        );
        assert!(Security::Psk.needs_password() && !Security::Owe.needs_password());
        assert!(!Security::Enterprise.supported() && Security::Sae.supported());
        assert_eq!(Security::Open.key_mgmt(), None);
        assert_eq!(Security::Sae.key_mgmt(), Some("sae"));
    }

    #[test]
    fn one_row_per_name_connected_first_then_strongest() {
        let aps = [
            ap("/ap/1", "Home", 40, KEY_MGMT_PSK),
            ap("/ap/2", "Home", 80, KEY_MGMT_PSK),
            ap("/ap/3", "Cafe", 90, 0),
            ap("/ap/4", "", 99, 0),
            ap("/ap/5", "Neighbour", 20, KEY_MGMT_PSK),
            ap("/ap/6", "Office", 10, KEY_MGMT_PSK),
        ];
        let list = networks(&aps, Some("/ap/6"));
        let names: Vec<_> = list.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["Office", "Cafe", "Home", "Neighbour"]);
        let home = &list[2];
        assert_eq!((home.strength, home.ap_path.as_str()), (80, "/ap/2"));
        assert!(list[0].connected && !home.connected);
        assert_eq!(subtitle(&list[0]), "Connected");
        assert_eq!(subtitle(&list[1]), "Open network");
        assert_eq!(subtitle(home), "Needs a password");
    }

    #[test]
    fn a_hidden_network_has_no_row() {
        let mut hidden = ap("/ap/1", "", 50, 0);
        hidden.ssid = vec![0, 0, 0];
        assert!(networks(&[hidden], None).is_empty());
    }

    #[test]
    fn signal_icons_and_password_lengths() {
        assert_eq!(signal_icon(10), "network-wireless-signal-weak-symbolic");
        assert_eq!(
            signal_icon(100),
            "network-wireless-signal-excellent-symbolic"
        );
        assert!(check_password("short").is_err());
        assert!(check_password("long enough").is_ok());
        assert!(check_password(&"x".repeat(65)).is_err());
    }
}
