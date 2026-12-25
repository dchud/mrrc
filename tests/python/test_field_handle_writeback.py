"""Write-through semantics for fields obtained from a ``Record``.

Fields returned by record accessors (``record[tag]``, ``get_field``,
``get_fields``) are live handles: every read and write goes through to
the record. A handle follows its field when other fields are added or
removed; once its own field is removed it raises
:class:`mrrc.StaleFieldError` instead of silently targeting another
field.

Detached fields (constructed directly or via builders) own their data
until they are added to a record with ``add_field``, which makes them
handles to the field they became, as pymarc shares the object.
"""

from __future__ import annotations

import copy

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
# Mutation persistence
# ---------------------------------------------------------------------


def test_getitem_indicator_assignment_persists() -> None:
    """``record[tag].indicator1 = ...`` writes through to the record."""
    record = _build_record()
    record["245"].indicator1 = "0"
    assert record["245"].indicator1 == "0"


def test_getitem_add_subfield_persists() -> None:
    """``record[tag].add_subfield(...)`` writes through to the record."""
    record = _build_record()
    record["245"].add_subfield("b", "a subtitle /")
    assert record["245"]["b"] == "a subtitle /"


def test_getitem_setitem_subfield_persists() -> None:
    """``record[tag][code] = value`` writes through to the record."""
    record = _build_record()
    record["245"]["a"] = "Revised title /"
    assert record["245"]["a"] == "Revised title /"


def test_get_field_delete_subfield_persists() -> None:
    """``get_field`` returns a handle; ``delete_subfield`` persists."""
    record = _build_record()
    field = record.get_field("245")
    assert field is not None
    field.delete_subfield("c")
    assert "c" not in record["245"]


def test_get_fields_iteration_edits_persist() -> None:
    """Editing each field from ``get_fields`` persists (pymarc idiom)."""
    record = _build_record()
    for field in record.get_fields("650"):
        field.delete_subfield("9")
    assert all("9" not in f for f in record.get_fields("650"))


def test_get_fields_index_edit_persists() -> None:
    """Editing a field by index from ``get_fields`` persists."""
    record = _build_record()
    record.get_fields("650")[0].add_subfield("x", "History.")
    assert record.get_fields("650")[0]["x"] == "History."


# ---------------------------------------------------------------------
# Alias visibility
# ---------------------------------------------------------------------


def test_alias_handles_see_each_others_edits() -> None:
    """Two handles to the same field read the same underlying state."""
    record = _build_record()
    first = record["245"]
    second = record["245"]
    first.add_subfield("n", "Part 1.")
    assert second["n"] == "Part 1."


def test_alias_handles_stay_in_sync_after_reads() -> None:
    """Handles that have already read their field see each other's later
    edits, in both directions."""
    record = _build_record()
    first = record["245"]
    second = record["245"]
    assert first["a"] == second["a"] == "Original title /"
    first["a"] = "One /"
    assert second["a"] == "One /"
    second["c"] = "by Two."
    assert first["c"] == "by Two."
    assert first["a"] == "One /"
    first.add_subfield("b", "three")
    assert second.get_subfields("b") == ["three"]
    assert record["245"].value() == "One / by Two. three"


@pytest.mark.parametrize(
    "fetch",
    [
        lambda record: record.subjects,
        lambda record: record.get_fields("650"),
        lambda record: [f for f in record.get_fields() if f.tag == "650"],
    ],
    ids=["subjects", "get_fields_tag", "get_fields_all"],
)
def test_handles_fetched_together_see_later_edits(fetch) -> None:
    """Handles from one call that returns many fields follow edits made
    through other handles, and follow their fields when one is removed;
    the removed one keeps its content, detached from the record."""
    record = _build_record()
    handles = fetch(record)
    assert [f["a"] for f in handles] == ["Cats.", "Dogs.", "Birds."]
    record.get_fields("650")[1]["a"] = "Horses."
    assert [f["a"] for f in handles] == ["Cats.", "Horses.", "Birds."]
    handles[2]["a"] = "Fish."
    assert [f["a"] for f in fetch(record)] == ["Cats.", "Horses.", "Fish."]
    record.remove_field(handles[0])
    assert [f["a"] for f in handles[1:]] == ["Horses.", "Fish."]
    assert handles[0]["a"] == "Cats."


