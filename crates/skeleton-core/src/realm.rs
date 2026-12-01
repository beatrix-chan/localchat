//! Session realms that keep the LocalChat products isolated.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The product and server boundary within which participants interact.
///
/// Local network sessions and hosted web sessions never share state. Each
/// server serves exactly one realm and rejects requests for the other one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Realm {
    /// A local network session hosted by a LocalChat TUI server.
    LocalNetwork,
    /// A hosted web session served by the LocalChat Web service.
    HostedWeb,
}

impl Realm {
    /// Every realm in declaration order.
    pub const ALL: [Self; 2] = [Self::LocalNetwork, Self::HostedWeb];

    /// Returns the stable wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalNetwork => "local_network",
            Self::HostedWeb => "hosted_web",
        }
    }
}

impl fmt::Display for Realm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::Realm;

    #[test]
    fn realms_use_stable_wire_names() -> Result<(), serde_json::Error> {
        for (realm, wire) in [
            (Realm::LocalNetwork, "local_network"),
            (Realm::HostedWeb, "hosted_web"),
        ] {
            assert_eq!(realm.as_str(), wire);
            assert_eq!(serde_json::to_string(&realm)?, format!("\"{wire}\""));
            assert_eq!(
                serde_json::from_str::<Realm>(&format!("\"{wire}\""))?,
                realm
            );
        }
        assert!(serde_json::from_str::<Realm>("\"local\"").is_err());
        Ok(())
    }
}
