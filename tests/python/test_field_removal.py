"""pymarc-compatible field removal semantics.

``Record.remove_field(field)`` removes exactly the given field: the
precise occurrence for live handles obtained from this record, or the
first value-equal field for detached ``Field`` objects. A tag string
removes all fields with that tag (as does ``remove_fields``), control
tags included. ``fields()`` and ``get_fields()`` enumerate repeated
control tags identically.
"""

from __future__ import annotations

import pytest

import mrrc


def _build_record() -> mrrc.Record:
    """A record with a 245, three 650s, and 001/005 control fields."""
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="ocm12345678"))
    record.add_field(mrrc.Field("005", data="20200101000000.0"))

    title = mrrc.Field("245", "1", "0")
    title.add_subfield("a", "Original title /")
    title.add_subfield("c", "by Original Author.")
    record.add_field(title)

    for heading in ("Cats.", "Dogs.", "Birds."):
        subject = mrrc.Field("650", " ", "0")
        subject.add_subfield("a", heading)
        subject.add_subfield("9", "local")
        record.add_field(subject)

    return record


# ---------------------------------------------------------------------
# remove_field with a live data-field handle
# ---------------------------------------------------------------------


def test_remove_field_handle_removes_only_that_occurrence() -> None:
    """Removing the 2nd of three 650s leaves the other two intact."""
    record = _build_record()
    second = record.get_fields("650")[1]
    record.remove_field(second)
    remaining = [f["a"] for f in record.get_fields("650")]
    assert remaining == ["Cats.", "Birds."]


def test_remove_field_handle_first_occurrence() -> None:
    record = _build_record()
    first = record.get_fields("650")[0]
    record.remove_field(first)
    remaining = [f["a"] for f in record.get_fields("650")]
    assert remaining == ["Dogs.", "Birds."]


def test_remove_field_handle_last_occurrence() -> None:
    record = _build_record()
    last = record.get_fields("650")[2]
    record.remove_field(last)
    remaining = [f["a"] for f in record.get_fields("650")]
    assert remaining == ["Cats.", "Dogs."]


def test_remove_field_sole_occurrence_removes_tag() -> None:
    record = _build_record()
    record.remove_field(record["245"])
    assert record.get_field("245") is None


def test_remove_field_keeps_other_handles() -> None:
    """Handles to the fields that remain follow them to their new
    positions; the removed field keeps its content, detached."""
    record = _build_record()
    first, second, third = record.get_fields("650")
    record.remove_field(first)
    assert third["a"] == "Birds."
    third["a"] = "Fish."
    assert [f["a"] for f in record.get_fields("650")] == ["Dogs.", "Fish."]
    second.add_subfield("x", "Behavior.")
    assert record.get_fields("650")[0]["x"] == "Behavior."
    assert first["a"] == "Cats."


def test_remove_field_already_removed_handle_raises() -> None:
    """A handle whose field was removed names no field in the record:
    removing it again raises FieldNotFound, as pymarc does."""
    record = _build_record()
    first = record.get_fields("650")[0]
    record.remove_field(first)
    with pytest.raises(mrrc.FieldNotFound):
        record.remove_field(first)
    assert len(record.get_fields("650")) == 2


@pytest.mark.parametrize(
    "collect",
    [
        lambda record: record.get_fields("650"),
        lambda record: [f for f in record if f.tag == "650"],
        lambda record: record.subjects,
    ],
    ids=["get_fields", "iteration", "subjects"],
)
def test_remove_field_one_at_a_time(collect) -> None:
    """pymarc's idiom of removing collected fields in a loop removes every
    one of them."""
    record = _build_record()
    for field in collect(record):
        record.remove_field(field)
    assert record.get_fields("650") == []
    assert [f.tag for f in record.fields()] == ["001", "005", "245"]


def test_remove_field_while_iterating_the_record_visits_every_field() -> None:
    """``for field in record`` iterates handles taken before the loop, and
    each follows its field, so removing fields in the loop visits every
    field. pymarc's loop skips the field after each one it removes."""
    record = _build_record()
    visited = []
    for field in record:
        visited.append(field.tag)
        if field.tag == "650":
            record.remove_field(field)
    assert visited == ["001", "005", "245", "650", "650", "650"]
    assert [f.tag for f in record.fields()] == ["001", "005", "245"]


def test_handle_held_across_many_insertions_and_removals() -> None:
    """A handle follows its field across 8,192 insertions and removals
    before it; one left unused across many more raises StaleFieldError."""
    record = _build_record()
    birds = record.get_fields("650")[2]

    def insert_and_remove(times: int) -> None:
        for _ in range(times):
            author = mrrc.Field("100", "1", " ")
            record.add_ordered_field(author)
            record.remove_field(author)

    insert_and_remove(4096)
    assert birds["a"] == "Birds."
    insert_and_remove(8200)
    with pytest.raises(mrrc.StaleFieldError, match="too many changes"):
        birds["a"]
    assert record.get_fields("650")[2]["a"] == "Birds."