def test_handle_reuses_its_copy_until_the_record_changes() -> None:
    """Reads through a handle do not re-read the field while the record's
    fields are unchanged; an edit through another handle makes the next
    read fetch the new state."""
    record = _build_record()
    handle = record["245"]
    copy_before = handle._inner
    assert handle["a"] == "Original title /"
    assert handle.indicator1 == "1"
    assert handle.value() == "Original title / by Original Author."
    assert handle._inner is copy_before
    record["245"]["c"] = "by Someone Else."
    assert handle["c"] == "by Someone Else."
    assert handle._inner is not copy_before


def test_read_handle_sees_record_level_changes() -> None:
    """A handle that has read its field still sees appends as harmless and
    removals as invalidating."""
    record = _build_record()
    handle = record.get_fields("650")[2]
    assert handle["a"] == "Birds."
    extra = mrrc.Field("650", " ", "0")
    extra.add_subfield("a", "Fish.")
    record.add_field(extra)
    assert handle["a"] == "Birds."
    record.remove_field("650")
    with pytest.raises(mrrc.StaleFieldError):
        handle["a"]


# ---------------------------------------------------------------------
# Control fields
# ---------------------------------------------------------------------


def test_control_field_data_assignment_persists() -> None:
    """``record[tag].data = ...`` on a control field writes through."""
    record = _build_record()
    record["005"].data = "20260603120000.0"
    assert record["005"].data == "20260603120000.0"


def test_control_field_handles_alias() -> None:
    """Control-field handles also read through to the record."""
    record = _build_record()
    handle = record["001"]
    record["001"].data = "ocn987654321"
    assert handle.data == "ocn987654321"


def test_control_field_handles_stay_in_sync_after_reads() -> None:
    """Control-field handles that have already read their value see each
    other's later edits."""
    record = _build_record()
    first = record["001"]
    second = record["001"]
    assert first.data == second.data == "ocm12345678"
    second.data = "ocn987654321"
    assert first.data == "ocn987654321"
    first.data = "ocm00000001"
    assert second.data == "ocm00000001"


# ---------------------------------------------------------------------
# Staleness: removal invalidates outstanding handles
# ---------------------------------------------------------------------


def test_stale_handle_write_raises_after_removal() -> None:
    """Writing through a handle after a removal raises StaleFieldError."""
    record = _build_record()
    second_subject = record.get_fields("650")[1]
    record.remove_field("650")  # removes all 650 fields
    with pytest.raises(mrrc.StaleFieldError):
        second_subject.add_subfield("x", "History.")


def test_stale_handle_read_raises_after_removal() -> None:
    """Reading through a handle after a removal raises StaleFieldError."""
    record = _build_record()
    second_subject = record.get_fields("650")[1]
    record.remove_field("650")
    with pytest.raises(mrrc.StaleFieldError):
        second_subject["a"]


def test_handle_survives_field_addition() -> None:
    """Appending fields does not invalidate outstanding handles."""
    record = _build_record()
    handle = record.get_fields("650")[2]
    extra = mrrc.Field("650", " ", "0")
    extra.add_subfield("a", "Fish.")
    record.add_field(extra)
    handle.add_subfield("x", "Behavior.")
    assert record.get_fields("650")[2]["x"] == "Behavior."


# ---------------------------------------------------------------------
# Detached fields: unchanged contract
# ---------------------------------------------------------------------


def test_detached_field_mutate_then_add() -> None:
    """Fields constructed directly still mutate locally and add cleanly."""
    record = _build_record()
    note = mrrc.Field("500", " ", " ")
    note.add_subfield("a", "A general note.")
    record.add_field(note)
    assert record["500"]["a"] == "A general note."


# ---------------------------------------------------------------------
# End to end: edits survive serialization
# ---------------------------------------------------------------------


