//! Presentation data that distinguishes participants who share a display name.
//!
//! Duplicate display names are valid. Clients show a short suffix taken from
//! the server-generated participant ID beside every duplicate, so people can
//! tell participants apart without the name ever acting as an identity.

use super::name::DisplayName;
use crate::ParticipantId;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The shortest participant-ID suffix shown beside a duplicate display name.
pub const MIN_PARTICIPANT_SUFFIX_CHARS: usize = 4;

/// A participant's display name with optional duplicate disambiguation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParticipantLabel {
    participant_id: ParticipantId,
    display_name: DisplayName,
    id_suffix: Option<String>,
}

impl ParticipantLabel {
    /// Returns the participant ID that identifies this participant.
    #[must_use]
    pub const fn participant_id(&self) -> &ParticipantId {
        &self.participant_id
    }

    /// Returns the participant's public display name.
    #[must_use]
    pub const fn display_name(&self) -> &DisplayName {
        &self.display_name
    }

    /// Returns the participant-ID characters to show beside the name, present
    /// only when another participant in the same list shares the name.
    #[must_use]
    pub fn id_suffix(&self) -> Option<&str> {
        self.id_suffix.as_deref()
    }
}

impl fmt::Display for ParticipantLabel {
    /// Formats as `name` or, for a duplicate, `name #suffix`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.id_suffix {
            Some(suffix) => write!(formatter, "{} #{suffix}", self.display_name),
            None => fmt::Display::fmt(&self.display_name, formatter),
        }
    }
}

/// Builds presentation labels for the participants of one session.
///
/// Labels keep the input order. Every participant whose display name appears
/// more than once receives a suffix of its participant-ID digits. The suffix
/// starts at [`MIN_PARTICIPANT_SUFFIX_CHARS`] characters and grows until all
/// participants sharing that name have distinct suffixes.
pub fn label_participants<'a, I>(participants: I) -> Vec<ParticipantLabel>
where
    I: IntoIterator<Item = (&'a ParticipantId, &'a DisplayName)>,
{
    let entries: Vec<(&'a ParticipantId, &'a DisplayName)> = participants.into_iter().collect();

    let mut digits_by_name: BTreeMap<&'a DisplayName, Vec<&'a str>> = BTreeMap::new();
    for &(participant_id, display_name) in &entries {
        digits_by_name
            .entry(display_name)
            .or_default()
            .push(id_digits(participant_id));
    }

    let suffix_lengths: BTreeMap<&'a DisplayName, usize> = digits_by_name
        .into_iter()
        .filter(|(_, digits)| digits.len() > 1)
        .map(|(display_name, digits)| (display_name, distinguishing_length(&digits)))
        .collect();

    entries
        .into_iter()
        .map(|(participant_id, display_name)| ParticipantLabel {
            participant_id: participant_id.clone(),
            display_name: display_name.clone(),
            id_suffix: suffix_lengths
                .get(display_name)
                .map(|&length| leading(id_digits(participant_id), length).to_owned()),
        })
        .collect()
}

/// Returns the participant ID without its type prefix.
fn id_digits(participant_id: &ParticipantId) -> &str {
    let id = participant_id.as_str();
    id.split_once('_').map_or(id, |(_, digits)| digits)
}

fn leading(digits: &str, length: usize) -> &str {
    digits.get(..length).unwrap_or(digits)
}

/// Returns the shortest suffix length that separates every entry in `digits`,
/// or the full length when entries are identical.
fn distinguishing_length(digits: &[&str]) -> usize {
    let full = digits.iter().map(|value| value.len()).max().unwrap_or(0);
    (MIN_PARTICIPANT_SUFFIX_CHARS..full)
        .find(|&length| {
            let distinct: BTreeSet<&str> =
                digits.iter().map(|value| leading(value, length)).collect();
            distinct.len() == digits.len()
        })
        .unwrap_or(full)
}

#[cfg(test)]
mod tests {
    use super::{label_participants, ParticipantLabel, MIN_PARTICIPANT_SUFFIX_CHARS};
    use crate::identity::{validate_display_name, DisplayName, NamePolicy};
    use crate::ParticipantId;
    use std::error::Error;

    fn participant(digits: &str) -> Result<ParticipantId, Box<dyn Error>> {
        Ok(ParticipantId::parse(format!("par_{digits}"))?)
    }

    fn name(raw: &str) -> Result<DisplayName, Box<dyn Error>> {
        Ok(validate_display_name(raw, &NamePolicy::DEFAULT)?)
    }

    fn rendered(labels: &[ParticipantLabel]) -> Vec<String> {
        labels.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn unique_names_have_no_suffix_and_keep_input_order() -> Result<(), Box<dyn Error>> {
        let first = participant("ffff0000000000000000000000000000")?;
        let second = participant("0000ffff000000000000000000000000")?;
        let (otter, fox) = (name("brave-otter-42")?, name("calm-fox-07")?);

        let labels = label_participants([(&first, &otter), (&second, &fox)]);
        assert_eq!(rendered(&labels), ["brave-otter-42", "calm-fox-07"]);
        assert!(labels.iter().all(|label| label.id_suffix().is_none()));
        assert_eq!(
            labels.first().map(ParticipantLabel::participant_id),
            Some(&first)
        );
        Ok(())
    }

    #[test]
    fn every_duplicate_shows_a_participant_id_suffix() -> Result<(), Box<dyn Error>> {
        let first = participant("a1b2c3d4000000000000000000000000")?;
        let second = participant("9f8e7d6c000000000000000000000000")?;
        let third = participant("00112233445566778899aabbccddeeff")?;
        let (shared, other) = (name("brave-otter-42")?, name("calm-fox-07")?);

        let labels = label_participants([(&first, &shared), (&third, &other), (&second, &shared)]);
        assert_eq!(
            rendered(&labels),
            [
                "brave-otter-42 #a1b2",
                "calm-fox-07",
                "brave-otter-42 #9f8e"
            ]
        );
        for label in &labels {
            if let Some(suffix) = label.id_suffix() {
                assert_eq!(suffix.len(), MIN_PARTICIPANT_SUFFIX_CHARS);
                assert!(label.participant_id().as_str().contains(suffix));
                assert_eq!(label.display_name(), &shared);
            }
        }
        Ok(())
    }

    #[test]
    fn suffixes_grow_until_duplicates_are_distinct() -> Result<(), Box<dyn Error>> {
        let first = participant("0123456789abcdef0000000000000000")?;
        let second = participant("01234567ffffffff0000000000000000")?;
        let third = participant("abcdef00000000000000000000000000")?;
        let shared = name("swift-penguin-83")?;

        let labels = label_participants([(&first, &shared), (&second, &shared), (&third, &shared)]);
        assert_eq!(
            rendered(&labels),
            [
                "swift-penguin-83 #012345678",
                "swift-penguin-83 #01234567f",
                "swift-penguin-83 #abcdef000",
            ]
        );
        Ok(())
    }

    #[test]
    fn repeated_entries_for_one_participant_fall_back_to_the_full_id() -> Result<(), Box<dyn Error>>
    {
        let only = participant("00112233445566778899aabbccddeeff")?;
        let shared = name("curious-tiger-19")?;

        let labels = label_participants([(&only, &shared), (&only, &shared)]);
        for label in &labels {
            assert_eq!(label.id_suffix(), Some("00112233445566778899aabbccddeeff"));
        }
        assert!(label_participants(std::iter::empty()).is_empty());
        Ok(())
    }
}
