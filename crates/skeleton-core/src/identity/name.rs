//! Display-name policy, validation, sanitization, and generation.
//!
//! Display names are public, non-authenticating labels. They never decide
//! authorization, ownership, game turns, or file-transfer identity; those use
//! [`ParticipantId`](crate::ParticipantId). Every function here is pure apart
//! from the injected [`RandomSource`], so clients can call it before the first
//! session action and servers can revalidate submitted names.

use super::adjectives::ADJECTIVES;
use super::animals::ANIMALS;
use crate::{RandomError, RandomSource};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use thiserror::Error;

/// The default maximum display-name length in bytes.
pub const DEFAULT_DISPLAY_NAME_MAX_BYTES: usize = 32;

/// The largest maximum length any [`NamePolicy`] may configure, in bytes.
///
/// Deserialized display names are bounded by this limit. Servers then apply
/// their configured policy with [`NamePolicy::check`].
pub const DISPLAY_NAME_MAX_BYTES_LIMIT: usize = 64;

/// The two hyphens in `<adjective>-<animal>-<number>`.
const GENERATED_SEPARATOR_BYTES: usize = 2;
/// The two decimal digits of the generated suffix, `00` through `99`.
const GENERATED_SUFFIX_DIGITS: usize = 2;
/// The number of distinct generated suffixes.
const GENERATED_SUFFIX_VALUES: usize = 100;

/// The longest name [`generate_display_name`] can produce, in bytes.
///
/// This is also the smallest maximum length a [`NamePolicy`] may configure,
/// so every generated name passes validation under every policy.
pub const GENERATED_DISPLAY_NAME_MAX_BYTES: usize = longest_word(ADJECTIVES)
    + longest_word(ANIMALS)
    + GENERATED_SEPARATOR_BYTES
    + GENERATED_SUFFIX_DIGITS;

/// Characters that delimit or need escaping in URLs: RFC 3986 reserved
/// characters, `%`, and ASCII characters that are unsafe in URLs.
const URL_DELIMITERS: &str = ":/?#[]@!$&'()*+,;=%\"<>\\^`{|}";

/// The number of values one random byte can take.
const BYTE_VALUES: usize = 256;

/// The maximum number of rejected bytes before sampling gives up.
///
/// Each draw rejects fewer than half of all byte values, so a working secure
/// source exhausts this budget with probability below 2^-64.
const MAX_SAMPLING_ATTEMPTS: usize = 64;

const _: () = assert!(
    is_curated_list(ADJECTIVES),
    "adjectives must be sorted, unique, non-empty lowercase ASCII words"
);
const _: () = assert!(
    is_curated_list(ANIMALS),
    "animals must be sorted, unique, non-empty lowercase ASCII words"
);
const _: () = assert!(GENERATED_DISPLAY_NAME_MAX_BYTES <= DEFAULT_DISPLAY_NAME_MAX_BYTES);
const _: () = assert!(DEFAULT_DISPLAY_NAME_MAX_BYTES <= DISPLAY_NAME_MAX_BYTES_LIMIT);
const _: () = assert!(GENERATED_SUFFIX_VALUES <= BYTE_VALUES);

/// A validated public display name.
///
/// The value is non-empty, contains only lowercase ASCII letters, digits, and
/// hyphens, and is at most [`DISPLAY_NAME_MAX_BYTES_LIMIT`] bytes. Duplicate
/// names are valid; use [`label_participants`](super::label_participants) to
/// distinguish participants who share one.
#[derive(Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DisplayName(String);

impl DisplayName {
    /// Returns the display name text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns whether the name has the generated
    /// `<adjective>-<animal>-<two-digit-number>` form with curated words.
    #[must_use]
    pub fn is_generated_format(&self) -> bool {
        let mut segments = self.0.splitn(3, '-');
        match (segments.next(), segments.next(), segments.next()) {
            (Some(adjective), Some(animal), Some(number)) => {
                ADJECTIVES.binary_search(&adjective).is_ok()
                    && ANIMALS.binary_search(&animal).is_ok()
                    && number.len() == GENERATED_SUFFIX_DIGITS
                    && number.bytes().all(|byte| byte.is_ascii_digit())
            }
            _ => false,
        }
    }
}