def test_edits_survive_marc_roundtrip() -> None:
    """An in-place edit is present after serializing and re-reading."""
    record = _build_record()
    record["245"]["a"] = "Persisted title /"
    record["005"].data = "20260603120000.0"

    data = record.as_marc()
    reread = next(mrrc.MARCReader(data))
    assert reread is not None
    assert reread["245"]["a"] == "Persisted title /"
    assert reread["005"].data == "20260603120000.0"


# ---------------------------------------------------------------------
# Mutation during get_fields iteration
# ---------------------------------------------------------------------


def test_remove_all_during_iteration_stales_pending_handles() -> None:
    """Removing a tag mid-iteration stales the not-yet-visited handles.

    ``get_fields`` returns a snapshot list, so the loop itself completes;
    every handle yielded after the removal raises instead of reading a
    wrong field.
    """
    record = _build_record()
    seen: list[str] = []
    for index, field in enumerate(record.get_fields("650")):
        if index == 0:
            record.remove_fields("650")
        try:
            seen.append(field["a"])
        except mrrc.StaleFieldError:
            seen.append("stale")
    assert seen == ["stale", "stale", "stale"]


def test_remove_one_occurrence_stales_only_its_handle() -> None:
    """Removing a single occurrence stales the handle to it; handles to
    the surviving occurrences follow their fields to their new positions
    rather than shifting to a neighboring field."""
    record = _build_record()
    handles = record.get_fields("650")
    record.remove_field_at("650", 1)
    with pytest.raises(mrrc.StaleFieldError):
        handles[1]["a"]
    assert [handles[0]["a"], handles[2]["a"]] == ["Cats.", "Birds."]
    handles[2]["a"] = "Fish."
    assert [f["a"] for f in record.get_fields("650")] == ["Cats.", "Fish."]


def test_removal_keeps_handles_of_other_tags() -> None:
    """Removing one tag's field leaves handles to other fields working,
    including those before and after it."""
    record = _build_record()
    control = record["001"]
    title = record["245"]
    record.remove_field_at("650", 0)
    title["a"] = "New title /"
    control.data = "ocm99"
    assert record["245"]["a"] == "New title /"
    assert record["001"].data == "ocm99"


def test_handle_follows_its_field_across_many_edits() -> None:
    """A handle held across a series of removals and insertions before and
    after its field keeps reading and writing that field."""
    record = _build_record()
    dogs = record.get_fields("650")[1]
    record.remove_field(record["005"])
    record.add_ordered_field(
        mrrc.Field("100", "1", " ", subfields=[mrrc.Subfield("a", "Author.")])
    )
    record.remove_field(record.get_fields("650")[0])
    record.add_grouped_field(
        mrrc.Field("600", "1", "0", subfields=[mrrc.Subfield("a", "Person.")])
    )
    record.add_field(
        mrrc.Field("700", "1", " ", subfields=[mrrc.Subfield("a", "Editor.")])
    )
    record.add_ordered_field(mrrc.Field("008", data="x" * 40))
    assert dogs["a"] == "Dogs."
    dogs["a"] = "Wolves."
    assert [f["a"] for f in record.get_fields("650")] == ["Wolves.", "Birds."]
    # add_grouped_field puts the 600 after the 650s, as pymarc does.
    assert [f.tag for f in record.fields()] == [
        "001",
        "008",
        "100",
        "245",
        "650",
        "650",
        "600",
        "700",
    ]


def test_addition_during_iteration_keeps_snapshot_and_handles() -> None:
    """Adding a field mid-iteration neither grows the loop nor stales handles."""
    record = _build_record()
    visited: list[str] = []
    for index, field in enumerate(record.get_fields("650")):
        if index == 0:
            extra = mrrc.Field("650", " ", "0")
            extra.add_subfield("a", "Fish.")
            record.add_field(extra)
        visited.append(field["a"])
    assert visited == ["Cats.", "Dogs.", "Birds."]
    assert len(record.get_fields("650")) == 4


# ---------------------------------------------------------------------
# Handles across copy / deepcopy
# ---------------------------------------------------------------------


