//! Serde helpers for secret protocol fields.
//!
//! Secret wrappers do not implement `Serialize` or `Deserialize`, so they can
//! only reach JSON through a protocol payload field that names one of these
//! helpers with `#[serde(with = "...")]`. Deserialization errors use fixed text
//! and never contain the received value.

use serde::{de, Deserialize, Deserializer, Serializer};

/// Largest byte length of an opaque reconnect credential or upload token.
pub const MAX_OPAQUE_SECRET_BYTES: usize = 256;

fn read_opaque_secret<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    let valid = !value.is_empty()
        && value.len() <= MAX_OPAQUE_SECRET_BYTES
        && value.bytes().all(|byte| byte.is_ascii_graphic());
    if valid {
        Ok(value)
    } else {
        Err(de::Error::custom("invalid opaque credential"))
    }
}

pub(crate) mod pin {
    use super::{de, Deserialize, Deserializer, Serializer};
    use crate::Pin;

    pub(crate) fn serialize<S: Serializer>(pin: &Pin, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(pin.expose_secret())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Pin, D::Error> {
        let value = String::deserialize(deserializer)?;
        Pin::new(value).map_err(|_| de::Error::custom("invalid PIN"))
    }
}

pub(crate) mod reconnect_credential {
    use super::{de, read_opaque_secret, Deserializer, Serializer};
    use crate::ReconnectCredential;

    pub(crate) fn serialize<S: Serializer>(
        credential: &ReconnectCredential,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(credential.expose_secret())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ReconnectCredential, D::Error> {
        let value = read_opaque_secret(deserializer)?;
        ReconnectCredential::new(value).map_err(|_| de::Error::custom("invalid opaque credential"))
    }
}

pub(crate) mod upload_token {
    use super::{de, read_opaque_secret, Deserializer, Serializer};
    use crate::UploadToken;

    pub(crate) fn serialize<S: Serializer>(
        token: &UploadToken,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(token.expose_secret())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<UploadToken, D::Error> {
        let value = read_opaque_secret(deserializer)?;
        UploadToken::new(value).map_err(|_| de::Error::custom("invalid opaque credential"))
    }
}