impl AsRef<str> for DisplayName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for DisplayName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl fmt::Debug for DisplayName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("DisplayName")
            .field(&self.as_str())
            .finish()
    }
}

impl Serialize for DisplayName {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DisplayName {
    /// Accepts any name valid under [`DISPLAY_NAME_MAX_BYTES_LIMIT`]; apply the
    /// configured limit afterwards with [`NamePolicy::check`].
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(DisplayNameVisitor)
    }
}

struct DisplayNameVisitor;

impl de::Visitor<'_> for DisplayNameVisitor {
    type Value = DisplayName;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a display name of lowercase ASCII letters, digits, and hyphens")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        validate_display_name(value, &NamePolicy::WIDEST).map_err(E::custom)
    }
}

/// The configured display-name length policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NamePolicy {
    max_bytes: usize,
}

impl NamePolicy {
    /// The policy with [`DEFAULT_DISPLAY_NAME_MAX_BYTES`].
    pub const DEFAULT: Self = Self {
        max_bytes: DEFAULT_DISPLAY_NAME_MAX_BYTES,
    };

    /// The most permissive policy, used to bound deserialized names.
    const WIDEST: Self = Self {
        max_bytes: DISPLAY_NAME_MAX_BYTES_LIMIT,
    };

    /// Creates a policy with a maximum length in bytes.
    ///
    /// The limit must be at least [`GENERATED_DISPLAY_NAME_MAX_BYTES`], so
    /// generated names always pass, and at most
    /// [`DISPLAY_NAME_MAX_BYTES_LIMIT`].
    pub fn new(max_bytes: usize) -> Result<Self, NamePolicyError> {
        if (GENERATED_DISPLAY_NAME_MAX_BYTES..=DISPLAY_NAME_MAX_BYTES_LIMIT).contains(&max_bytes) {
            Ok(Self { max_bytes })
        } else {
            Err(NamePolicyError::MaxBytesOutOfRange {
                min: GENERATED_DISPLAY_NAME_MAX_BYTES,
                max: DISPLAY_NAME_MAX_BYTES_LIMIT,
            })
        }
    }

    /// Returns the maximum display-name length in bytes.
    #[must_use]
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Revalidates an already typed name, such as a deserialized one, against
    /// this policy's length limit.
    pub fn check(&self, name: &DisplayName) -> Result<(), NameError> {
        check_length(name.as_str().len(), self.max_bytes)
    }
}

impl Default for NamePolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// An invalid display-name length policy.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum NamePolicyError {
    /// The configured maximum length is outside the supported range.
    #[error("display name byte limit must be between {min} and {max}")]
    MaxBytesOutOfRange {
        /// The smallest supported maximum length in bytes.
        min: usize,
        /// The largest supported maximum length in bytes.
        max: usize,
    },
}

/// The kind of character that made a display name invalid.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum InvalidCharacterClass {
    /// ASCII or Unicode whitespace.
    Whitespace,
    /// An ASCII or Unicode control character.
    Control,
    /// An uppercase ASCII letter.
    Uppercase,
    /// A URL delimiter or URL-unsafe ASCII character, such as `/`, `@`, or `%`.
    UrlDelimiter,
    /// Any other non-ASCII character, including emoji.
    NonAscii,
    /// Other ASCII punctuation: `_`, `.`, or `~`.
    Punctuation,
}

impl InvalidCharacterClass {
    /// Returns a stable diagnostic label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Whitespace => "whitespace",
            Self::Control => "control_character",
            Self::Uppercase => "uppercase_letter",
            Self::UrlDelimiter => "url_delimiter",
            Self::NonAscii => "non_ascii",
            Self::Punctuation => "punctuation",
        }
    }
}