def test_copy_of_handle_aliases_same_field() -> None:
    """``copy.copy`` of a handle yields another live handle to the field."""
    record = _build_record()
    duplicate = copy.copy(record["245"])
    duplicate.add_subfield("n", "Part 1.")
    assert record["245"]["n"] == "Part 1."


def test_copy_of_handle_goes_stale_with_the_original() -> None:
    """A shallow-copied handle is invalidated by the same removals."""
    record = _build_record()
    original = record["245"]
    duplicate = copy.copy(original)
    record.remove_fields("245")
    with pytest.raises(mrrc.StaleFieldError):
        original["a"]
    with pytest.raises(mrrc.StaleFieldError):
        duplicate["a"]


def test_deepcopy_of_handle_returns_detached_snapshot() -> None:
    """``copy.deepcopy`` of a handle yields a detached snapshot, not a handle."""
    record = _build_record()
    snapshot = copy.deepcopy(record["245"])
    # A live handle goes stale when the field is removed; the snapshot,
    # being detached, keeps the data it captured.
    record.remove_fields("245")
    assert snapshot["a"] == "Original title /"
    snapshot.add_subfield("b", "copy only")
    assert record.get_fields("245") == []


def test_copy_of_detached_field_shares_state() -> None:
    """``copy.copy`` of a detached field shares the underlying data."""
    field = mrrc.Field("500", " ", " ")
    field.add_subfield("a", "A general note.")
    duplicate = copy.copy(field)
    duplicate.add_subfield("b", "Shared.")
    assert field.subfields_by_code("b") == ["Shared."]


def test_deepcopy_of_detached_field_is_independent() -> None:
    """``copy.deepcopy`` of a detached field yields an independent field."""
    field = mrrc.Field("500", " ", " ")
    field.add_subfield("a", "A general note.")
    duplicate = copy.deepcopy(field)
    duplicate.add_subfield("b", "Only on the copy.")
    assert field.subfields_by_code("b") == []
    assert duplicate.subfields_by_code("b") == ["Only on the copy."]
    assert duplicate._parent is None


def test_copy_of_record_shares_inner() -> None:
    """``copy.copy`` of a record is shallow: it shares the underlying record."""
    record = _build_record()
    duplicate = copy.copy(record)
    note = mrrc.Field("500", " ", " ")
    note.add_subfield("a", "Shared note.")
    duplicate.add_field(note)
    assert record["500"]["a"] == "Shared note."


def test_deepcopy_of_record_is_independent() -> None:
    """``copy.deepcopy`` of a record yields a fully independent record."""
    record = _build_record()
    duplicate = copy.deepcopy(record)
    note = mrrc.Field("500", " ", " ")
    note.add_subfield("a", "Only on the copy.")
    duplicate.add_field(note)
    assert len(record.get_fields("500")) == 0
    assert len(duplicate.get_fields("500")) == 1


def test_deepcopy_of_leader_is_independent() -> None:
    """``copy.deepcopy`` of a leader yields an independent leader."""
    leader = mrrc.Leader("00136nam a2200061   4500")
    duplicate = copy.deepcopy(leader)
    duplicate.record_status = "c"
    assert leader.record_status == "n"
    assert duplicate.record_status == "c"


def test_remove_field_at_returns_wrapper() -> None:
    """``remove_field_at`` returns the mrrc.Field wrapper, not the raw type."""
    record = _build_record()
    removed = record.remove_field_at("245", 0)
    assert isinstance(removed, mrrc.Field)
    # The wrapper conveniences work; the raw _mrrc.Field lacks __getitem__.
    assert removed["a"] == "Original title /"


def test_record_is_iterable() -> None:
    """``for field in record`` yields all fields as wrapped mrrc.Field handles."""
    record = _build_record()  # 001, 005, 245, three 650s
    fields = list(record)
    assert len(fields) == 6
    assert all(isinstance(f, mrrc.Field) for f in fields)
    assert {f.tag for f in fields} == {"001", "005", "245", "650"}
    # Yielded fields carry the pymarc conveniences (raw _mrrc.Field would not).
    title = next(f for f in record if f.tag == "245")
    assert title["a"] == "Original title /"


