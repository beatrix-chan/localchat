//! File-transfer consent, upload authorization, and terminal cleanup.
//!
//! The acting participant is always the server-verified sender of a command.
//! Only the receiver can accept or reject (before or after accepting), only
//! the sender can upload or send `file.cancel`, and only the receiver can
//! download. Accepting issues a one-time [`UploadToken`] to the sender that
//! expires with the transfer. A refused upload token changes nothing.
//! Every ended transfer is removed from the session at once, and its cleanup
//! steps revoke the authorization, delete the temporary file, and notify the
//! parties still admitted. Nothing here touches files or sockets.

use super::admission::fresh_identifier;
use super::plan::{CleanupAction, Delivery, Recipient};
use super::state::Session;
use crate::protocol::transfer::{
    FileAuthorized, FileReady, FileRequest, FileRequestReceived, FileRequested, RelativeUrlPath,
    Sha256Digest, TransferEvent,
};
use crate::protocol::ServerEvent;
use crate::transfer::{
    validate_file_request, RequestConditions, TransferFailure, TransferOutcome, TransferPolicy,
    TransferState, TransferStatus, UploadAuthorization,
};
use crate::{
    Capability, DomainError, FeatureUnavailable, ParticipantId, RandomError, RandomSource,
    Timestamp, TransferError, TransferId, UploadToken,
};

const UPLOAD_TOKEN_BYTES: usize = 32;

impl Session {
    /// Returns one unfinished transfer.
    #[must_use]
    pub fn transfer(&self, transfer_id: &TransferId) -> Option<&TransferState> {
        self.transfers.get(transfer_id)
    }