impl fmt::Display for InvalidCharacterClass {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Display-name validation and generation failures.
///
/// Messages never include the submitted text. Validation failures convert to
/// [`IdentityError::InvalidDisplayName`](crate::IdentityError::InvalidDisplayName)
/// when turned into a [`DomainError`](crate::DomainError).
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum NameError {
    /// The display name is empty.
    #[error("display name is empty")]
    Empty,
    /// The display name exceeds the policy's byte limit.
    #[error("display name is {actual_bytes} bytes, exceeding the {max_bytes}-byte limit")]
    TooLong {
        /// The policy's maximum length in bytes.
        max_bytes: usize,
        /// The submitted length in bytes.
        actual_bytes: usize,
    },
    /// The display name contains a character outside `a-z`, `0-9`, and `-`.
    #[error("display name contains {class} at byte {byte_offset}")]
    InvalidCharacter {
        /// The kind of the first invalid character.
        class: InvalidCharacterClass,
        /// The byte offset of the first invalid character.
        byte_offset: usize,
    },
    /// The secure random source failed while generating a name.
    #[error("secure random source failed")]
    RandomSource(#[from] RandomError),
}

/// Validates a submitted display name without modifying it.
///
/// Accepts exactly the non-empty values of at most `policy.max_bytes()` bytes
/// that contain only lowercase ASCII letters, digits, and hyphens. The length
/// is checked before the text is scanned or copied.
pub fn validate_display_name(raw: &str, policy: &NamePolicy) -> Result<DisplayName, NameError> {
    check_length(raw.len(), policy.max_bytes)?;
    if let Some((byte_offset, class)) = first_invalid_character(raw) {
        return Err(NameError::InvalidCharacter { class, byte_offset });
    }
    Ok(DisplayName(raw.to_owned()))
}

/// Converts free-form client input into a valid display-name suggestion.
///
/// Uppercase ASCII letters become lowercase. Whitespace, `-`, `_`, and `.`
/// runs become one hyphen between kept characters. Every other character is
/// dropped, and the result is truncated to the policy limit without a trailing
/// hyphen. Clients use this before sending a name; servers must call
/// [`validate_display_name`], which rejects rather than rewrites input.
pub fn sanitize_display_name(raw: &str, policy: &NamePolicy) -> Result<DisplayName, NameError> {
    let max_bytes = policy.max_bytes;
    let mut sanitized = String::with_capacity(max_bytes);
    let mut separator_pending = false;

    for character in raw.chars() {
        let kept = match character {
            'a'..='z' | '0'..='9' => character,
            'A'..='Z' => character.to_ascii_lowercase(),
            '-' | '_' | '.' => {
                separator_pending = true;
                continue;
            }
            _ if character.is_whitespace() => {
                separator_pending = true;
                continue;
            }
            _ => continue,
        };

        let separator = separator_pending && !sanitized.is_empty();
        let needed = if separator { 2 } else { 1 };
        if sanitized.len() + needed > max_bytes {
            break;
        }
        if separator {
            sanitized.push('-');
        }
        sanitized.push(kept);
        separator_pending = false;
    }

    if sanitized.is_empty() {
        return Err(NameError::Empty);
    }
    Ok(DisplayName(sanitized))
}

/// Generates a `<adjective>-<animal>-<two-digit-number>` display name.
///
/// The adjective, animal, and number `00` through `99` are each drawn without
/// bias from `random`, in that order. No personal, account, device, or
/// hardware information is used. Production callers must supply a
/// cryptographically secure source.
pub fn generate_display_name(random: &mut dyn RandomSource) -> Result<DisplayName, NameError> {
    let adjective = pick_word(random, ADJECTIVES)?;
    let animal = pick_word(random, ANIMALS)?;
    let number = uniform_index(random, GENERATED_SUFFIX_VALUES)?;
    Ok(DisplayName(format!("{adjective}-{animal}-{number:02}")))
}

/// The display name a client offers before its first session action.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InitialDisplayName {
    /// A valid name restored from product-local storage.
    Preserved(DisplayName),
    /// A newly generated name, because no valid name was preserved.
    Generated(DisplayName),
}

impl InitialDisplayName {
    /// Returns the offered display name.
    #[must_use]
    pub const fn name(&self) -> &DisplayName {
        match self {
            Self::Preserved(name) | Self::Generated(name) => name,
        }
    }