# ---------------------------------------------------------------------
# Same-tag remove plus re-add: no occurrence aliasing
# ---------------------------------------------------------------------


def test_handle_stale_read_after_remove_and_readd_same_tag() -> None:
    """A pre-removal handle never reads a re-added same-tag field."""
    record = _build_record()
    old = record.get_fields("650")[0]
    record.remove_fields("650")
    replacement = mrrc.Field("650", " ", "0")
    replacement.add_subfield("a", "Fish.")
    record.add_field(replacement)
    with pytest.raises(mrrc.StaleFieldError):
        old["a"]


def test_handle_stale_write_after_remove_and_readd_same_tag() -> None:
    """A pre-removal handle never writes to a re-added same-tag field."""
    record = _build_record()
    old = record.get_fields("650")[0]
    record.remove_fields("650")
    replacement = mrrc.Field("650", " ", "0")
    replacement.add_subfield("a", "Fish.")
    record.add_field(replacement)
    with pytest.raises(mrrc.StaleFieldError):
        old.add_subfield("x", "History.")
    assert record.get_fields("650")[0].subfields_by_code("x") == []


def test_remove_occurrence_then_readd_requires_refetch() -> None:
    """After occurrence removal plus re-add, only re-fetched handles work."""
    record = _build_record()
    first = record.get_fields("650")[0]
    record.remove_field_at("650", 0)
    replacement = mrrc.Field("650", " ", "0")
    replacement.add_subfield("a", "Fish.")
    record.add_field(replacement)
    with pytest.raises(mrrc.StaleFieldError):
        first["a"]
    assert [f["a"] for f in record.get_fields("650")] == [
        "Dogs.",
        "Birds.",
        "Fish.",
    ]


def test_remove_field_by_handle_stales_only_other_handles_to_it() -> None:
    """``remove_field(handle)`` removes that occurrence. The handle passed
    in keeps the removed content, detached; another handle to the same
    field goes stale."""
    record = _build_record()
    handles = record.get_fields("650")
    other = record.get_fields("650")[1]
    record.remove_field(handles[1])
    assert handles[1]["a"] == "Dogs."
    with pytest.raises(mrrc.StaleFieldError):
        other["a"]
    assert [handles[0]["a"], handles[2]["a"]] == ["Cats.", "Birds."]
    assert [f["a"] for f in record.get_fields("650")] == ["Cats.", "Birds."]


# ---------------------------------------------------------------------
# add_field binds the added field, as pymarc shares the object
# ---------------------------------------------------------------------


@pytest.mark.parametrize(
    "method", ["add_field", "add_ordered_field", "add_grouped_field"]
)
def test_field_edited_after_adding_changes_the_record(method) -> None:
    """A detached field added to a record is that record's field: later
    edits through it change the record, as in pymarc."""
    record = _build_record()
    note = mrrc.Field("500", " ", " ", subfields=[mrrc.Subfield("a", "Note.")])
    getattr(record, method)(note)
    note.add_subfield("b", "More.")
    note.indicator1 = "1"
    note["a"] = "Changed."
    assert str(record["500"]) == "=500  1\\$aChanged.$bMore."
    assert note in record.get_fields("500")


@pytest.mark.parametrize(
    "method", ["add_field", "add_ordered_field", "add_grouped_field"]
)
def test_control_field_edited_after_adding_changes_the_record(method) -> None:
    record = mrrc.Record()
    record.add_field(
        mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "T")])
    )
    control = mrrc.Field("001", data="old")
    getattr(record, method)(control)
    control.data = "new"
    assert record["001"].data == "new"


def test_control_field_without_data_reads_empty_once_added() -> None:
    """``Field('001')`` has no data; once added, it is the record's field,
    whose data is empty, as the written record has it."""
    record = mrrc.Record()
    control = mrrc.Field("001")
    assert control.data is None
    record.add_field(control)
    assert control.data == ""
    control.data = "ocm1"
    assert record["001"].data == "ocm1"


def test_fields_passed_to_record_constructor_are_bound() -> None:
    title = mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "T")])
    record = mrrc.Record(fields=[title])
    title.add_subfield("b", "sub")
    assert record["245"]["b"] == "sub"


