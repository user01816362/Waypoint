//! Validated identifiers, profile targets, and version strings.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};

use crate::DomainError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IdentifierError {
    kind: &'static str,
    value: String,
}

impl fmt::Display for IdentifierError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid {} identifier {:?}",
            self.kind, self.value
        )
    }
}

impl std::error::Error for IdentifierError {}

macro_rules! identifier_type {
    ($name:ident, $kind:literal) => {
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Result<Self, IdentifierError> {
                let value = value.into();
                let valid = !value.is_empty()
                    && value.len() <= 80
                    && (value.as_bytes()[0].is_ascii_lowercase()
                        || value.as_bytes()[0].is_ascii_digit());
                let valid = valid
                    && value.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_.".contains(&byte)
                    });
                if !valid {
                    return Err(IdentifierError { kind: $kind, value });
                }
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = IdentifierError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::new(value)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::new(value).map_err(serde::de::Error::custom)
            }
        }
    };
}

identifier_type!(ProfileId, "profile");
identifier_type!(PackageId, "package");
identifier_type!(CatalogId, "catalog");
identifier_type!(GameId, "game");

/// Validate a Waypoint installation identifier (`install-` followed by 24
/// lowercase hexadecimal characters).
pub fn valid_installation_id(value: &str) -> bool {
    value.strip_prefix("install-").is_some_and(|digest| {
        digest.len() == 24
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Profile ownership is independent from runtime compatibility. Installation
/// scope is the safe default until a verified game identity can be matched.
#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ProfileTarget {
    #[default]
    Unassigned,
    Installation {
        installation_id: String,
    },
    Game {
        game_id: GameId,
    },
}

impl ProfileTarget {
    pub fn is_unassigned(target: &Self) -> bool {
        matches!(target, Self::Unassigned)
    }

    pub fn validate(&self) -> Result<(), DomainError> {
        let Self::Installation { installation_id } = self else {
            return Ok(());
        };
        if !valid_installation_id(installation_id) {
            return Err(DomainError::InvalidProfileData(
                "profile installation target is invalid",
            ));
        }
        Ok(())
    }

    pub fn selection_key(&self) -> String {
        match self {
            Self::Unassigned => "unassigned".to_owned(),
            Self::Installation { installation_id } => {
                format!("installation:{installation_id}")
            }
            Self::Game { game_id } => format!("game:{game_id}"),
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Version(String);

impl Version {
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.is_empty()
            || value.len() > 128
            || value == "."
            || value == ".."
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !b"/\\".contains(&byte))
        {
            return Err(DomainError::InvalidVersion);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(serde::de::Error::custom)
    }
}