def test_remove_field_one_at_a_time_in_reverse_and_mixed_order() -> None:
    """Handles removed one at a time in any order each remove their own
    field."""
    record = _build_record()
    title = record["245"]
    cats, dogs, birds = record.get_fields("650")
    for field in (birds, title, cats):
        record.remove_field(field)
    assert [f["a"] for f in record.get_fields("650")] == ["Dogs."]
    assert dogs["a"] == "Dogs."
    assert [f.tag for f in record.fields()] == ["001", "005", "650"]


# ---------------------------------------------------------------------
# remove_field with several handles in one call
# ---------------------------------------------------------------------


def test_remove_field_several_handles_from_get_fields() -> None:
    """remove_field(*record.get_fields(tag)) removes every one of them."""
    record = _build_record()
    record.remove_field(*record.get_fields("650"))
    assert record.get_fields("650") == []
    assert [f.tag for f in record.fields()] == ["001", "005", "245"]


@pytest.mark.parametrize("order", [(0, 2), (2, 0), (1, 0), (0, 1)])
def test_remove_field_several_handles_in_any_order(order) -> None:
    """Handles passed in one call remove exactly their own fields,
    whatever order they are passed in."""
    record = _build_record()
    subjects = record.get_fields("650")
    record.remove_field(*(subjects[i] for i in order))
    kept = [i for i in range(3) if i not in order]
    expected = [("Cats.", "Dogs.", "Birds.")[i] for i in kept]
    assert [f["a"] for f in record.get_fields("650")] == expected


def test_remove_field_mixed_handles_detached_field_and_tag() -> None:
    """Control and data handles, a detached field, and a tag string
    combine in one call."""
    record = _build_record()
    detached = mrrc.Field("650", " ", "0")
    detached.add_subfield("a", "Birds.")
    detached.add_subfield("9", "local")
    record.remove_field(
        record["005"], record.get_fields("650")[0], detached, "245"
    )
    assert [f.tag for f in record.fields()] == ["001", "650"]
    assert record["650"]["a"] == "Dogs."


def test_remove_field_same_handle_twice_raises_and_removes_nothing() -> None:
    """A field named twice in one call raises FieldNotFound, as pymarc
    does for the second removal; mrrc checks every argument first, so no
    field is removed."""
    record = _build_record()
    handle = record.get_fields("650")[1]
    with pytest.raises(mrrc.FieldNotFound):
        record.remove_field(handle, handle)
    assert len(record.get_fields("650")) == 3
    assert handle["a"] == "Dogs."


def test_remove_field_detached_twice_removes_two_matches() -> None:
    """A detached field passed twice removes two value-equal fields."""
    record = _build_record()
    record.add_field(record.get_fields("650")[0])
    detached = mrrc.Field("650", " ", "0")
    detached.add_subfield("a", "Cats.")
    detached.add_subfield("9", "local")
    record.remove_field(detached, detached)
    assert [f["a"] for f in record.get_fields("650")] == ["Dogs.", "Birds."]
    with pytest.raises(mrrc.FieldNotFound):
        record.remove_field(detached)


def test_remove_field_removed_handle_in_batch_removes_nothing() -> None:
    """A handle whose field was removed before the call raises
    FieldNotFound, and the other fields in the call stay in the record."""
    record = _build_record()
    first, _, third = record.get_fields("650")
    record.remove_field(first)
    with pytest.raises(mrrc.FieldNotFound):
        record.remove_field(record["245"], third, first)
    assert record.get_field("245") is not None
    assert [f["a"] for f in record.get_fields("650")] == ["Dogs.", "Birds."]


# ---------------------------------------------------------------------
# remove_field_at
# ---------------------------------------------------------------------


def test_remove_field_at_returns_the_removed_field() -> None:
    record = _build_record()
    removed = record.remove_field_at("650", 1)
    assert isinstance(removed, mrrc.Field)
    assert removed["a"] == "Dogs."
    assert [f["a"] for f in record.get_fields("650")] == ["Cats.", "Birds."]


@pytest.mark.parametrize(
    "tag,occurrence", [("650", 3), ("999", 0), ("001", 0)]
)
def test_remove_field_at_missing_field_returns_none(tag, occurrence) -> None:
    """With no data field at (tag, occurrence), remove_field_at returns
    None, as get_field does for a missing field, and removes nothing."""
    record = _build_record()
    before = [str(f) for f in record.fields()]
    assert record.remove_field_at(tag, occurrence) is None
    assert [str(f) for f in record.fields()] == before


# ---------------------------------------------------------------------
# remove_field with a control-field handle or control tag
# ---------------------------------------------------------------------


def test_remove_field_control_handle() -> None:
    """Removing a control field via its handle actually removes it."""
    record = _build_record()
    record.remove_field(record["001"])
    assert record.control_field("001") is None
    assert record.control_field("005") == "20200101000000.0"


def test_remove_field_control_handle_occurrence() -> None:
    """Removing the 2nd of three 007s leaves the other two intact."""
    record = _build_record()
    for value in ("ta", "cr", "vz"):
        record.add_control_field("007", value)
    second = record.get_fields("007")[1]
    record.remove_field(second)
    values = [f.data for f in record.get_fields("007")]
    assert values == ["ta", "vz"]


