// SPDX-License-Identifier: GPL-3.0-or-later
//! Plain words for the Disk and Summary pages.

use crate::probe::Disk;

/// Disk makers count in powers of ten, so "1 TB" here matches the box.
pub fn human_size(bytes: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else if value >= 100.0 || (value - value.round()).abs() < 0.05 {
        format!("{} {}", value.round() as u64, units[unit])
    } else {
        format!("{value:.1} {}", units[unit])
    }
}

/// "Samsung SSD 990 PRO 1TB (nvme0n1, 1 TB)".
pub fn disk_title(disk: &Disk) -> String {
    let model = disk.model.as_deref().unwrap_or("Disk");
    format!(
        "{model} ({}, {})",
        disk.short_name(),
        human_size(disk.size_bytes)
    )
}

/// The sentence on the Summary page's red card.
pub fn erase_warning(disk: &Disk) -> String {
    let now = disk.contents();
    let what = if now == "No partitions" {
        "Everything on it will be erased.".to_string()
    } else {
        format!("Everything on it will be erased, including {now}.")
    };
    format!("{}: {what}", disk_title(disk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Probe;

    #[test]
    fn sizes() {
        assert_eq!(human_size(1_000_204_886_016), "1 TB");
        assert_eq!(human_size(512_110_190_592), "512 GB");
        assert_eq!(human_size(32_015_679_488), "32 GB");
        assert_eq!(human_size(1_500_000_000), "1.5 GB");
        assert_eq!(human_size(900), "900 bytes");
    }

    #[test]
    fn warning_names_the_disk_and_what_is_on_it() {
        let p = Probe::parse(include_str!("../tests/fixtures/probe.json")).unwrap();
        let nvme = p.usable_disks().next().unwrap();
        assert_eq!(
            erase_warning(nvme),
            "Samsung SSD 990 PRO 1TB (nvme0n1, 1 TB): Everything on it will be erased, including Windows."
        );
        assert_eq!(
            erase_warning(&p.disks[2]),
            "Generic Flash (sdb, 16 GB): Everything on it will be erased."
        );
    }
}
