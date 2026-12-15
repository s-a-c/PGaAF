use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

/// Isolates A2UI v1.0 optional fields (`0322` §3.1).
///
/// In Google A2UI v1.0, `"value": null` inside `updateDataModel` is defined as explicit
/// key removal. To prevent optional domain fields from accidentally evicting bound keys
/// while keeping PostgreSQL 19 tables and Rust core types clean, `A2uiOptional<T>`
/// serializes as:
/// - `Some(v)` -> `{"is_some":true,"value":<v>}`
/// - `None`    -> `{"is_some":false}` (zero raw `"value": null`)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct A2uiOptional<T>(Option<T>);

impl<T> A2uiOptional<T> {
    pub const fn some(value: T) -> Self {
        Self(Some(value))
    }

    pub const fn none() -> Self {
        Self(None)
    }

    pub fn from_option(opt: Option<T>) -> Self {
        Self(opt)
    }

    pub fn into_option(self) -> Option<T> {
        self.0
    }

    pub fn as_ref(&self) -> Option<&T> {
        self.0.as_ref()
    }

    pub fn is_some(&self) -> bool {
        self.0.is_some()
    }

    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }
}

impl<T> Default for A2uiOptional<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> From<Option<T>> for A2uiOptional<T> {
    fn from(opt: Option<T>) -> Self {
        Self(opt)
    }
}

impl<T> From<A2uiOptional<T>> for Option<T> {
    fn from(opt: A2uiOptional<T>) -> Self {
        opt.0
    }
}

#[derive(Serialize)]
struct A2uiOptionalSomeRef<'a, T> {
    is_some: bool,
    value: &'a T,
}

#[derive(Serialize)]
struct A2uiOptionalNone {
    is_some: bool,
}

impl<T: Serialize> Serialize for A2uiOptional<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Some(v) => A2uiOptionalSomeRef {
                is_some: true,
                value: v,
            }
            .serialize(serializer),
            None => A2uiOptionalNone { is_some: false }.serialize(serializer),
        }
    }
}

fn none_default<T>() -> Option<T> {
    None
}

#[derive(Deserialize)]
struct A2uiOptionalWire<T> {
    is_some: bool,
    #[serde(default = "none_default")]
    value: Option<T>,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for A2uiOptional<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = A2uiOptionalWire::<T>::deserialize(deserializer)?;
        if wire.is_some {
            let value = wire
                .value
                .ok_or_else(|| serde::de::Error::missing_field("value"))?;
            Ok(Self(Some(value)))
        } else if wire.value.is_some() {
            Err(serde::de::Error::custom(
                "A2uiOptional with is_some=false must not include value",
            ))
        } else {
            Ok(Self(None))
        }
    }
}

/// Recursively checks that a JSON value contains no raw `null` anywhere.
///
/// Used to enforce the A2UI v1.0 invariant that normal `updateDataModel` writes
/// never emit raw `null` (which would trigger unintended key deletion).
pub fn assert_no_raw_null(value: &Value) -> Result<(), String> {
    fn walk(val: &Value, path: &str) -> Result<(), String> {
        match val {
            Value::Null => Err(format!("raw null forbidden in A2UI data model at {path}")),
            Value::Array(items) => {
                for (idx, item) in items.iter().enumerate() {
                    walk(item, &format!("{path}/{idx}"))?;
                }
                Ok(())
            }
            Value::Object(map) => {
                for (k, v) in map {
                    walk(v, &format!("{path}/{k}"))?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    walk(value, "")
}
