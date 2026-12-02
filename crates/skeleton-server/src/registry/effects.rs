//! Outputs of server-initiated session changes.

use skeleton_core::{CleanupAction, ClosePlan, Delivery, Departure, Disconnection};

/// The deliveries and cleanup steps of one server-initiated change, for
/// [`SessionRegistry::apply`](super::SessionRegistry::apply).
///
/// Core's maintenance transitions convert with `into()`. Combine several in
/// one critical section with [`Effects::extend`]; their order is kept.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Effects {
    /// Events to publish, in order.
    pub deliveries: Vec<Delivery>,
    /// Ordered cleanup steps, published after every delivery.
    pub cleanup: Vec<CleanupAction>,
}

impl Effects {
    /// Returns whether there is nothing to publish or clean up.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.deliveries.is_empty() && self.cleanup.is_empty()
    }

    /// Appends `other`'s deliveries and cleanup steps after this one's.
    pub fn extend(&mut self, other: impl Into<Self>) {
        let Self {
            deliveries,
            cleanup,
        } = other.into();
        self.deliveries.extend(deliveries);
        self.cleanup.extend(cleanup);
    }
}

impl From<Vec<Delivery>> for Effects {
    /// From `expire_join_requests`, `expire_game_invitations`, and
    /// `expire_games`.
    fn from(deliveries: Vec<Delivery>) -> Self {
        Self {
            deliveries,
            cleanup: Vec::new(),
        }
    }
}

impl From<ClosePlan> for Effects {
    fn from(plan: ClosePlan) -> Self {
        Self {
            deliveries: Vec::new(),
            cleanup: plan.steps,
        }
    }
}

impl From<Option<ClosePlan>> for Effects {
    /// From `expire` and `shut_down`.
    fn from(plan: Option<ClosePlan>) -> Self {
        plan.map(Self::from).unwrap_or_default()
    }
}

impl From<Departure> for Effects {
    fn from(departure: Departure) -> Self {
        let steps = match departure {
            Departure::Left(departure) => departure.steps,
            Departure::SessionClosed(plan) => plan.steps,
        };
        Self {
            deliveries: Vec::new(),
            cleanup: steps,
        }
    }
}

impl From<Vec<Departure>> for Effects {
    /// From `expire_grace_periods`.
    fn from(departures: Vec<Departure>) -> Self {
        let mut effects = Self::default();
        for departure in departures {
            effects.extend(departure);
        }
        effects
    }
}

impl From<Disconnection> for Effects {
    fn from(disconnection: Disconnection) -> Self {
        match disconnection {
            Disconnection::GracePeriod { deliveries, .. }
            | Disconnection::JoinWithdrawn { deliveries, .. } => Self::from(deliveries),
        }
    }
}

impl From<Option<Disconnection>> for Effects {
    /// From `disconnect`.
    fn from(disconnection: Option<Disconnection>) -> Self {
        disconnection.map(Self::from).unwrap_or_default()
    }
}
