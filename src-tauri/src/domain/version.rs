//! So sánh phiên bản tối giản, đủ để phân biệt `unknown` và `update_available`.
//! Không cố parse mọi convention của vendor — khi không chắc trả `None`.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub parts: Vec<u64>,
    pub suffix: Option<String>,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        if trimmed.is_empty() {
            return None;
        }

        let mut suffix = None;
        let mut numeric = trimmed;
        if let Some(pos) = trimmed.find(|c: char| !c.is_ascii_digit() && c != '.') {
            numeric = &trimmed[..pos];
            suffix = Some(trimmed[pos..].trim().to_lowercase());
        }

        let parts: Vec<u64> = numeric
            .split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()?;
        if parts.is_empty() {
            return None;
        }

        let prerelease = suffix
            .as_deref()
            .is_some_and(|s| !s.is_empty() && !matches!(s, "stable" | "final" | "release" | "ga"));
        Some(Self {
            parts,
            suffix: if prerelease { suffix } else { None },
        })
    }

    pub fn normalized(&self) -> String {
        self.parts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".")
    }
}

/// `Ordering::Greater` khi `a` mới hơn `b`.
pub fn compare(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let left = Version::parse(a)?;
    let right = Version::parse(b)?;
    let len = left.parts.len().max(right.parts.len());
    for index in 0..len {
        let l = left.parts.get(index).copied().unwrap_or(0);
        let r = right.parts.get(index).copied().unwrap_or(0);
        match l.cmp(&r) {
            std::cmp::Ordering::Equal => continue,
            order => return Some(order),
        }
    }
    // Cùng numeric: bản có suffix prerelease được coi là cũ hơn bản stable.
    Some(match (left.suffix.is_some(), right.suffix.is_some()) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => std::cmp::Ordering::Equal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_versions() {
        assert_eq!(Version::parse("v1.2.3").unwrap().normalized(), "1.2.3");
        assert_eq!(Version::parse(" 2.0 ").unwrap().normalized(), "2.0");
        assert_eq!(Version::parse("not-a-version"), None);
    }

    #[test]
    fn compares_numeric_and_prerelease() {
        assert_eq!(
            compare("1.10.0", "1.9.9"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(compare("2.0", "2.0.0"), Some(std::cmp::Ordering::Equal));
        assert_eq!(
            compare("1.2.0-beta", "1.2.0"),
            Some(std::cmp::Ordering::Less)
        );
        assert_eq!(compare("abc", "1.0"), None);
    }
}
