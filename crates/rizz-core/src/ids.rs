//! Identity types (SPEC §3.1).
//!
//! Every entity ID is a 128-bit random identifier, generated as a UUID v4,
//! unique within a project, never reused, and stable across save and load.
//! IDs serialize as hyphenated lowercase UUID strings
//! (e.g. `"6f1c9d2e-8a4b-4c3d-9e2f-0a1b2c3d4e5f"`) in human-readable formats.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Error returned when parsing an ID from a string fails.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid id {input:?}: expected a hyphenated UUID")]
pub struct IdParseError {
    /// The rejected input.
    pub input: String,
}

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Generates a fresh random (UUID v4) ID (SPEC §3.1).
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            /// Wraps an existing UUID (used by persistence and tests).
            #[must_use]
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Builds an ID from a raw 128-bit value (deterministic fixtures).
            #[must_use]
            pub const fn from_u128(value: u128) -> Self {
                Self(Uuid::from_u128(value))
            }

            /// Returns the underlying UUID.
            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            /// Same as [`Self::new`]: a fresh random ID.
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0.hyphenated(), f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0.hyphenated())
            }
        }

        impl FromStr for $name {
            type Err = IdParseError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s)
                    .map(Self)
                    .map_err(|_| IdParseError { input: s.to_owned() })
            }
        }
    };
}

define_id!(
    /// Identifies a project (`project.id` in §5.2; recovery folder key in R-FILE-03).
    ProjectId
);
define_id!(
    /// Identifies a [`crate::document::Track`] (SPEC §3.1).
    TrackId
);
define_id!(
    /// Identifies a [`crate::document::Clip`] (SPEC §3.1).
    ClipId
);
define_id!(
    /// Identifies a [`crate::document::DeviceSlot`]. Device instances keep their
    /// DSP state across plan recompiles when their `DeviceId` is unchanged (SPEC §2.1, R-RT-02).
    DeviceId
);
define_id!(
    /// Identifies a [`crate::document::MediaRef`] in the project media pool (SPEC §3.1).
    MediaId
);
define_id!(
    /// Identifies one hosted plugin instance (SPEC §3.1, §3.6).
    PluginInstanceId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_are_v4_and_distinct() {
        let a = TrackId::new();
        let b = TrackId::new();
        assert_ne!(a, b);
        assert_eq!(a.as_uuid().get_version_num(), 4);
    }

    #[test]
    fn display_parse_round_trip() {
        let id = ClipId::new();
        let s = id.to_string();
        assert_eq!(s.len(), 36);
        assert_eq!(s.matches('-').count(), 4);
        assert_eq!(s.parse::<ClipId>().unwrap(), id);
        assert!("not-a-uuid".parse::<ClipId>().is_err());
    }

    #[test]
    fn serde_is_hyphenated_string() {
        let id = MediaId::from_u128(0x0123_4567_89ab_4cde_8f01_2345_6789_abcd);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"01234567-89ab-4cde-8f01-23456789abcd\"");
        let back: MediaId = serde_json::from_str(&json).unwrap();
        assert_eq!(back, id);
    }
}