    /// Handles `file.request` from `actor`: tells the sender the transfer
    /// identifier and asks only the receiver for consent.
    pub fn request_file(
        &mut self,
        actor: &ParticipantId,
        request: &FileRequest,
        policy: &TransferPolicy,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<Vec<Delivery>, DomainError> {
        self.ensure_active()?;
        self.ensure_participant(actor)?;
        if !self.capabilities.file_transfer {
            return Err(FeatureUnavailable {
                capability: Capability::FileTransfer,
            }
            .into());
        }
        let unfinished = || self.transfers.values().filter(|t| now < t.expires_at());
        let conditions = RequestConditions {
            receiver_connected: self
                .participants
                .get(&request.receiver_id)
                .is_some_and(|receiver| receiver.connection.connection_id().is_some()),
            sender_active: unfinished().filter(|t| t.is_party(actor)).count(),
            receiver_active: unfinished()
                .filter(|t| t.is_party(&request.receiver_id))
                .count(),
            session_active: unfinished().count(),
        };
        let validated = validate_file_request(actor, request, &conditions, policy)?;
        let id = fresh_identifier(random, TransferId::generate, |id| {
            self.transfers.contains_key(id)
        })?;
        let transfer = TransferState::new(id.clone(), self.id.clone(), validated, policy, now);
        let file = transfer.file();
        let deliveries = vec![
            to_participant(
                actor,
                TransferEvent::Requested(FileRequested {
                    transfer_id: id.clone(),
                    receiver_id: transfer.receiver_id().clone(),
                    expires_at: transfer.expires_at(),
                }),
            ),
            to_participant(
                transfer.receiver_id(),
                TransferEvent::RequestReceived(FileRequestReceived {
                    transfer_id: id.clone(),
                    sender_id: actor.clone(),
                    file_name: file.file_name().as_str().to_owned(),
                    content_type: file.content_type().as_str().to_owned(),
                    size_bytes: file.size_bytes(),
                    sha256: file.sha256().copied(),
                    expires_at: transfer.expires_at(),
                }),
            ),
        ];
        self.transfers.insert(id, transfer);
        self.record_activity(now);
        Ok(deliveries)
    }

    /// Handles `file.accept` from the receiver: issues the one-time upload
    /// authorization to the sender.
    pub fn accept_file(
        &mut self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        random: &mut dyn RandomSource,
        now: Timestamp,
    ) -> Result<Vec<Delivery>, DomainError> {
        let transfer = self.requested_from_receiver(actor, transfer_id, now)?;
        let token = generate_upload_token(random)?;
        // Server identifiers are always valid path segments.
        let upload_url = self
            .file_url(transfer_id, "upload")
            .map_err(|_| RandomError::Unavailable)?;
        let expires_at = transfer.expires_at();
        let authorization =
            UploadAuthorization::new(token.clone(), transfer.upload_binding(), expires_at);
        let delivery = to_participant(
            transfer.sender_id(),
            TransferEvent::Authorized(FileAuthorized {
                transfer_id: transfer_id.clone(),
                upload_url,
                upload_token: token,
                expires_at,
            }),
        );
        if let Some(transfer) = self.transfers.get_mut(transfer_id) {
            transfer.status = TransferStatus::UploadAuthorized;
            transfer.upload_authorization = Some(authorization);
        }
        self.record_activity(now);
        Ok(vec![delivery])
    }

    /// Handles `file.reject` from the receiver, deleting the transfer and
    /// notifying the parties.
    ///
    /// An unanswered request ends as rejected. After accepting, the receiver
    /// can still send it until the transfer ends, which cancels the transfer.
    pub fn reject_file(
        &mut self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        now: Timestamp,
    ) -> Result<Vec<CleanupAction>, DomainError> {
        let transfer = self.live_transfer(actor, transfer_id, now)?;
        if transfer.receiver_id() != actor {
            return Err(TransferError::NotAuthorized.into());
        }
        let outcome = if transfer.status() == TransferStatus::Requested {
            TransferOutcome::Rejected
        } else {
            TransferOutcome::Cancelled
        };
        let steps = self.end_transfer(transfer_id, outcome)?;
        self.record_activity(now);
        Ok(steps)
    }

    /// Handles `file.cancel` from the sender.
    pub fn cancel_file(
        &mut self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        now: Timestamp,
    ) -> Result<Vec<CleanupAction>, DomainError> {
        let transfer = self.live_transfer(actor, transfer_id, now)?;
        if transfer.sender_id() != actor {
            return Err(TransferError::NotAuthorized.into());
        }
        let steps = self.end_transfer(transfer_id, TransferOutcome::Cancelled)?;
        self.record_activity(now);
        Ok(steps)
    }

    /// Redeems the upload token presented for `transfer_id`, moving the
    /// transfer to [`TransferStatus::Uploading`].
    ///
    /// A missing, expired, reused, or mismatched token refuses only this
    /// attempt: the transfer, its authorization, and any upload in progress
    /// stay as they are.
    pub fn redeem_upload(
        &mut self,
        transfer_id: &TransferId,
        presented: Option<&UploadToken>,
        now: Timestamp,
    ) -> Result<(), DomainError> {
        self.ensure_active()?;
        let transfer = self
            .transfers
            .get_mut(transfer_id)
            .ok_or(TransferError::Unavailable)?;
        let binding = transfer.upload_binding();
        transfer
            .upload_authorization
            .as_mut()
            .ok_or(TransferError::TokenInvalid)?
            .redeem(presented, &binding, now)?;
        transfer.status = TransferStatus::Uploading { received_bytes: 0 };
        self.record_activity(now);
        Ok(())
    }

    /// Records that the upload passed the server's size and digest checks,
    /// moving the transfer from [`TransferStatus::Uploading`] to
    /// [`TransferStatus::ReadyForDownload`], and returns `file.ready` for the
    /// receiver. `sha256` is the digest the server computed, if any.
    ///
    /// Fails without changing anything when the transfer is unknown,
    /// expired, or not uploading, or when a declared digest exists and
    /// `sha256` does not equal it. Call it only after validation; it performs
    /// no authorization.
    pub fn mark_upload_verified(
        &mut self,
        transfer_id: &TransferId,
        sha256: Option<Sha256Digest>,
        now: Timestamp,
    ) -> Result<Vec<Delivery>, DomainError> {
        self.ensure_active()?;
        let download_url = self
            .file_url(transfer_id, "download")
            .map_err(|_| TransferError::Unavailable)?;
        let transfer = self
            .transfers
            .get_mut(transfer_id)
            .ok_or(TransferError::Unavailable)?;
        if now >= transfer.expires_at() {
            return Err(TransferError::Expired.into());
        }
        if !matches!(transfer.status(), TransferStatus::Uploading { .. }) {
            return Err(TransferError::Unavailable.into());
        }
        let file = transfer.file();
        if file.sha256().is_some() && file.sha256() != sha256.as_ref() {
            return Err(TransferError::HashMismatch.into());
        }
        let delivery = to_participant(
            transfer.receiver_id(),
            TransferEvent::Ready(FileReady {
                transfer_id: transfer_id.clone(),
                download_url,
                file_name: file.file_name().as_str().to_owned(),
                content_type: file.content_type().as_str().to_owned(),
                size_bytes: file.size_bytes(),
                sha256,
            }),
        );
        transfer.status = TransferStatus::ReadyForDownload { sha256 };
        self.record_activity(now);
        Ok(vec![delivery])
    }

    /// Returns the verified transfer `actor` may download. Only the receiver
    /// is authorized.
    ///
    /// Authorizing changes nothing, so the receiver can retry an interrupted
    /// download until the transfer expires. The server ends the transfer as
    /// completed only after sending every byte.
    pub fn authorize_download(
        &self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        now: Timestamp,
    ) -> Result<&TransferState, DomainError> {
        let transfer = self.live_transfer(actor, transfer_id, now)?;
        if transfer.receiver_id() != actor {
            return Err(TransferError::NotAuthorized.into());
        }
        match transfer.status() {
            TransferStatus::ReadyForDownload { .. } => Ok(transfer),
            _ => Err(TransferError::Unavailable.into()),
        }
    }

    /// Ends a transfer with `outcome`, removes it, and returns its cleanup.
    /// Notices go only to parties still admitted.
    ///
    /// This performs no authorization; it is for server-observed results such
    /// as upload failures and completed delivery.
    pub fn end_transfer(
        &mut self,
        transfer_id: &TransferId,
        outcome: TransferOutcome,
    ) -> Result<Vec<CleanupAction>, TransferError> {
        let transfer = self
            .transfers
            .get_mut(transfer_id)
            .ok_or(TransferError::Unavailable)?;
        let mut steps = transfer.terminate(outcome)?.steps;
        self.transfers.remove(transfer_id);
        steps.retain(|step| match step {
            CleanupAction::Notify(delivery) => match &delivery.recipient {
                Recipient::Participant(id) => self.participants.contains_key(id),
                _ => true,
            },
            _ => true,
        });
        Ok(steps)
    }

    /// Expires every transfer whose deadline passed.
    pub fn expire_transfers(&mut self, now: Timestamp) -> Vec<CleanupAction> {
        self.end_transfers(|transfer| {
            (now >= transfer.expires_at()).then_some(TransferOutcome::Expired)
        })
    }

    /// Ends every transfer a departed participant sends or receives.
    pub(super) fn release_transfers(
        &mut self,
        participant_id: &ParticipantId,
        now: Timestamp,
    ) -> Vec<CleanupAction> {
        self.end_transfers(|transfer| {
            transfer.is_party(participant_id).then(|| {
                if now >= transfer.expires_at() {
                    TransferOutcome::Expired
                } else {
                    TransferOutcome::Failed(TransferFailure::ParticipantLeft)
                }
            })
        })
    }

    /// Ends every transfer for which `outcome` returns one.
    pub(super) fn end_transfers(
        &mut self,
        outcome: impl Fn(&TransferState) -> Option<TransferOutcome>,
    ) -> Vec<CleanupAction> {
        let ending: Vec<(TransferId, TransferOutcome)> = self
            .transfers
            .values()
            .filter_map(|t| outcome(t).map(|outcome| (t.id().clone(), outcome)))
            .collect();
        ending
            .into_iter()
            // Cancelled, expired, and failed apply to every unfinished status.
            .flat_map(|(id, outcome)| self.end_transfer(&id, outcome).unwrap_or_default())
            .collect()
    }

    /// Returns an unexpired transfer `actor` is a party to.
    fn live_transfer(
        &self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        now: Timestamp,
    ) -> Result<&TransferState, DomainError> {
        self.ensure_active()?;
        self.ensure_participant(actor)?;
        let transfer = self
            .transfers
            .get(transfer_id)
            .ok_or(TransferError::Unavailable)?;
        if !transfer.is_party(actor) {
            Err(TransferError::NotAuthorized.into())
        } else if now >= transfer.expires_at() {
            Err(TransferError::Expired.into())
        } else {
            Ok(transfer)
        }
    }

    /// Builds the origin-relative `upload` or `download` path of a transfer.
    fn file_url(
        &self,
        transfer_id: &TransferId,
        action: &str,
    ) -> Result<RelativeUrlPath, crate::protocol::transfer::InvalidRelativeUrlPath> {
        RelativeUrlPath::parse(format!(
            "/api/sessions/{}/files/{}/{action}",
            self.id.as_str(),
            transfer_id.as_str()
        ))
    }

    /// Returns a transfer still awaiting `actor`'s consent.
    fn requested_from_receiver(
        &self,
        actor: &ParticipantId,
        transfer_id: &TransferId,
        now: Timestamp,
    ) -> Result<&TransferState, DomainError> {
        let transfer = self.live_transfer(actor, transfer_id, now)?;
        if transfer.receiver_id() != actor {
            Err(TransferError::NotAuthorized.into())
        } else if transfer.status() != TransferStatus::Requested {
            Err(TransferError::Unavailable.into())
        } else {
            Ok(transfer)
        }
    }
}

fn to_participant(participant_id: &ParticipantId, event: TransferEvent) -> Delivery {
    Delivery::broadcast(
        Recipient::Participant(participant_id.clone()),
        ServerEvent::Transfer(event),
    )
}

/// Generates an upload token: 256 random bits as lowercase hex.
fn generate_upload_token(random: &mut dyn RandomSource) -> Result<UploadToken, RandomError> {
    let mut bytes = [0_u8; UPLOAD_TOKEN_BYTES];
    random.fill_bytes(&mut bytes)?;
    let encoded: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    // Sixty-four hex digits always satisfy `UploadToken::new`.
    UploadToken::new(encoded).map_err(|_| RandomError::Unavailable)
}