    /// Consumes the value and returns the offered display name.
    #[must_use]
    pub fn into_name(self) -> DisplayName {
        match self {
            Self::Preserved(name) | Self::Generated(name) => name,
        }
    }
}

/// Chooses the display name to offer at startup.
///
/// A preserved name is reused when it is valid under `policy`. A missing or
/// invalid preserved name, for example one edited outside the product, is
/// replaced by a generated name.
pub fn initial_display_name(
    preserved: Option<&str>,
    policy: &NamePolicy,
    random: &mut dyn RandomSource,
) -> Result<InitialDisplayName, NameError> {
    if let Some(name) = preserved.and_then(|raw| validate_display_name(raw, policy).ok()) {
        return Ok(InitialDisplayName::Preserved(name));
    }
    generate_display_name(random).map(InitialDisplayName::Generated)
}

fn check_length(length: usize, max_bytes: usize) -> Result<(), NameError> {
    if length == 0 {
        return Err(NameError::Empty);
    }
    if length > max_bytes {
        return Err(NameError::TooLong {
            max_bytes,
            actual_bytes: length,
        });
    }
    Ok(())
}

fn first_invalid_character(raw: &str) -> Option<(usize, InvalidCharacterClass)> {
    raw.char_indices()
        .find_map(|(offset, character)| classify(character).map(|class| (offset, class)))
}

fn classify(character: char) -> Option<InvalidCharacterClass> {
    match character {
        'a'..='z' | '0'..='9' | '-' => None,
        _ if character.is_whitespace() => Some(InvalidCharacterClass::Whitespace),
        _ if character.is_control() => Some(InvalidCharacterClass::Control),
        'A'..='Z' => Some(InvalidCharacterClass::Uppercase),
        _ if URL_DELIMITERS.contains(character) => Some(InvalidCharacterClass::UrlDelimiter),
        _ if !character.is_ascii() => Some(InvalidCharacterClass::NonAscii),
        _ => Some(InvalidCharacterClass::Punctuation),
    }
}

fn pick_word(
    random: &mut dyn RandomSource,
    words: &'static [&'static str],
) -> Result<&'static str, NameError> {
    let index = uniform_index(random, words.len())?;
    words
        .get(index)
        .copied()
        .ok_or(NameError::RandomSource(RandomError::Unavailable))
}

/// Draws an unbiased index below `bound` by rejection sampling single bytes.
///
/// Callers pass a `bound` from 1 through 256; compile-time assertions cover
/// every call site. Any other bound reports an unavailable source instead of
/// panicking.
fn uniform_index(random: &mut dyn RandomSource, bound: usize) -> Result<usize, RandomError> {
    let accepted = BYTE_VALUES
        .checked_rem(bound)
        .map_or(0, |remainder| BYTE_VALUES - remainder);
    if accepted == 0 {
        return Err(RandomError::Unavailable);
    }

    for _ in 0..MAX_SAMPLING_ATTEMPTS {
        let mut byte = [0_u8; 1];
        random.fill_bytes(&mut byte)?;
        let [value] = byte;
        let value = usize::from(value);
        if value < accepted {
            return Ok(value % bound);
        }
    }
    Err(RandomError::Unavailable)
}

const fn is_curated_word(word: &str) -> bool {
    let bytes = word.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_lowercase() {
            return false;
        }
        index += 1;
    }
    true
}