def test_added_field_follows_later_edits_to_the_record() -> None:
    """A field bound by add_field follows its position when fields before
    it are inserted or removed."""
    record = _build_record()
    note = mrrc.Field("500", " ", " ", subfields=[mrrc.Subfield("a", "Note.")])
    record.add_ordered_field(note)
    record.remove_field(record["245"])
    record.add_ordered_field(
        mrrc.Field("100", "1", " ", subfields=[mrrc.Subfield("a", "Author.")])
    )
    note["a"] = "Still mine."
    assert record["500"]["a"] == "Still mine."


def test_field_of_another_record_is_copied_when_added() -> None:
    """A field that already belongs to a record stays bound to that record
    when it is added to another: the second record gets a copy."""
    first = _build_record()
    second = mrrc.Record()
    title = first["245"]
    second.add_field(title)
    title["a"] = "Only the first."
    assert first["245"]["a"] == "Only the first."
    assert second["245"]["a"] == "Original title /"


def test_field_added_twice_to_one_record_is_copied_the_second_time() -> None:
    record = mrrc.Record()
    note = mrrc.Field("500", " ", " ", subfields=[mrrc.Subfield("a", "Note.")])
    record.add_field(note, note)
    note["a"] = "First only."
    assert [f["a"] for f in record.get_fields("500")] == [
        "First only.",
        "Note.",
    ]


# ---------------------------------------------------------------------
# Reader-produced records behave like constructed records
# ---------------------------------------------------------------------


# Each test below edits its ``reader_record``; pytest-run-parallel gives the
# threads running one test the same fixture value, so they run on one
# thread there.
_EDITS_FIXTURE_RECORD = pytest.mark.thread_unsafe(
    reason="edits the reader_record fixture, which the threads share"
)


@pytest.fixture()
def reader_record() -> mrrc.Record:
    """A record parsed from disk rather than built field by field."""
    with open("tests/data/simple_book.mrc", "rb") as fh:
        record = next(mrrc.MARCReader(fh))
    assert record is not None
    return record


@_EDITS_FIXTURE_RECORD
def test_reader_record_handle_write_through(
    reader_record: mrrc.Record,
) -> None:
    reader_record["245"]["a"] = "Revised title /"
    assert reader_record["245"]["a"] == "Revised title /"


@_EDITS_FIXTURE_RECORD
def test_reader_record_alias_visibility(reader_record: mrrc.Record) -> None:
    first = reader_record["245"]
    second = reader_record["245"]
    first.add_subfield("n", "Part 1.")
    assert second["n"] == "Part 1."


@_EDITS_FIXTURE_RECORD
def test_reader_record_get_fields_edit_persists(
    reader_record: mrrc.Record,
) -> None:
    for field in reader_record.get_fields("650"):
        field.add_subfield("x", "History.")
    assert all(f["x"] == "History." for f in reader_record.get_fields("650"))


@_EDITS_FIXTURE_RECORD
def test_reader_record_stale_after_removal(reader_record: mrrc.Record) -> None:
    handle = reader_record["650"]
    reader_record.remove_fields("650")
    with pytest.raises(mrrc.StaleFieldError):
        handle["a"]


@_EDITS_FIXTURE_RECORD
def test_reader_record_stale_after_remove_and_readd(
    reader_record: mrrc.Record,
) -> None:
    handle = reader_record["650"]
    reader_record.remove_fields("650")
    replacement = mrrc.Field("650", " ", "0")
    replacement.add_subfield("a", "Jazz age fiction.")
    reader_record.add_field(replacement)
    with pytest.raises(mrrc.StaleFieldError):
        handle["a"]
    assert reader_record["650"]["a"] == "Jazz age fiction."


@_EDITS_FIXTURE_RECORD
def test_reader_record_edits_survive_roundtrip(
    reader_record: mrrc.Record,
) -> None:
    reader_record["245"]["a"] = "Persisted title /"
    data = reader_record.as_marc()
    reread = next(mrrc.MARCReader(data))
    assert reread is not None
    assert reread["245"]["a"] == "Persisted title /"