def test_remove_field_control_tag_string() -> None:
    """A control tag string removes the control field (was a no-op)."""
    record = _build_record()
    record.remove_field("001")
    assert record.control_field("001") is None


def test_remove_fields_control_tag() -> None:
    """remove_fields removes all values of a repeated control tag."""
    record = _build_record()
    record.add_control_field("007", "ta")
    record.add_control_field("007", "cr")
    record.remove_fields("007")
    assert record.get_fields("007") == []


# ---------------------------------------------------------------------
# remove_field with a detached Field (pymarc add-then-remove idiom)
# ---------------------------------------------------------------------


def test_remove_field_detached_matches_by_value() -> None:
    """A detached field equal in value removes the first match only."""
    record = _build_record()
    detached = mrrc.Field("650", " ", "0")
    detached.add_subfield("a", "Dogs.")
    detached.add_subfield("9", "local")
    record.remove_field(detached)
    remaining = [f["a"] for f in record.get_fields("650")]
    assert remaining == ["Cats.", "Birds."]


def test_remove_field_detached_control_matches_by_value() -> None:
    record = _build_record()
    record.remove_field(mrrc.Field("005", data="20200101000000.0"))
    assert record.control_field("005") is None


def test_remove_field_not_in_record_raises() -> None:
    """pymarc raises FieldNotFound when the field is not in the record."""
    record = _build_record()
    missing = mrrc.Field("700", "1", " ")
    missing.add_subfield("a", "Nobody, Here.")
    with pytest.raises(mrrc.FieldNotFound):
        record.remove_field(missing)


# ---------------------------------------------------------------------
# Tag-string removal still removes the whole tag
# ---------------------------------------------------------------------


def test_remove_field_tag_string_removes_all() -> None:
    record = _build_record()
    record.remove_field("650")
    assert record.get_fields("650") == []


# ---------------------------------------------------------------------
# fields() / get_fields() enumeration consistency
# ---------------------------------------------------------------------


def test_fields_includes_all_repeated_control_values() -> None:
    """fields() enumerates every 007, not just the first."""
    record = _build_record()
    for value in ("ta", "cr", "vz"):
        record.add_control_field("007", value)
    from_fields = [f.data for f in record.fields() if f.tag == "007"]
    from_get_fields = [f.data for f in record.get_fields("007")]
    assert from_fields == from_get_fields == ["ta", "cr", "vz"]


def test_fields_matches_get_fields_enumeration() -> None:
    """fields() and no-arg get_fields() return the same field sequence."""
    record = _build_record()
    record.add_control_field("006", "m        d        ")
    record.add_control_field("006", "s        h        ")
    fields_view = [(f.tag, f.value()) for f in record.fields()]
    get_fields_view = [(f.tag, f.value()) for f in record.get_fields()]
    assert fields_view == get_fields_view


# ---------------------------------------------------------------------
# A field passed to remove_field stays usable, as in pymarc
# ---------------------------------------------------------------------


def test_removed_field_can_be_edited_and_added_back() -> None:
    """pymarc's ``remove_field(f); f["a"] = ...; add_field(f)`` idiom:
    the removed field keeps its content, takes edits apart from the
    record, and is live again once added back."""
    record = _build_record()
    first = record.get_fields("650")[0]
    record.remove_field(first)
    first["a"] = "Changed."
    assert [f["a"] for f in record.get_fields("650")] == ["Dogs.", "Birds."]
    record.add_field(first)
    assert [f["a"] for f in record.get_fields("650")] == [
        "Dogs.",
        "Birds.",
        "Changed.",
    ]
    first["a"] = "Again."
    assert record.get_fields("650")[2]["a"] == "Again."


def test_removed_field_can_move_to_another_record() -> None:
    record = _build_record()
    other = mrrc.Record()
    title = record["245"]
    record.remove_field(title)
    other.add_field(title)
    title["a"] = "Moved /"
    assert other["245"]["a"] == "Moved /"
    assert "245" not in record


def test_removed_control_field_keeps_its_data() -> None:
    record = _build_record()
    control = record["001"]
    record.remove_field(control)
    assert control.data == "ocm12345678"
    control.data = "ocm1"
    record.add_ordered_field(control)
    assert record["001"].data == "ocm1"
    control.data = "ocm2"
    assert record["001"].data == "ocm2"


def test_removed_field_matches_pymarc() -> None:
    pymarc = pytest.importorskip("pymarc")

    def edit(record) -> list[tuple[str, str]]:
        field = record.get_fields("650")[0]
        record.remove_field(field)
        field["a"] = "Changed."
        record.add_field(field)
        return [(f.tag, f["a"]) for f in record.get_fields("650")]

    theirs = pymarc.Record()
    for heading in ("Cats.", "Dogs.", "Birds."):
        theirs.add_field(
            pymarc.Field(
                "650",
                indicators=pymarc.Indicators(" ", "0"),
                subfields=[pymarc.Subfield("a", heading)],
            )
        )
    assert edit(_build_record()) == edit(theirs)
