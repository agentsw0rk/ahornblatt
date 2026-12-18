//! Version ranges of package catalogs (ADR-0142 D5): `^1`, `~1.2`, `>=1.0.0, <2.0.0`, `1.2.3`.
//! A small pure matcher over `MAJOR.MINOR.PATCH` (no pre-release part), so the domain needs no
//! semver crate. A bare version is a caret range, as in Cargo.

/// A version `MAJOR.MINOR.PATCH`.
pub type Version = (u64, u64, u64);

/// A set of versions: all comparators of the range must hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionRange {
    /// Inclusive lower bound.
    lower: Version,
    /// Exclusive upper bound.
    upper: Option<Version>,
}

/// A possibly partial version (`1`, `1.2`, `1.2.3`): the numbers filled up with 0 and how many
/// were given.
fn partial(text: &str) -> Result<(Vec<u64>, usize), String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a version is missing".into());
    }
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() > 3 {
        return Err(format!("'{text}' has more than three parts"));
    }
    let mut numbers = Vec::new();
    for part in &parts {
        numbers.push(
            part.parse::<u64>()
                .map_err(|_| format!("'{text}' is not a version like 1, 1.2 or 1.2.3"))?,
        );
    }
    let given = numbers.len();
    while numbers.len() < 3 {
        numbers.push(0);
    }
    Ok((numbers, given))
}

/// The first version after everything that starts with the partial version.
fn next_of(numbers: &[u64], given: usize) -> Version {
    match given {
        1 => (numbers[0] + 1, 0, 0),
        2 => (numbers[0], numbers[1] + 1, 0),
        _ => (numbers[0], numbers[1], numbers[2] + 1),
    }
}

impl VersionRange {
    /// Parses a comma-separated list of comparators; the error says what is wrong.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut range = VersionRange {
            lower: (0, 0, 0),
            upper: None,
        };
        if text.trim().is_empty() {
            return Err("the range is empty; write e.g. `^1` or `>=1.0.0, <2.0.0`".into());
        }
        for comparator in text.split(',') {
            let comparator = comparator.trim();
            if comparator == "*" {
                continue;
            }
            let (operator, rest) = ["^", "~", ">=", "<=", ">", "<", "="]
                .iter()
                .find_map(|op| comparator.strip_prefix(op).map(|rest| (*op, rest)))
                .unwrap_or(("^", comparator));
            let (numbers, given) = partial(rest.trim_start())?;
            let at = (numbers[0], numbers[1], numbers[2]);
            let (lower, upper): (Option<Version>, Option<Version>) = match operator {
                "^" => {
                    let upper = if numbers[0] > 0 || given == 1 {
                        (numbers[0] + 1, 0, 0)
                    } else if numbers[1] > 0 || given == 2 {
                        (0, numbers[1] + 1, 0)
                    } else {
                        (0, 0, numbers[2] + 1)
                    };
                    (Some(at), Some(upper))
                }
                "~" => (
                    Some(at),
                    Some(if given == 1 {
                        (numbers[0] + 1, 0, 0)
                    } else {
                        (numbers[0], numbers[1] + 1, 0)
                    }),
                ),
                "=" => (Some(at), Some(next_of(&numbers, given))),
                ">=" => (Some(at), None),
                ">" => (Some(next_of(&numbers, given)), None),
                "<=" => (None, Some(next_of(&numbers, given))),
                _ => (None, Some(at)),
            };
            if let Some(lower) = lower {
                range.lower = range.lower.max(lower);
            }
            if let Some(upper) = upper {
                range.upper = Some(range.upper.map_or(upper, |old| old.min(upper)));
            }
        }
        Ok(range)
    }

    /// Whether `version` (`1.2.3`) is in the range; text that is no full version never is.
    pub fn matches(&self, version: &str) -> bool {
        let Ok((numbers, 3)) = partial(version) else {
            return false;
        };
        let version = (numbers[0], numbers[1], numbers[2]);
        version >= self.lower && self.upper.is_none_or(|upper| version < upper)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(range: &str, version: &str) -> bool {
        VersionRange::parse(range).unwrap().matches(version)
    }

    #[test]
    fn caret_tilde_and_bare_versions() {
        assert!(matches("^1", "1.9.9") && !matches("^1", "2.0.0") && !matches("^1", "0.9.0"));
        assert!(matches("^1.2.3", "1.2.3") && !matches("^1.2.3", "1.2.2"));
        assert!(matches("^0.2", "0.2.9") && !matches("^0.2", "0.3.0"));
        assert!(matches("~1.2", "1.2.7") && !matches("~1.2", "1.3.0"));
        assert!(matches("1.2.3", "1.5.0") && !matches("1.2.3", "2.0.0"));
        assert!(matches("=1.2.3", "1.2.3") && !matches("=1.2.3", "1.2.4"));
    }

    #[test]
    fn comparators_combine() {
        let range = ">=1.0.0, <2.0.0";
        assert!(matches(range, "1.0.0") && matches(range, "1.99.0"));
        assert!(!matches(range, "0.9.9") && !matches(range, "2.0.0"));
        assert!(matches(">1", "2.0.0") && !matches(">1", "1.9.0"));
        assert!(matches("<=1.2", "1.2.9") && !matches("<=1.2", "1.3.0"));
        assert!(matches("*", "9.9.9"));
    }

    #[test]
    fn bad_ranges_say_what_is_wrong() {
        for bad in ["", "latest", "^", ">=1.x", "1.2.3.4"] {
            assert!(VersionRange::parse(bad).is_err(), "{bad}");
        }
        assert!(!matches("^1", "1.2"));
    }
}