const fn precedes(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut index = 0;
    while index < left.len() && index < right.len() {
        if left[index] != right[index] {
            return left[index] < right[index];
        }
        index += 1;
    }
    left.len() < right.len()
}

const fn is_curated_list(words: &[&str]) -> bool {
    if words.is_empty() || words.len() > BYTE_VALUES {
        return false;
    }
    let mut index = 0;
    while index < words.len() {
        if !is_curated_word(words[index]) {
            return false;
        }
        if index > 0 && !precedes(words[index - 1], words[index]) {
            return false;
        }
        index += 1;
    }
    true
}

const fn longest_word(words: &[&str]) -> usize {
    let mut longest = 0;
    let mut index = 0;
    while index < words.len() {
        if words[index].len() > longest {
            longest = words[index].len();
        }
        index += 1;
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::{
        generate_display_name, initial_display_name, sanitize_display_name, validate_display_name,
        DisplayName, InitialDisplayName, InvalidCharacterClass, NameError, NamePolicy,
        NamePolicyError, ADJECTIVES, ANIMALS, DEFAULT_DISPLAY_NAME_MAX_BYTES,
        DISPLAY_NAME_MAX_BYTES_LIMIT, GENERATED_DISPLAY_NAME_MAX_BYTES,
    };
    use crate::{DeterministicRandomSource, DomainError, ErrorCode, RandomError};
    use std::error::Error;

    fn index_of(words: &[&str], word: &str) -> Result<u8, Box<dyn Error>> {
        let index = words
            .binary_search(&word)
            .map_err(|_| format!("{word} is not curated"))?;
        Ok(u8::try_from(index)?)
    }

    fn validate(raw: &str) -> Result<DisplayName, NameError> {
        validate_display_name(raw, &NamePolicy::DEFAULT)
    }

    fn invalid(class: InvalidCharacterClass, byte_offset: usize) -> Result<DisplayName, NameError> {
        Err(NameError::InvalidCharacter { class, byte_offset })
    }

    #[test]
    fn generation_follows_byte_order_and_preserves_leading_zeroes() {
        let mut random = DeterministicRandomSource::new([0, 0, 7]);
        let name = generate_display_name(&mut random).map(|name| name.as_str().to_owned());
        assert_eq!(name, Ok("bold-alpaca-07".to_owned()));
        assert_eq!(random.remaining(), 0);

        for (byte, expected) in [(0, "00"), (9, "09"), (99, "99"), (100, "00"), (199, "99")] {
            let mut random = DeterministicRandomSource::new([0, 0, byte]);
            let name = generate_display_name(&mut random).map(|name| name.as_str().to_owned());
            assert_eq!(name, Ok(format!("bold-alpaca-{expected}")));
        }
    }

    #[test]
    fn generation_rejects_biased_bytes_for_the_number() {
        // 200 and 255 fall outside the unbiased range for 100 values.
        let mut random = DeterministicRandomSource::new([1, 2, 200, 255, 142]);
        let name = generate_display_name(&mut random).map(|name| name.as_str().to_owned());
        assert_eq!(name, Ok("brave-bison-42".to_owned()));
        assert_eq!(random.position(), 5);
    }

    #[test]
    fn generation_produces_the_documented_examples() -> Result<(), Box<dyn Error>> {
        for (adjective, animal, number) in [
            ("brave", "otter", 42),
            ("calm", "fox", 7),
            ("swift", "penguin", 83),
            ("curious", "tiger", 19),
        ] {
            let bytes = [
                index_of(ADJECTIVES, adjective)?,
                index_of(ANIMALS, animal)?,
                number,
            ];
            let name = generate_display_name(&mut DeterministicRandomSource::new(bytes))?;
            assert_eq!(name.as_str(), format!("{adjective}-{animal}-{number:02}"));
            assert!(name.is_generated_format());
        }
        Ok(())
    }

    #[test]
    fn every_curated_combination_passes_default_validation() -> Result<(), Box<dyn Error>> {
        for adjective in 0..ADJECTIVES.len() {
            for animal in 0..ANIMALS.len() {
                let bytes = [u8::try_from(adjective)?, u8::try_from(animal)?, 99];
                let name = generate_display_name(&mut DeterministicRandomSource::new(bytes))?;
                assert!(name.as_str().len() <= GENERATED_DISPLAY_NAME_MAX_BYTES);
                assert_eq!(validate(name.as_str()), Ok(name.clone()));
                assert!(name.is_generated_format());
            }
        }
        Ok(())
    }

    #[test]
    fn generation_reports_random_source_failures() {
        let mut exhausted = DeterministicRandomSource::new([0, 0]);
        assert_eq!(
            generate_display_name(&mut exhausted),
            Err(NameError::RandomSource(RandomError::Exhausted {
                requested: 1,
                remaining: 0,
            }))
        );

        let mut always_rejected: Vec<u8> = vec![0, 0];
        always_rejected.extend([255; 64]);
        assert_eq!(
            generate_display_name(&mut DeterministicRandomSource::new(always_rejected)),
            Err(NameError::RandomSource(RandomError::Unavailable))
        );
    }

    #[test]
    fn validation_accepts_lowercase_letters_digits_and_hyphens() {
        let at_limit = "a".repeat(DEFAULT_DISPLAY_NAME_MAX_BYTES);
        for valid in [
            "brave-otter-42",
            "a",
            "7",
            "-",
            "my-name-2",
            at_limit.as_str(),
        ] {
            assert_eq!(
                validate(valid).map(|name| name.as_str().to_owned()),
                Ok(valid.to_owned())
            );
        }
    }

    #[test]
    fn validation_rejects_empty_and_overlong_names_by_bytes() {
        assert_eq!(validate(""), Err(NameError::Empty));
        assert_eq!(
            validate(&"a".repeat(DEFAULT_DISPLAY_NAME_MAX_BYTES + 1)),
            Err(NameError::TooLong {
                max_bytes: DEFAULT_DISPLAY_NAME_MAX_BYTES,
                actual_bytes: DEFAULT_DISPLAY_NAME_MAX_BYTES + 1,
            })
        );
        // Length is checked before characters: 17 two-byte characters.
        assert_eq!(
            validate(&"é".repeat(17)),
            Err(NameError::TooLong {
                max_bytes: DEFAULT_DISPLAY_NAME_MAX_BYTES,
                actual_bytes: 34,
            })
        );
        assert_eq!(
            validate(&"é".repeat(16)),
            invalid(InvalidCharacterClass::NonAscii, 0)
        );
    }

    #[test]
    fn validation_classifies_the_first_invalid_character() {
        use InvalidCharacterClass::{
            Control, NonAscii, Punctuation, Uppercase, UrlDelimiter, Whitespace,
        };
        let cases = [
            (" brave", Whitespace, 0),
            ("brave otter", Whitespace, 5),
            ("brave\totter", Whitespace, 5),
            ("brave\u{00a0}otter", Whitespace, 5),
            ("brave\u{0007}", Control, 5),
            ("brave\u{009b}", Control, 5),
            ("Brave-otter", Uppercase, 0),
            ("otter-\u{1f9a6}", NonAscii, 6),
            ("otter\u{200b}", NonAscii, 5),
            ("brave_otter", Punctuation, 5),
            ("brave.otter", Punctuation, 5),
            ("brave~otter", Punctuation, 5),
            ("otter\u{1f9a6} bad", NonAscii, 5),
        ];
        for (raw, class, offset) in cases {
            assert_eq!(validate(raw), invalid(class, offset), "{raw:?}");
        }

        for delimiter in ":/?#[]@!$&'()*+,;=%\"<>\\^`{|}".chars() {
            let raw = format!("otter{delimiter}42");
            assert_eq!(validate(&raw), invalid(UrlDelimiter, 5), "{raw:?}");
        }
    }

    #[test]
    fn policies_are_bounded_so_generated_names_always_validate() {
        let out_of_range = Err(NamePolicyError::MaxBytesOutOfRange {
            min: GENERATED_DISPLAY_NAME_MAX_BYTES,
            max: DISPLAY_NAME_MAX_BYTES_LIMIT,
        });
        assert_eq!(NamePolicy::new(0), out_of_range);
        assert_eq!(
            NamePolicy::new(GENERATED_DISPLAY_NAME_MAX_BYTES - 1),
            out_of_range
        );
        assert_eq!(
            NamePolicy::new(DISPLAY_NAME_MAX_BYTES_LIMIT + 1),
            out_of_range
        );
        assert_eq!(
            NamePolicy::new(GENERATED_DISPLAY_NAME_MAX_BYTES).map(|policy| policy.max_bytes()),
            Ok(GENERATED_DISPLAY_NAME_MAX_BYTES)
        );
        assert_eq!(NamePolicy::default(), NamePolicy::DEFAULT);
        assert_eq!(
            NamePolicy::DEFAULT.max_bytes(),
            DEFAULT_DISPLAY_NAME_MAX_BYTES
        );
    }

    #[test]
    fn configured_policy_limits_validation_and_revalidation() -> Result<(), Box<dyn Error>> {
        let narrow = NamePolicy::new(GENERATED_DISPLAY_NAME_MAX_BYTES)?;
        let long = "a".repeat(GENERATED_DISPLAY_NAME_MAX_BYTES + 1);
        let too_long = Err(NameError::TooLong {
            max_bytes: GENERATED_DISPLAY_NAME_MAX_BYTES,
            actual_bytes: GENERATED_DISPLAY_NAME_MAX_BYTES + 1,
        });

        assert_eq!(validate_display_name(&long, &narrow), too_long);
        let accepted = validate(&long)?;
        assert_eq!(narrow.check(&accepted), too_long.map(|_: DisplayName| ()));
        assert_eq!(NamePolicy::DEFAULT.check(&accepted), Ok(()));
        Ok(())
    }

    #[test]
    fn sanitization_rewrites_free_form_input_into_valid_names() {
        let cases = [
            ("brave-otter-42", "brave-otter-42"),
            ("  Brave Otter 42  ", "brave-otter-42"),
            ("John.Doe_99", "john-doe-99"),
            ("--a---b--", "a-b"),
            ("\u{1f9a6} otter!!", "otter"),
            ("caf\u{e9}-fox", "caf-fox"),
            ("tab\tand\nnewline", "tab-and-newline"),
        ];
        for (raw, expected) in cases {
            let sanitized = sanitize_display_name(raw, &NamePolicy::DEFAULT);
            assert_eq!(
                sanitized.as_ref().map(DisplayName::as_str),
                Ok(expected),
                "{raw:?}"
            );
            let revalidated = sanitized.and_then(|name| validate(name.as_str()));
            assert!(revalidated.is_ok(), "{raw:?}");
        }

        for empty in ["", "   ", "\u{1f9a6}!!", "---"] {
            assert_eq!(
                sanitize_display_name(empty, &NamePolicy::DEFAULT),
                Err(NameError::Empty)
            );
        }
    }

    #[test]
    fn sanitization_truncates_without_a_trailing_hyphen() -> Result<(), Box<dyn Error>> {
        let long = sanitize_display_name(&"x".repeat(100), &NamePolicy::DEFAULT)?;
        assert_eq!(long.as_str().len(), DEFAULT_DISPLAY_NAME_MAX_BYTES);

        let policy = NamePolicy::new(GENERATED_DISPLAY_NAME_MAX_BYTES)?;
        let words = format!("{} b", "a".repeat(GENERATED_DISPLAY_NAME_MAX_BYTES - 1));
        let truncated = sanitize_display_name(&words, &policy)?;
        assert_eq!(
            truncated.as_str(),
            "a".repeat(GENERATED_DISPLAY_NAME_MAX_BYTES - 1)
        );
        Ok(())
    }

    #[test]
    fn initial_name_prefers_a_valid_preserved_name() -> Result<(), Box<dyn Error>> {
        let mut random = DeterministicRandomSource::new([0, 0, 1]);
        let preserved =
            initial_display_name(Some("calm-fox-07"), &NamePolicy::DEFAULT, &mut random)?;
        assert_eq!(
            preserved,
            InitialDisplayName::Preserved(validate("calm-fox-07")?)
        );
        assert_eq!(random.position(), 0);

        let generated = initial_display_name(None, &NamePolicy::DEFAULT, &mut random)?;
        assert_eq!(
            generated,
            InitialDisplayName::Generated(validate("bold-alpaca-01")?)
        );

        let mut random = DeterministicRandomSource::new([0, 0, 2]);
        let replaced = initial_display_name(Some("Calm Fox"), &NamePolicy::DEFAULT, &mut random)?;
        assert_eq!(replaced.name().as_str(), "bold-alpaca-02");
        assert!(matches!(replaced, InitialDisplayName::Generated(_)));
        assert_eq!(replaced.into_name().as_str(), "bold-alpaca-02");
        Ok(())
    }

    #[test]
    fn generated_format_requires_curated_words_and_two_digits() -> Result<(), Box<dyn Error>> {
        for valid in ["brave-otter-42", "zippy-zebra-00"] {
            assert!(validate(valid)?.is_generated_format(), "{valid}");
        }
        for custom in [
            "otter-brave-42",
            "brave-otter-7",
            "brave-otter-123",
            "brave-otter-42-x",
            "brave-otter",
            "my-name-12",
        ] {
            assert!(!validate(custom)?.is_generated_format(), "{custom}");
        }
        Ok(())
    }

    #[test]
    fn display_names_serialize_as_strings_and_validate_on_deserialize() -> Result<(), Box<dyn Error>>
    {
        let name = validate("brave-otter-42")?;
        let json = serde_json::to_string(&name)?;
        assert_eq!(json, "\"brave-otter-42\"");
        assert_eq!(serde_json::from_str::<DisplayName>(&json)?, name);

        let widest = format!("\"{}\"", "a".repeat(DISPLAY_NAME_MAX_BYTES_LIMIT));
        assert!(serde_json::from_str::<DisplayName>(&widest).is_ok());

        let too_wide = format!("\"{}\"", "a".repeat(DISPLAY_NAME_MAX_BYTES_LIMIT + 1));
        for invalid in [
            "\"\"",
            "\"Brave-Otter\"",
            "\"brave otter\"",
            "\"otter\\u0000\"",
            too_wide.as_str(),
            "42",
        ] {
            assert!(
                serde_json::from_str::<DisplayName>(invalid).is_err(),
                "{invalid}"
            );
        }
        Ok(())
    }

    #[test]
    fn name_errors_map_to_typed_domain_errors_without_input_text() {
        let validation_errors = [
            NameError::Empty,
            NameError::TooLong {
                max_bytes: 32,
                actual_bytes: 40,
            },
            NameError::InvalidCharacter {
                class: InvalidCharacterClass::UrlDelimiter,
                byte_offset: 3,
            },
        ];
        for error in validation_errors {
            let domain = DomainError::from(error);
            assert_eq!(domain.code(), ErrorCode::InvalidDisplayName);
            assert_eq!(
                domain.field().as_ref().map(|field| field.as_str()),
                Some("display_name")
            );
        }

        let random = DomainError::from(NameError::RandomSource(RandomError::Unavailable));
        assert_eq!(random.code(), ErrorCode::Internal);

        let message = validate("secret@example")
            .map(|_| ())
            .map_err(|error| error.to_string());
        assert_eq!(
            message,
            Err("display name contains url_delimiter at byte 6".to_owned())
        );
    }
}
