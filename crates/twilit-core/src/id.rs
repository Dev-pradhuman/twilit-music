//! Strongly typed domain identifiers.

use crate::CoreError;
use serde::{Deserialize, Serialize};
use std::fmt;
use ts_rs::TS;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
        #[serde(transparent)]
        #[ts(export)]
        pub struct $name(pub String);

        impl $name {
            /// Validates and constructs a non-empty identifier.
            pub fn new(raw: impl Into<String>) -> Result<Self, CoreError> {
                let value = raw.into();
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    return Err(CoreError::InvalidInput(format!(
                        "{} cannot be empty",
                        stringify!($name)
                    )));
                }
                Ok(Self(trimmed.to_owned()))
            }

            /// Returns the underlying identifier string slice.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

define_id!(
    /// Stable identifier for an indexed or resolved track.
    TrackId
);
define_id!(
    /// Stable identifier for an album entry.
    AlbumId
);
define_id!(
    /// Stable identifier for an artist entry.
    ArtistId
);
define_id!(
    /// Stable identifier for a local or provider playlist.
    PlaylistId
);
define_id!(
    /// Identifier for a `MusicProvider` implementation (e.g., `"local"`).
    ProviderId
);

impl ProviderId {
    /// Returns the built-in local filesystem provider identifier (`"local"`).
    #[must_use]
    pub fn local() -> Self {
        Self("local".to_owned())
    }
}
