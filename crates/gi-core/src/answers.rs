// SPDX-License-Identifier: GPL-3.0-or-later
//! The answers file and the secrets line `gimbal-install run` reads. The
//! checks mirror installer/install.sh (handoff 11), so the app refuses what
//! the script would refuse before anything starts.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Keyboard {
    pub layout: String,
    pub variant: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Answers {
    pub disk: String,
    pub profile: String,
    pub full_name: String,
    pub user: String,
    pub hostname: String,
    pub keyboard: Keyboard,
    pub timezone: String,
    pub locale: String,
    pub snapshots: bool,
    pub encrypt: bool,
}

impl Answers {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("answers serialize")
    }

    /// Every problem a person can fix, in page order. Empty when ready.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.disk.is_empty() {
            out.push("Choose the disk to install on.".to_string());
        }
        if self.profile != "laptop" && self.profile != "desktop" {
            out.push("Choose laptop or desktop.".to_string());
        }
        if let Err(e) = check_full_name(&self.full_name) {
            out.push(e);
        }
        if let Err(e) = check_username(&self.user) {
            out.push(e);
        }
        if let Err(e) = check_hostname(&self.hostname) {
            out.push(e);
        }
        if self.timezone.is_empty() {
            out.push("Choose a time zone.".to_string());
        }
        if self.locale.is_empty() {
            out.push("Choose a language and formats.".to_string());
        }
        out
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Secrets {
    pub password: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
}

impl Secrets {
    /// One JSON line, as `gimbal-install run` reads it from stdin.
    pub fn line(&self) -> String {
        let mut s = serde_json::to_string(self).expect("secrets serialize");
        s.push('\n');
        s
    }
}

pub fn check_username(name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let first_ok = matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_');
    let rest_ok = name
        .chars()
        .skip(1)
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if name.is_empty() {
        Err("Enter a user name.".to_string())
    } else if !first_ok || !rest_ok || name.len() > 31 {
        Err("A user name uses lower-case letters, digits, \"-\" and \"_\", starts with a letter, and is at most 31 characters.".to_string())
    } else if name == "root" {
        Err("\"root\" is reserved. Choose another user name.".to_string())
    } else {
        Ok(())
    }
}

pub fn check_hostname(name: &str) -> Result<(), String> {
    let ok_chars = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if name.is_empty() {
        Err("Enter a name for this computer.".to_string())
    } else if !ok_chars || name.len() > 63 || name.starts_with('-') || name.ends_with('-') {
        Err("A computer name uses letters, digits and \"-\", without \"-\" at either end, and is at most 63 characters.".to_string())
    } else {
        Ok(())
    }
}

pub fn check_full_name(name: &str) -> Result<(), String> {
    if name.chars().count() > 100 {
        Err("The full name can be at most 100 characters.".to_string())
    } else if name.contains(':') || name.chars().any(char::is_control) {
        Err("The full name can't contain a colon.".to_string())
    } else {
        Ok(())
    }
}

/// A password or passphrase: not empty, no control characters (the install
/// script refuses those, and a newline would end the secrets line).
pub fn check_secret(secret: &str, what: &str) -> Result<(), String> {
    if secret.is_empty() {
        Err(format!("Enter a {what}."))
    } else if secret.chars().any(char::is_control) {
        Err(format!("The {what} can't contain control characters."))
    } else {
        Ok(())
    }
}

/// "Ada Lovelace" → "ada"; "Zoë" → "zoe". Falls back to "user".
pub fn suggest_username(full_name: &str) -> String {
    let first = full_name.split_whitespace().next().unwrap_or("");
    let mut out = String::new();
    for c in first.chars().flat_map(fold) {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || (c.is_ascii_digit() && !out.is_empty()) {
            out.push(c);
        }
        if out.len() == 31 {
            break;
        }
    }
    if out.is_empty() || out == "root" {
        "user".to_string()
    } else {
        out
    }
}

/// "ada" + laptop → "ada-laptop".
pub fn suggest_hostname(username: &str, laptop: bool) -> String {
    let base: String = username
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(50)
        .collect();
    let kind = if laptop { "laptop" } else { "desktop" };
    if base.is_empty() {
        format!("gimbal-{kind}")
    } else {
        format!("{base}-{kind}")
    }
}

