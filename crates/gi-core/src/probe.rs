// SPDX-License-Identifier: GPL-3.0-or-later
//! `gimbal-install probe --json` (handoff 11 report, "The interface").

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Probe {
    pub interface: Option<u32>,
    pub iso_rev: Option<String>,
    pub root: bool,
    pub uefi: bool,
    pub ram_gib: u64,
    pub swap_gib: SwapSizes,
    pub profile: ProfileHint,
    pub network: Network,
    pub disks: Vec<Disk>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SwapSizes {
    pub laptop: u64,
    pub desktop: u64,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ProfileHint {
    pub suggested: String,
    pub hardware: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Network {
    pub cache_nixos_org: bool,
    pub github: Option<Github>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Github {
    pub reachable: bool,
    pub rev: Option<String>,
    pub will_install: bool,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Fits {
    pub laptop: bool,
    pub desktop: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Disk {
    pub path: String,
    pub by_id: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub size_bytes: u64,
    pub removable: bool,
    pub installer_media: bool,
    pub fits: Fits,
    pub usable: bool,
    pub reason: Option<String>,
    #[serde(default)]
    pub partitions: Vec<Partition>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Partition {
    pub path: String,
    pub size_bytes: u64,
    pub fstype: Option<String>,
    pub label: Option<String>,
    pub os: Option<String>,
}

impl Probe {
    pub fn parse(json: &str) -> Result<Probe, String> {
        serde_json::from_str(json)
            .map_err(|e| format!("The installer's computer check gave unreadable output ({e})."))
    }

    pub fn usable_disks(&self) -> impl Iterator<Item = &Disk> {
        self.disks.iter().filter(|d| d.usable)
    }

    pub fn online(&self) -> bool {
        self.network.cache_nixos_org
    }
}

impl Disk {
    /// The name used for --confirm-erase and the answers: the stable by-id
    /// name when there is one, so a disk renumbered between probe and run is
    /// still the same disk.
    pub fn target(&self) -> &str {
        self.by_id.as_deref().unwrap_or(&self.path)
    }

    /// "nvme0n1" from "/dev/nvme0n1".
    pub fn short_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// What is on the disk now, in plain words, for example
    /// "Windows, Ubuntu" or "empty".
    pub fn contents(&self) -> String {
        let mut oses: Vec<&str> = Vec::new();
        for os in self.partitions.iter().filter_map(|p| p.os.as_deref()) {
            for name in os.split(", ") {
                if !oses.contains(&name) {
                    oses.push(name);
                }
            }
        }
        if !oses.is_empty() {
            oses.join(", ")
        } else if self.partitions.is_empty() {
            "No partitions".to_string()
        } else if self.partitions.len() == 1 {
            "1 partition".to_string()
        } else {
            format!("{} partitions", self.partitions.len())
        }
    }

    pub fn fits(&self, laptop: bool) -> bool {
        if laptop {
            self.fits.laptop
        } else {
            self.fits.desktop
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBE: &str = include_str!("../tests/fixtures/probe.json");

    #[test]
    fn parses_the_handoff_11_probe() {
        let p = Probe::parse(PROBE).unwrap();
        assert_eq!(p.ram_gib, 8);
        assert_eq!(p.profile.suggested, "laptop");
        assert!(p.online());
        assert_eq!(p.disks.len(), 3);
        let usable: Vec<_> = p.usable_disks().map(|d| d.short_name()).collect();
        assert_eq!(usable, ["nvme0n1"]);
        let stick = &p.disks[0];
        assert!(stick.installer_media);
        assert_eq!(
            stick.reason.as_deref(),
            Some("This is the USB stick Gimbal OS is running from.")
        );
    }

    #[test]
    fn target_prefers_the_by_id_name() {
        let p = Probe::parse(PROBE).unwrap();
        let nvme = p.usable_disks().next().unwrap();
        assert_eq!(
            nvme.target(),
            "/dev/disk/by-id/nvme-Samsung_SSD_990_PRO_1TB_S6Z1NJ0W123456"
        );
    }

    #[test]
    fn contents_names_the_systems_found() {
        let p = Probe::parse(PROBE).unwrap();
        assert_eq!(p.usable_disks().next().unwrap().contents(), "Windows");
        assert_eq!(p.disks[2].contents(), "No partitions");
    }

    #[test]
    fn unreadable_probe_is_an_error_a_person_can_read() {
        let err = Probe::parse("not json").unwrap_err();
        assert!(err.starts_with("The installer's computer check gave unreadable output"));
    }
}
