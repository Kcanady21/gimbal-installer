// SPDX-License-Identifier: GPL-3.0-or-later
//! A rough strength hint for the disk passphrase. It only nudges; the
//! installer accepts any non-empty passphrase.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    Weak,
    Fair,
    Strong,
}

pub fn strength(secret: &str) -> Strength {
    let len = secret.chars().count();
    let classes = [
        secret.chars().any(|c| c.is_lowercase()),
        secret.chars().any(|c| c.is_uppercase()),
        secret.chars().any(|c| c.is_ascii_digit()),
        secret.chars().any(|c| !c.is_alphanumeric()),
    ]
    .iter()
    .filter(|b| **b)
    .count();
    // Several words beat symbols: 16+ characters is strong on its own.
    if len >= 16 || (len >= 12 && classes >= 3) {
        Strength::Strong
    } else if len >= 10 || (len >= 8 && classes >= 3) {
        Strength::Fair
    } else {
        Strength::Weak
    }
}

pub fn hint(s: Strength) -> &'static str {
    match s {
        Strength::Weak => "Weak: someone with the disk could guess it. Use a longer passphrase.",
        Strength::Fair => "Fair. A few more words would make it strong.",
        Strength::Strong => "Strong.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grades() {
        assert_eq!(strength(""), Strength::Weak);
        assert_eq!(strength("hunter2"), Strength::Weak);
        assert_eq!(strength("Hunter2!x"), Strength::Fair);
        assert_eq!(strength("correct horse battery"), Strength::Strong);
        assert_eq!(strength("Tr0ub4dor&3xy"), Strength::Strong);
    }
}
