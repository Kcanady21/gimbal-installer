// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices on the Keyboard and Region pages, read from the same files
//! `gimbal-install` validates against (handoff 11): xkeyboard-config's
//! evdev.lst, tzdata's zone1970.tab, and glibc's list of UTF-8 locales.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub layout: String,
    pub variant: String,
    pub description: String,
}

/// Every layout and variant in evdev.lst, as one list a person can search,
/// sorted by name so a variant sits next to its language: "English (UK)",
/// "English (US)", "English (Workman)", ...
pub fn parse_keyboards(evdev_lst: &str) -> Vec<Layout> {
    let mut out = Vec::new();
    let mut section = "";
    for line in evdev_lst.lines() {
        if let Some(name) = line.strip_prefix("! ") {
            section = name.trim();
            continue;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (name, rest) = match line.split_once(char::is_whitespace) {
            Some((n, r)) => (n, r.trim()),
            None => continue,
        };
        match section {
            "layout" => out.push(Layout {
                layout: name.into(),
                variant: String::new(),
                description: rest.into(),
            }),
            "variant" => {
                if let Some((layout, description)) = rest.split_once(": ") {
                    out.push(Layout {
                        layout: layout.into(),
                        variant: name.into(),
                        description: description.into(),
                    });
                }
            }
            _ => {}
        }
    }
    out.sort_by_key(|l| l.description.to_lowercase());
    out.dedup();
    out
}

/// Zones from zone1970.tab (third column), sorted, with UTC first.
pub fn parse_timezones(zone_tab: &str) -> Vec<String> {
    let mut zones: Vec<String> = zone_tab
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .map(str::to_string)
        .collect();
    zones.sort();
    zones.dedup();
    zones.insert(0, "UTC".to_string());
    zones
}

/// "en_US.UTF-8/UTF-8" lines → "en_US.UTF-8".
pub fn parse_locales(supported: &str) -> Vec<String> {
    let mut out: Vec<String> = supported
        .lines()
        .filter_map(|l| {
            l.trim()
                .trim_end_matches('\\')
                .trim()
                .strip_suffix("/UTF-8")
        })
        .filter(|l| l.ends_with(".UTF-8") || l.contains(".UTF-8@"))
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// "de_DE.UTF-8" → "German (Germany)". Unknown codes stay as they are.
pub fn locale_name(locale: &str) -> String {
    let base = locale.split('.').next().unwrap_or(locale);
    let (lang, territory) = base.split_once('_').unwrap_or((base, ""));
    let lang_name = LANGUAGES.iter().find(|(c, _)| *c == lang).map(|(_, n)| *n);
    let territory_name = TERRITORIES
        .iter()
        .find(|(c, _)| *c == territory)
        .map(|(_, n)| *n);
    match (lang_name, territory_name) {
        (Some(l), Some(t)) => format!("{l} ({t})"),
        (Some(l), None) if territory.is_empty() => l.to_string(),
        (Some(l), None) => format!("{l} ({territory})"),
        _ => locale.to_string(),
    }
}

const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "Arabic"),
    ("bg", "Bulgarian"),
    ("ca", "Catalan"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("ga", "Irish"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("ms", "Malay"),
    ("nb", "Norwegian Bokmål"),
    ("nl", "Dutch"),
    ("nn", "Norwegian Nynorsk"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sr", "Serbian"),
    ("sv", "Swedish"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
    ("zh", "Chinese"),
];

const TERRITORIES: &[(&str, &str)] = &[
    ("AR", "Argentina"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("BE", "Belgium"),
    ("BR", "Brazil"),
    ("CA", "Canada"),
    ("CH", "Switzerland"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CZ", "Czechia"),
    ("DE", "Germany"),
    ("DK", "Denmark"),
    ("EG", "Egypt"),
    ("ES", "Spain"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GB", "United Kingdom"),
    ("GR", "Greece"),
    ("HK", "Hong Kong"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IN", "India"),
    ("IT", "Italy"),
    ("JP", "Japan"),
    ("KR", "South Korea"),
    ("MX", "Mexico"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("NZ", "New Zealand"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("RU", "Russia"),
    ("SA", "Saudi Arabia"),
    ("SE", "Sweden"),
    ("SG", "Singapore"),
    ("TR", "Turkey"),
    ("TW", "Taiwan"),
    ("UA", "Ukraine"),
    ("US", "United States"),
    ("ZA", "South Africa"),
];

/// Where the lists are: the paths gimbal-install's wrapper exports, then the
/// usual system places.
pub fn find_file(env: Option<&str>, candidates: &[&str]) -> Option<PathBuf> {
    env.map(PathBuf::from)
        .into_iter()
        .chain(candidates.iter().map(PathBuf::from))
        .find(|p| p.is_file())
}

pub fn evdev_lst_path() -> Option<PathBuf> {
    let env = std::env::var("GIMBAL_XKB_DIR")
        .ok()
        .map(|d| format!("{d}/rules/evdev.lst"));
    find_file(
        env.as_deref(),
        &[
            "/run/current-system/sw/share/X11/xkb/rules/evdev.lst",
            "/usr/share/X11/xkb/rules/evdev.lst",
        ],
    )
}

pub fn zone_tab_path() -> Option<PathBuf> {
    let env = std::env::var("GIMBAL_ZONEINFO_DIR")
        .ok()
        .map(|d| format!("{d}/zone1970.tab"));
    find_file(
        env.as_deref(),
        &[
            "/etc/zoneinfo/zone1970.tab",
            "/usr/share/zoneinfo/zone1970.tab",
        ],
    )
}

pub fn locales_path() -> Option<PathBuf> {
    let env = std::env::var("GIMBAL_LOCALES_FILE").ok();
    find_file(
        env.as_deref(),
        &["/etc/gimbal-installer/locales", "/usr/share/i18n/SUPPORTED"],
    )
}

pub fn read(path: Option<&Path>) -> String {
    path.and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVDEV: &str = "! model\n  pc105           Generic 105-key PC\n\n! layout\n  us              English (US)\n  gb              English (UK)\n  de              German\n\n! variant\n  workman         us: English (Workman)\n  nodeadkeys      de: German (no dead keys)\n\n! option\n  grp             Switching\n";

    #[test]
    fn keyboards_include_layouts_and_variants() {
        let k = parse_keyboards(EVDEV);
        assert_eq!(k.len(), 5);
        let names: Vec<&str> = k.iter().map(|l| l.description.as_str()).collect();
        assert_eq!(
            names,
            [
                "English (UK)",
                "English (US)",
                "English (Workman)",
                "German",
                "German (no dead keys)"
            ]
        );
        assert_eq!(
            k[1],
            Layout {
                layout: "us".into(),
                variant: String::new(),
                description: "English (US)".into()
            }
        );
        assert!(k.contains(&Layout {
            layout: "us".into(),
            variant: "workman".into(),
            description: "English (Workman)".into()
        }));
        assert!(!k.iter().any(|l| l.layout == "pc105" || l.layout == "grp"));
    }

    #[test]
    fn timezones_come_from_zone1970_with_utc_first() {
        let tab = "# comment\nGB,GG\t+513030-0000731\tEurope/London\nUS\t+404251-0740023\tAmerica/New_York\tEastern\n";
        assert_eq!(
            parse_timezones(tab),
            ["UTC", "America/New_York", "Europe/London"]
        );
    }

    #[test]
    fn locales_are_the_utf8_names() {
        let s = "SUPPORTED-LOCALES=\\\nen_US.UTF-8/UTF-8 \\\nen_US/ISO-8859-1 \\\nde_DE.UTF-8/UTF-8 \\\n";
        assert_eq!(parse_locales(s), ["de_DE.UTF-8", "en_US.UTF-8"]);
        assert_eq!(
            parse_locales("C.UTF-8/UTF-8\nsr_RS.UTF-8@latin/UTF-8\n"),
            ["C.UTF-8", "sr_RS.UTF-8@latin"]
        );
    }

    #[test]
    fn locale_names() {
        assert_eq!(locale_name("de_DE.UTF-8"), "German (Germany)");
        assert_eq!(locale_name("en_GB.UTF-8"), "English (United Kingdom)");
        assert_eq!(locale_name("en_ZM.UTF-8"), "English (ZM)");
        assert_eq!(locale_name("xx_YY.UTF-8"), "xx_YY.UTF-8");
    }
}
