use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Maximum Unicode scalar values (code points) allowed in `portable_client_regex` (`0322` §3.1).
pub const PORTABLE_CLIENT_REGEX_MAX_CODE_POINTS: usize = 256;

/// Validation failures for `portable_client_regex`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegexValidationError {
    Empty,
    TooLong { len: usize, max: usize },
    ContainsNul,
    UnsupportedBackreference,
    UnsupportedLookaround,
    UnsupportedAtomicGroup,
    UnsupportedPossessiveQuantifier,
    UnsupportedConditionalOrRecursion,
    TrailingEscape,
    UnbalancedDelimiters,
}

impl fmt::Display for RegexValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "portable_client_regex must not be empty"),
            Self::TooLong { len, max } => {
                write!(
                    f,
                    "portable_client_regex length {len} exceeds maximum {max} code points"
                )
            }
            Self::ContainsNul => write!(f, "portable_client_regex must not contain NUL bytes"),
            Self::UnsupportedBackreference => {
                write!(f, "RE2 does not support backreferences (\\1..\\9, \\k<...>)")
            }
            Self::UnsupportedLookaround => {
                write!(
                    f,
                    "RE2 does not support lookahead/lookbehind assertions ((?=), (?!), (?<=), (?<!))"
                )
            }
            Self::UnsupportedAtomicGroup => {
                write!(f, "RE2 does not support atomic groups ((?>...))")
            }
            Self::UnsupportedPossessiveQuantifier => {
                write!(
                    f,
                    "RE2 does not support possessive quantifiers (*+, ++, ?+, }}+"
                )
            }
            Self::UnsupportedConditionalOrRecursion => {
                write!(
                    f,
                    "RE2 does not support conditional or recursive groups ((?(...), (?R), (?&...))"
                )
            }
            Self::TrailingEscape => write!(f, "unterminated escape sequence at end of regex"),
            Self::UnbalancedDelimiters => write!(f, "unbalanced parentheses or character class"),
        }
    }
}

impl std::error::Error for RegexValidationError {}

/// A validated RE2-safe client-side regex pattern (`<= 256` Unicode code points).
///
/// Strictly isolated inside `crates/surfaces/a2ui` (`0322` §3.1) and never stored in PG 19
/// catalog tables.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PortableClientRegex(String);

impl PortableClientRegex {
    pub fn parse(pattern: &str) -> Result<Self, RegexValidationError> {
        validate_portable_client_regex(pattern)?;
        Ok(Self(pattern.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PortableClientRegex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for PortableClientRegex {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for PortableClientRegex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

/// Validates that `pattern` is non-empty, `<= 256` Unicode code points, contains no NUL,
/// has balanced delimiters, and uses only linear-time RE2-safe constructs.
pub fn validate_portable_client_regex(pattern: &str) -> Result<(), RegexValidationError> {
    if pattern.is_empty() {
        return Err(RegexValidationError::Empty);
    }

    let chars: Vec<char> = pattern.chars().collect();
    if chars.len() > PORTABLE_CLIENT_REGEX_MAX_CODE_POINTS {
        return Err(RegexValidationError::TooLong {
            len: chars.len(),
            max: PORTABLE_CLIENT_REGEX_MAX_CODE_POINTS,
        });
    }

    let mut in_char_class = false;
    let mut paren_depth: usize = 0;
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\0' {
            return Err(RegexValidationError::ContainsNul);
        }

        if ch == '\\' {
            let Some(&next) = chars.get(i + 1) else {
                return Err(RegexValidationError::TrailingEscape);
            };
            if !in_char_class && (('1'..='9').contains(&next) || next == 'k') {
                return Err(RegexValidationError::UnsupportedBackreference);
            }
            i += 2;
            continue;
        }

        if in_char_class {
            if ch == ']' {
                in_char_class = false;
            }
            i += 1;
            continue;
        }

        match ch {
            '[' => {
                in_char_class = true;
                // Handle leading `]` or `^]` inside character class as literal.
                if chars.get(i + 1) == Some(&'^') && chars.get(i + 2) == Some(&']') {
                    i += 3;
                    continue;
                } else if chars.get(i + 1) == Some(&']') {
                    i += 2;
                    continue;
                }
            }
            '(' => {
                paren_depth += 1;
                if chars.get(i + 1) == Some(&'?') {
                    match chars.get(i + 2) {
                        Some('=') | Some('!') => {
                            return Err(RegexValidationError::UnsupportedLookaround);
                        }
                        Some('<') => {
                            if matches!(chars.get(i + 3), Some('=') | Some('!')) {
                                return Err(RegexValidationError::UnsupportedLookaround);
                            }
                        }
                        Some('>') => {
                            return Err(RegexValidationError::UnsupportedAtomicGroup);
                        }
                        Some('(') | Some('R') | Some('&') => {
                            return Err(RegexValidationError::UnsupportedConditionalOrRecursion);
                        }
                        Some('P') if chars.get(i + 3) == Some(&'>') => {
                            return Err(RegexValidationError::UnsupportedConditionalOrRecursion);
                        }
                        _ => {}
                    }
                }
            }
            ')' => {
                if paren_depth == 0 {
                    return Err(RegexValidationError::UnbalancedDelimiters);
                }
                paren_depth -= 1;
            }
            '*' | '+' | '?' | '}' if chars.get(i + 1) == Some(&'+') => {
                return Err(RegexValidationError::UnsupportedPossessiveQuantifier);
            }
            _ => {}
        }

        i += 1;
    }

    if in_char_class || paren_depth != 0 {
        return Err(RegexValidationError::UnbalancedDelimiters);
    }

    Ok(())
}
