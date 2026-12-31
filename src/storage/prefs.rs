#![allow(dead_code)]

use std::{collections::BTreeMap, error::Error, fmt};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    String(String),
    Bytes(Vec<u8>),
}

impl PrefValue {
    fn size(&self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::I64(_) | Self::U64(_) => 8,
            Self::String(value) => value.len(),
            Self::Bytes(value) => value.len(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefsLimits {
    pub max_entries: usize,
    pub max_key_bytes: usize,
    pub max_value_bytes: usize,
    pub max_total_bytes: usize,
}

impl Default for PrefsLimits {
    fn default() -> Self {
        Self {
            max_entries: 256,
            max_key_bytes: 128,
            max_value_bytes: 64 * 1024,
            max_total_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefError {
    EmptyKey,
    TooManyEntries { limit: usize },
    KeyTooLarge { limit: usize },
    ValueTooLarge { limit: usize },
    TotalTooLarge { limit: usize },
}

impl fmt::Display for PrefError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyKey => formatter.write_str("preference key must not be empty"),
            Self::TooManyEntries { limit } => {
                write!(formatter, "preference count exceeds {limit}")
            }
            Self::KeyTooLarge { limit } => {
                write!(formatter, "preference key exceeds {limit} bytes")
            }
            Self::ValueTooLarge { limit } => {
                write!(formatter, "preference value exceeds {limit} bytes")
            }
            Self::TotalTooLarge { limit } => {
                write!(formatter, "preferences exceed {limit} bytes")
            }
        }
    }
}

impl Error for PrefError {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Preferences {
    values: BTreeMap<String, PrefValue>,
}

impl Preferences {
    pub fn from_map(
        values: BTreeMap<String, PrefValue>,
        limits: PrefsLimits,
    ) -> Result<Self, PrefError> {
        let result = Self { values };
        result.validate(limits)?;
        Ok(result)
    }

    pub fn values(&self) -> &BTreeMap<String, PrefValue> {
        &self.values
    }

    pub fn get(&self, key: &str) -> Option<&PrefValue> {
        self.values.get(key)
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(PrefValue::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        match self.get(key) {
            Some(PrefValue::I64(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn get_u64(&self, key: &str) -> Option<u64> {
        match self.get(key) {
            Some(PrefValue::U64(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(PrefValue::String(value)) => Some(value),
            _ => None,
        }
    }

    pub fn get_bytes(&self, key: &str) -> Option<&[u8]> {
        match self.get(key) {
            Some(PrefValue::Bytes(value)) => Some(value),
            _ => None,
        }
    }

    pub fn set(
        &mut self,
        key: impl Into<String>,
        value: PrefValue,
        limits: PrefsLimits,
    ) -> Result<Option<PrefValue>, PrefError> {
        let key = key.into();
        validate_key(&key, limits)?;
        if value.size() > limits.max_value_bytes {
            return Err(PrefError::ValueTooLarge {
                limit: limits.max_value_bytes,
            });
        }
        if !self.values.contains_key(&key) && self.values.len() >= limits.max_entries {
            return Err(PrefError::TooManyEntries {
                limit: limits.max_entries,
            });
        }
        let previous_size = self.values.get(&key).map(PrefValue::size).unwrap_or(0);
        let total = self
            .total_bytes()
            .saturating_sub(key.len() + previous_size)
            .saturating_add(key.len() + value.size());
        if total > limits.max_total_bytes {
            return Err(PrefError::TotalTooLarge {
                limit: limits.max_total_bytes,
            });
        }
        Ok(self.values.insert(key, value))
    }

    pub fn set_bool(
        &mut self,
        key: impl Into<String>,
        value: bool,
        limits: PrefsLimits,
    ) -> Result<Option<PrefValue>, PrefError> {
        self.set(key, PrefValue::Bool(value), limits)
    }

    pub fn set_bytes(
        &mut self,
        key: impl Into<String>,
        value: Vec<u8>,
        limits: PrefsLimits,
    ) -> Result<Option<PrefValue>, PrefError> {
        self.set(key, PrefValue::Bytes(value), limits)
    }

    pub fn remove(&mut self, key: &str) -> Option<PrefValue> {
        self.values.remove(key)
    }

    pub fn clear(&mut self) {
        self.values.clear();
    }

    pub fn total_bytes(&self) -> usize {
        self.values
            .iter()
            .map(|(key, value)| key.len().saturating_add(value.size()))
            .fold(0, usize::saturating_add)
    }

    pub fn validate(&self, limits: PrefsLimits) -> Result<(), PrefError> {
        if self.values.len() > limits.max_entries {
            return Err(PrefError::TooManyEntries {
                limit: limits.max_entries,
            });
        }
        for (key, value) in &self.values {
            validate_key(key, limits)?;
            if value.size() > limits.max_value_bytes {
                return Err(PrefError::ValueTooLarge {
                    limit: limits.max_value_bytes,
                });
            }
        }
        if self.total_bytes() > limits.max_total_bytes {
            return Err(PrefError::TotalTooLarge {
                limit: limits.max_total_bytes,
            });
        }
        Ok(())
    }
}

fn validate_key(key: &str, limits: PrefsLimits) -> Result<(), PrefError> {
    if key.is_empty() {
        return Err(PrefError::EmptyKey);
    }
    if key.len() > limits.max_key_bytes {
        return Err(PrefError::KeyTooLarge {
            limit: limits.max_key_bytes,
        });
    }
    Ok(())
}
