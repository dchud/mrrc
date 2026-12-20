//! The field tag type.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Borrow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Deref;

/// A MARC field tag, such as `245`.
///
/// A tag is three ASCII characters, which are stored inline, without a heap
/// allocation. Any other string is kept as it is, because a MARCXML `tag`
/// attribute can hold one; the ISO 2709 writers refuse such a field.
///
/// A `Tag` derefs to [`str`], compares with strings, and is built from one:
///
/// ```
/// use mrrc::Tag;
///
/// let tag = Tag::from("245");
/// assert_eq!(tag, "245");
/// assert!(tag.starts_with('2'));
/// assert!(tag < Tag::from("650"));
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Tag(Repr);

/// A three-character ASCII tag is always `Inline`, so equal tags have equal
/// representations.
#[derive(Clone, PartialEq, Eq)]
enum Repr {
    Inline([u8; 3]),
    Heap(Box<str>),
}

impl Tag {
    /// The tag as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            // An inline tag is ASCII, so this never falls back.
            Repr::Inline(bytes) => std::str::from_utf8(bytes).unwrap_or_default(),
            Repr::Heap(tag) => tag,
        }
    }

    /// The tag's bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            Repr::Inline(bytes) => bytes,
            Repr::Heap(tag) => tag.as_bytes(),
        }
    }

    /// Whether the tag is three ASCII characters, the only tags an ISO 2709
    /// directory entry can hold.
    pub(crate) fn is_inline(&self) -> bool {
        matches!(self.0, Repr::Inline(_))
    }

    /// The inline form of `tag`, if it has one.
    fn inline(tag: &str) -> Option<Self> {
        let bytes: [u8; 3] = tag.as_bytes().try_into().ok()?;
        bytes.is_ascii().then_some(Tag(Repr::Inline(bytes)))
    }
}

impl From<&str> for Tag {
    fn from(tag: &str) -> Self {
        Self::inline(tag).unwrap_or_else(|| Tag(Repr::Heap(tag.into())))
    }
}

impl From<String> for Tag {
    fn from(tag: String) -> Self {
        Self::inline(&tag).unwrap_or_else(|| Tag(Repr::Heap(tag.into_boxed_str())))
    }
}

impl From<&String> for Tag {
    fn from(tag: &String) -> Self {
        Self::from(tag.as_str())
    }
}

impl From<&Tag> for Tag {
    fn from(tag: &Tag) -> Self {
        tag.clone()
    }
}

impl From<Tag> for String {
    fn from(tag: Tag) -> Self {
        match tag.0 {
            Repr::Inline(_) => tag.as_str().to_string(),
            Repr::Heap(tag) => tag.into_string(),
        }
    }
}

impl Deref for Tag {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl AsRef<str> for Tag {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Borrow<str> for Tag {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

// `Borrow<str>` requires the same hash and order as the string.
impl Hash for Tag {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl Ord for Tag {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_bytes().cmp(other.as_bytes())
    }
}

impl PartialOrd for Tag {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compare a [`Tag`] with a string type, in both directions.
macro_rules! compare_with {
    ($($string:ty),*) => {$(
        impl PartialEq<$string> for Tag {
            fn eq(&self, other: &$string) -> bool {
                self.as_bytes() == other.as_bytes()
            }
        }

        impl PartialEq<Tag> for $string {
            fn eq(&self, other: &Tag) -> bool {
                self.as_bytes() == other.as_bytes()
            }
        }
    )*};
}

compare_with!(str, &str, String);

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

impl fmt::Debug for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Tag::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn keeps_any_string_and_stores_ascii_triples_inline() {
        // (tag, stored inline)
        let cases = [
            ("245", true),
            ("LDR", true),
            ("   ", true),
            ("", false),
            ("24", false),
            ("2450", false),
            ("é1", false), // three bytes, not ASCII
            ("é12", false),
        ];
        for (text, inline) in cases {
            for tag in [Tag::from(text), Tag::from(text.to_string())] {
                assert_eq!(tag.as_str(), text);
                assert_eq!(tag.as_bytes(), text.as_bytes());
                assert_eq!(matches!(tag.0, Repr::Inline(_)), inline, "{text:?}");
                assert_eq!(String::from(tag), text);
            }
        }
    }

    #[test]
    fn compares_orders_and_hashes_like_its_string() {
        let texts = ["", "01", "001", "010", "245", "2450", "650", "LDR", "é1"];
        let tags: Vec<Tag> = texts.iter().map(|text| Tag::from(*text)).collect();
        for (&a, tag) in texts.iter().zip(&tags) {
            let owned = a.to_string();
            assert!(*tag == a);
            assert!(a == *tag);
            assert!(*tag == *a);
            assert!(*a == *tag);
            assert!(*tag == owned);
            assert!(owned == *tag);
            for (&b, other) in texts.iter().zip(&tags) {
                assert_eq!(tag == other, a == b);
                assert_eq!(tag.cmp(other), a.cmp(b), "{a:?} {b:?}");
            }
        }
        let by_tag: HashMap<Tag, &str> = texts.iter().map(|t| (Tag::from(*t), *t)).collect();
        for text in texts {
            assert_eq!(by_tag.get(text), Some(&text));
        }
    }

    #[test]
    fn is_no_larger_than_a_boxed_str() {
        assert!(std::mem::size_of::<Tag>() <= std::mem::size_of::<Box<str>>());
    }

    #[test]
    fn formats_and_serializes_as_its_string() {
        let tag = Tag::from("245");
        assert_eq!(format!("{tag}|{tag:>5}|{tag:?}"), "245|  245|\"245\"");
        assert_eq!(serde_json::to_string(&tag).unwrap(), "\"245\"");
        assert_eq!(serde_json::from_str::<Tag>("\"24\"").unwrap(), "24");
    }
}
