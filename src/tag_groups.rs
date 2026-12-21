//! Data fields of a fixed list of tags, gathered in one pass over a record.

use crate::record::{Field, VariableField};

/// The most tags a [`TagList`] holds.
const MAX_TAGS: usize = 31;

/// A fixed list of numeric data-field tags, as a table from tag number to
/// the tag's position in the list.
pub(crate) struct TagList {
    /// For each tag number, the tag's position in the list plus one, or
    /// zero for a tag not in the list.
    slots: [u8; 1000],
}

/// The number a tag of three ASCII digits names.
const fn tag_number(tag: &[u8]) -> Option<usize> {
    match *tag {
        [a, b, c] if a.is_ascii_digit() && b.is_ascii_digit() && c.is_ascii_digit() => {
            Some((a - b'0') as usize * 100 + (b - b'0') as usize * 10 + (c - b'0') as usize)
        },
        _ => None,
    }
}

impl TagList {
    /// The list of `tags`, each three ASCII digits.
    ///
    /// # Panics
    ///
    /// Panics if a tag is not three ASCII digits or the list has more than
    /// [`MAX_TAGS`] tags. Build a list in a `static` so a bad list fails to
    /// compile.
    pub(crate) const fn new(tags: &[&str]) -> Self {
        assert!(tags.len() <= MAX_TAGS, "a tag list holds at most 31 tags");
        let mut slots = [0u8; 1000];
        let mut i = 0;
        while i < tags.len() {
            let Some(number) = tag_number(tags[i].as_bytes()) else {
                panic!("a listed tag must be three ASCII digits");
            };
            // The assert above keeps the position within `u8`.
            #[allow(clippy::cast_possible_truncation)]
            {
                slots[number] = (i + 1) as u8;
            }
            i += 1;
        }
        TagList { slots }
    }

    /// The position plus one of `tag` in the list, or zero.
    fn slot(&self, tag: &[u8]) -> usize {
        tag_number(tag).map_or(0, |number| usize::from(self.slots[number]))
    }
}

/// Marks the end of a chain in [`TagGroups`].
const END: usize = usize::MAX;

/// The data fields whose tags are in a [`TagList`], gathered in one pass
/// over a record's fields.
///
/// A converter that reads many tags would otherwise scan every field of the
/// record once per tag. The fields of each tag stay in record order.
pub(crate) struct TagGroups<'a> {
    list: &'static TagList,
    /// The gathered fields in record order, each with the index in this
    /// list of the next field with the same tag, or [`END`].
    fields: Vec<(&'a Field, usize)>,
    /// For each slot of the list, the index in `fields` of its first field,
    /// or [`END`].
    first: [usize; MAX_TAGS + 1],
}

impl<'a> TagGroups<'a> {
    /// Gather the data fields of the tags in `list` from `fields`.
    pub(crate) fn new(fields: &'a [VariableField], list: &'static TagList) -> Self {
        let mut first = [END; MAX_TAGS + 1];
        let mut last = [END; MAX_TAGS + 1];
        let mut gathered = Vec::with_capacity(fields.len());
        for field in fields.iter().filter_map(VariableField::as_data) {
            let slot = list.slot(field.tag.as_bytes());
            if slot == 0 {
                continue;
            }
            let index = gathered.len();
            gathered.push((field, END));
            match last[slot] {
                END => first[slot] = index,
                previous => gathered[previous].1 = index,
            }
            last[slot] = index;
        }
        Self {
            list,
            fields: gathered,
            first,
        }
    }

    /// The data fields with `tag`, in record order. A tag that is not in the
    /// list has none.
    pub(crate) fn get(&self, tag: &str) -> impl Iterator<Item = &'a Field> + '_ {
        let slot = self.list.slot(tag.as_bytes());
        let start = if slot == 0 { END } else { self.first[slot] };
        std::iter::successors((start != END).then_some(start), |&index| {
            let next = self.fields[index].1;
            (next != END).then_some(next)
        })
        .map(|index| self.fields[index].0)
    }
}

#[cfg(test)]
mod tests {
    use super::{TagGroups, TagList};
    use crate::{Field, Leader, Record};

    static LIST: TagList = TagList::new(&["700", "100", "245"]);

    fn tagged(tag: &str, value: &str) -> Field {
        let mut field = Field::new(tag, ' ', ' ');
        field.add_subfield_str('a', value);
        field
    }

    fn values<'a>(fields: impl Iterator<Item = &'a Field>) -> Vec<&'a str> {
        fields.filter_map(|field| field.get_subfield('a')).collect()
    }

    #[test]
    fn test_groups_keep_record_order_per_tag() {
        let mut record = Record::new(Leader::default());
        record.add_control_field("001", "id");
        record.add_field(tagged("700", "first 700"));
        record.add_field(tagged("100", "only 100"));
        record.add_field(tagged("500", "not gathered"));
        record.add_field(tagged("700", "second 700"));
        record.add_field(tagged("100", "second 100"));
        record.add_field(tagged("700", "third 700"));

        let groups = TagGroups::new(record.fields(), &LIST);

        assert_eq!(values(groups.get("100")), ["only 100", "second 100"]);
        assert_eq!(
            values(groups.get("700")),
            ["first 700", "second 700", "third 700"]
        );
        assert!(groups.get("245").next().is_none());
        assert!(groups.get("500").next().is_none());
        assert!(groups.get("001").next().is_none());
    }
}