/// Plain ASCII for common accented Latin letters, for the user-name
/// suggestion only.
fn fold(c: char) -> Vec<char> {
    let s: &str = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => "a",
        'æ' | 'Æ' => "ae",
        'ç' | 'Ç' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'È' | 'É' | 'Ê' | 'Ë' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => "i",
        'ñ' | 'Ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => "u",
        'ý' | 'ÿ' | 'Ý' => "y",
        'ß' => "ss",
        _ => return vec![c],
    };
    s.chars().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Answers {
        Answers {
            disk: "/dev/disk/by-id/nvme-x".into(),
            profile: "laptop".into(),
            full_name: "Ada \"Q\" Love\\lace ${x} é".into(),
            user: "ada".into(),
            hostname: "ada-laptop".into(),
            keyboard: Keyboard {
                layout: "gb".into(),
                variant: String::new(),
            },
            timezone: "Europe/London".into(),
            locale: "en_GB.UTF-8".into(),
            snapshots: false,
            encrypt: false,
        }
    }

    #[test]
    fn answers_json_has_exactly_the_script_fields() {
        let v: serde_json::Value = serde_json::from_str(&sample().to_json()).unwrap();
        let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "disk",
                "encrypt",
                "full_name",
                "hostname",
                "keyboard",
                "locale",
                "profile",
                "snapshots",
                "timezone",
                "user"
            ]
        );
        assert_eq!(v["full_name"], "Ada \"Q\" Love\\lace ${x} é");
        assert_eq!(v["keyboard"]["variant"], "");
        assert!(sample().problems().is_empty());
    }

    #[test]
    fn secrets_line_is_one_line_and_omits_an_unused_passphrase() {
        let s = Secrets {
            password: "a \"b\" c:d\\e".into(),
            passphrase: None,
        };
        let line = s.line();
        assert_eq!(line.matches('\n').count(), 1);
        assert!(line.ends_with('\n'));
        let v: serde_json::Value = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(v["password"], "a \"b\" c:d\\e");
        assert!(v.get("passphrase").is_none());
        let with = Secrets {
            password: "p".into(),
            passphrase: Some("q".into()),
        }
        .line();
        assert!(with.contains("\"passphrase\":\"q\""));
    }

    #[test]
    fn user_names_follow_the_script() {
        assert!(check_username("ada").is_ok());
        assert!(check_username("_svc-1").is_ok());
        for bad in ["", "Ada", "1ada", "root", "ada!", &"a".repeat(32)] {
            assert!(check_username(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn host_names_follow_the_script() {
        assert!(check_hostname("ada-laptop").is_ok());
        assert!(check_hostname("A1").is_ok());
        for bad in ["", "-a", "a-", "a_b", &"a".repeat(64)] {
            assert!(check_hostname(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn full_names_allow_quotes_but_not_colons() {
        assert!(check_full_name("Ada \"Q\" Love\\lace ${x} é").is_ok());
        assert!(check_full_name("").is_ok());
        assert!(check_full_name("a:b").is_err());
        assert!(check_full_name("a\nb").is_err());
        assert!(check_full_name(&"é".repeat(101)).is_err());
    }

    #[test]
    fn secrets_refuse_empty_and_control_characters() {
        assert!(check_secret("x", "password").is_ok());
        assert_eq!(
            check_secret("", "password").unwrap_err(),
            "Enter a password."
        );
        assert!(check_secret("a\nb", "password").is_err());
    }

    #[test]
    fn suggestions() {
        assert_eq!(suggest_username("Ada Lovelace"), "ada");
        assert_eq!(suggest_username("Zoë Ångström"), "zoe");
        assert_eq!(suggest_username("  "), "user");
        assert_eq!(suggest_username("42 Fans"), "user");
        assert_eq!(suggest_hostname("ada", true), "ada-laptop");
        assert_eq!(suggest_hostname("_x_", false), "x-desktop");
        assert_eq!(suggest_hostname("", false), "gimbal-desktop");
        assert!(check_hostname(&suggest_hostname(&"a".repeat(31), true)).is_ok());
    }

    #[test]
    fn problems_name_what_is_missing() {
        let mut a = sample();
        a.disk.clear();
        a.user = "Root".into();
        a.timezone.clear();
        let p = a.problems();
        assert_eq!(p.len(), 3);
        assert_eq!(p[0], "Choose the disk to install on.");
    }
}
