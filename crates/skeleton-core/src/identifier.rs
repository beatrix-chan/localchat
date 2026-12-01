//! Strongly typed, bounded, URL-safe identifiers.

use crate::{RandomError, RandomSource};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::error::Error;
use std::fmt;
use std::str::FromStr;

const RANDOM_BYTES: usize = 16;
const ENCODED_BYTES: usize = RANDOM_BYTES * 2;
const PREFIX_BYTES: usize = 4;
const IDENTIFIER_BYTES: usize = PREFIX_BYTES + ENCODED_BYTES;
const HEX: &[u8; 16] = b"0123456789abcdef";

fn encode_identifier(prefix: &str, bytes: &[u8; RANDOM_BYTES]) -> String {
    let mut encoded = String::with_capacity(IDENTIFIER_BYTES);
    encoded.push_str(prefix);
    encoded.push('_');
    for byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    encoded
}

fn validate_identifier(value: &str, expected_prefix: &'static str) -> Result<(), IdentifierError> {
    if value.len() != IDENTIFIER_BYTES {
        return Err(IdentifierError::InvalidLength {
            expected: IDENTIFIER_BYTES,
            actual: value.len(),
        });
    }

    let (prefix, encoded) = value
        .split_once('_')
        .ok_or(IdentifierError::InvalidFormat)?;
    if prefix != expected_prefix {
        return Err(IdentifierError::InvalidPrefix { expected_prefix });
    }
    if encoded.len() != ENCODED_BYTES
        || !encoded
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(IdentifierError::InvalidFormat);
    }

    Ok(())
}

macro_rules! define_identifier {
    ($name:ident, $prefix:literal) => {
        #[doc = concat!("A strongly typed `", stringify!($name), "` value.")]
        #[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(String);

        impl $name {
            /// Generates an identifier from 128 injected random bits.
            pub fn generate(random: &mut dyn RandomSource) -> Result<Self, RandomError> {
                let mut bytes = [0_u8; RANDOM_BYTES];
                random.fill_bytes(&mut bytes)?;
                Ok(Self(encode_identifier($prefix, &bytes)))
            }

            /// Parses and validates a bounded, type-prefixed identifier.
            pub fn parse(value: impl Into<String>) -> Result<Self, IdentifierError> {
                let value = value.into();
                validate_identifier(&value, $prefix)?;
                Ok(Self(value))
            }

            /// Returns the validated wire representation.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .debug_tuple(stringify!($name))
                    .field(&self.as_str())
                    .finish()
            }
        }

        impl FromStr for $name {
            type Err = IdentifierError;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = String::deserialize(deserializer)?;
                Self::parse(value).map_err(de::Error::custom)
            }
        }
    };
}

define_identifier!(SessionId, "ses");
define_identifier!(ParticipantId, "par");
define_identifier!(ConnectionId, "con");
define_identifier!(MessageId, "msg");
define_identifier!(RequestId, "req");
define_identifier!(GameId, "gam");
define_identifier!(TransferId, "trn");
define_identifier!(DiscoveryId, "dis");
define_identifier!(JoinRequestId, "jrq");
define_identifier!(InvitationId, "inv");

/// Validation errors for strongly typed identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IdentifierError {
    /// The identifier does not have the fixed canonical length.
    InvalidLength { expected: usize, actual: usize },
    /// The identifier belongs to a different identifier type.
    InvalidPrefix { expected_prefix: &'static str },
    /// The identifier is not in canonical lowercase hexadecimal form.
    InvalidFormat,
}

impl fmt::Display for IdentifierError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength { expected, actual } => write!(
                formatter,
                "identifier must be {expected} bytes, but was {actual} bytes"
            ),
            Self::InvalidPrefix { expected_prefix } => {
                write!(
                    formatter,
                    "identifier must use the {expected_prefix}_ prefix"
                )
            }
            Self::InvalidFormat => formatter.write_str("identifier has an invalid format"),
        }
    }
}

impl Error for IdentifierError {}

#[cfg(test)]
mod tests {
    use super::{
        ConnectionId, DiscoveryId, GameId, IdentifierError, InvitationId, JoinRequestId, MessageId,
        ParticipantId, RequestId, SessionId, TransferId,
    };
    use crate::DeterministicRandomSource;
    use std::str::FromStr;

    fn source() -> DeterministicRandomSource {
        DeterministicRandomSource::new((0_u8..16).collect::<Vec<_>>())
    }

    #[test]
    fn identifier_types_have_distinct_canonical_formats() {
        let session = SessionId::generate(&mut source());
        let participant = ParticipantId::generate(&mut source());
        let connection = ConnectionId::generate(&mut source());
        let message = MessageId::generate(&mut source());
        let request = RequestId::generate(&mut source());
        let game = GameId::generate(&mut source());
        let transfer = TransferId::generate(&mut source());
        let discovery = DiscoveryId::generate(&mut source());
        let join_request = JoinRequestId::generate(&mut source());
        let invitation = InvitationId::generate(&mut source());

        assert_eq!(
            join_request.as_ref().map(JoinRequestId::as_str),
            Ok("jrq_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            invitation.as_ref().map(InvitationId::as_str),
            Ok("inv_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            session.as_ref().map(SessionId::as_str),
            Ok("ses_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            participant.as_ref().map(ParticipantId::as_str),
            Ok("par_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            connection.as_ref().map(ConnectionId::as_str),
            Ok("con_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            message.as_ref().map(MessageId::as_str),
            Ok("msg_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            request.as_ref().map(RequestId::as_str),
            Ok("req_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            game.as_ref().map(GameId::as_str),
            Ok("gam_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            transfer.as_ref().map(TransferId::as_str),
            Ok("trn_000102030405060708090a0b0c0d0e0f")
        );
        assert_eq!(
            discovery.as_ref().map(DiscoveryId::as_str),
            Ok("dis_000102030405060708090a0b0c0d0e0f")
        );
    }

    #[test]
    fn identifier_parser_preserves_type_separation() {
        assert_eq!(
            SessionId::from_str("par_000102030405060708090a0b0c0d0e0f"),
            Err(IdentifierError::InvalidPrefix {
                expected_prefix: "ses"
            })
        );
    }

    #[test]
    fn identifiers_serialize_as_strings_and_validate_on_deserialize(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let request = RequestId::parse("req_000102030405060708090a0b0c0d0e0f")?;
        let json = serde_json::to_string(&request)?;
        assert_eq!(json, "\"req_000102030405060708090a0b0c0d0e0f\"");
        assert_eq!(serde_json::from_str::<RequestId>(&json)?, request);

        for invalid in [
            "\"ses_000102030405060708090a0b0c0d0e0f\"",
            "\"req_000102030405060708090A0B0C0D0E0F\"",
            "\"req_18\"",
            "18",
        ] {
            assert!(serde_json::from_str::<RequestId>(invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn identifier_parser_rejects_noncanonical_text() {
        assert_eq!(
            SessionId::from_str("ses_000102030405060708090A0B0C0D0E0F"),
            Err(IdentifierError::InvalidFormat)
        );
        assert_eq!(
            SessionId::from_str("ses_short"),
            Err(IdentifierError::InvalidLength {
                expected: 36,
                actual: 9,
            })
        );
    }
}
