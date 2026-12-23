"""Assigning ``field.tag``, as pymarc allows.

The tag is normalized and checked as ``Field()`` does, a live handle
writes the new tag through to its record, and the field keeps its kind,
as in pymarc.
"""

from __future__ import annotations

import pytest

import mrrc


def _record() -> mrrc.Record:
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="ocm1"))
    record.add_field(
        mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "Title")])
    )
    return record


def test_detached_data_field_tag() -> None:
    field = mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "T")])
    field.tag = "246"
    assert field.tag == "246"
    assert str(field) == "=246  10$aT"


@pytest.mark.parametrize(
    ("value", "tag"), [(1, "001"), ("9", "009"), ("0246", "246")]
)
def test_tag_is_normalized_as_field_does(value, tag) -> None:
    field = mrrc.Field("245")
    field.tag = value
    assert field.tag == tag == mrrc.Field(value, data="x").tag


@pytest.mark.parametrize("value", ["1234", "ab", "", None])
def test_bad_tag_raises_and_changes_nothing(value) -> None:
    record = _record()
    for field in (mrrc.Field("245"), record["245"], record["001"]):
        with pytest.raises(ValueError):
            field.tag = value
        assert field.tag in ("245", "001")
    assert [f.tag for f in record.get_fields()] == ["001", "245"]


def test_handle_writes_the_tag_through() -> None:
    record = _record()
    record["245"].tag = "246"
    assert "245" not in record
    assert record["246"]["a"] == "Title"
    assert [f.tag for f in record.get_fields()] == ["001", "246"]
    assert b"246" in record.as_marc()


def test_control_field_handle_writes_the_tag_through() -> None:
    record = _record()
    control = record["001"]
    other = record["001"]
    control.tag = "003"
    assert record["003"].data == "ocm1"
    assert record["003"].is_control_field()
    assert other.tag == "003"
    assert other.data == "ocm1"


def test_field_keeps_its_kind() -> None:
    """As in pymarc: a data field given a tag below 010 stays a data
    field, and a control field given another tag stays a control field."""
    record = _record()
    record["245"].tag = "009"
    record["001"].tag = "500"
    assert not record["009"].is_control_field()
    assert record["009"]["a"] == "Title"
    assert record["500"].is_control_field()
    assert record["500"].data == "ocm1"


def test_field_keeps_its_kind_like_pymarc() -> None:
    pymarc = pytest.importorskip("pymarc")
    for lib in (mrrc, pymarc):
        data = lib.Field(
            "245", indicators=["1", "0"], subfields=[lib.Subfield("a", "T")]
        )
        control = lib.Field("001", data="x")
        data.tag = "001"
        control.tag = "245"
        assert not data.is_control_field()
        assert control.is_control_field()
        assert data.tag == "001" and control.tag == "245"
