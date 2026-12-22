"""MODS round trip of main entry (1XX) and added entry (7XX) names.

The main entry is written as ``<name usage="primary">`` and read back
into the same 1XX tag, following the Library of Congress MARC to MODS
and MODS to MARC mappings.
"""

import pytest

import mrrc


def _name_field(tag, ind1, subfields):
    return mrrc.Field(
        tag,
        indicators=[ind1, " "],
        subfields=[mrrc.Subfield(code, value) for code, value in subfields],
    )


def _record(*fields):
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="mods-test"))
    for field in fields:
        record.add_field(field)
    record.add_field(
        mrrc.Field(
            "245",
            indicators=["1", "0"],
            subfields=[mrrc.Subfield("a", "Title")],
        )
    )
    return record


def _name_fields(record):
    """Tag and (code, value) pairs of each 1XX and 7XX field, in code order."""
    return [
        (f.tag, [(code, v) for code in "adej" for v in f.get_subfields(code)])
        for f in record.get_fields()
        if f.tag[0] in "17"
    ]


@pytest.mark.parametrize(
    ("tag", "ind1", "subfields", "expected"),
    [
        (
            "100",
            "1",
            [("a", "Smith, Jane,"), ("d", "1950-")],
            [("a", "Smith, Jane,"), ("d", "1950-")],
        ),
        # A role term drops its trailing punctuation.
        (
            "100",
            "1",
            [("a", "Smith, Jane,"), ("e", "author.")],
            [("a", "Smith, Jane,"), ("e", "author")],
        ),
        (
            "110",
            "2",
            [("a", "Library of Congress.")],
            [("a", "Library of Congress.")],
        ),
        (
            "110",
            "2",
            [("a", "Library of Congress."), ("e", "issuing body.")],
            [("a", "Library of Congress."), ("e", "issuing body")],
        ),
        # A meeting name is one namePart, so its subfields join in `$a`.
        (
            "111",
            "2",
            [("a", "Symposium on Rust"), ("d", "2024")],
            [("a", "Symposium on Rust 2024")],
        ),
        (
            "111",
            "2",
            [("a", "Symposium on Rust"), ("j", "author.")],
            [("a", "Symposium on Rust"), ("j", "author")],
        ),
    ],
)
def test_main_entry_round_trips_to_same_tag(tag, ind1, subfields, expected):
    record = _record(_name_field(tag, ind1, subfields))
    xml = mrrc.record_to_mods(record)
    assert xml.count('usage="primary"') == 1
    restored = mrrc.mods_to_record(xml)
    assert _name_fields(restored) == [(tag, expected)]


def test_record_to_mods_and_to_mods_agree():
    record = _record(_name_field("100", "1", [("a", "Smith, Jane")]))
    assert record.to_mods() == mrrc.record_to_mods(record)


def test_main_and_added_entries_keep_their_tags():
    record = _record(
        _name_field("100", "1", [("a", "Smith, Jane,"), ("e", "author.")]),
        _name_field("700", "1", [("a", "Jones, Bob,"), ("e", "editor.")]),
        _name_field("710", "2", [("a", "University Press")]),
        _name_field("711", "2", [("a", "Rust Conference"), ("j", "host.")]),
    )
    restored = mrrc.mods_to_record(record.to_mods())
    assert [tag for tag, _ in _name_fields(restored)] == [
        "100",
        "700",
        "710",
        "711",
    ]


def test_usage_primary_name_becomes_main_entry():
    xml = """<mods xmlns="http://www.loc.gov/mods/v3">
      <name type="personal">
        <namePart>Jones, Bob</namePart>
        <role><roleTerm type="text">creator</roleTerm></role>
      </name>
      <name type="conference" usage="primary">
        <namePart>Rust Conference</namePart>
      </name>
    </mods>"""
    restored = mrrc.mods_to_record(xml)
    # The reader writes fields in tag order.
    assert [f.tag for f in restored.get_fields()] == ["111", "700"]
