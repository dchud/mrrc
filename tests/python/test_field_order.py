"""Field order: records keep their fields in the order they are read or
added, as pymarc's ``Record.fields`` list does.

Records whose tags repeat with other fields in between (UNIMARC 4XX/7XX
pairs linked by ``$9``, 880 fields next to the fields they render, 5XX/6XX
runs in cataloging order) must read, look up, and write in that order.
The comparisons run against pymarc, which keeps fields in a list; the
``importorskip`` guard covers environments installed without the
``oracle`` extra.
"""

from __future__ import annotations

import io
import random

import pytest

import mrrc
from mrrc import Field, Record, Subfield

pymarc = pytest.importorskip("pymarc")

# Tags of the record from the field-order bug report: UNIMARC 423/701
# pairs linked by $9, alternating.
ISSUE_TAGS = ["001", "200", "423", "701", "423", "701"]


def _pymarc_record(leader: str, spec: list[tuple[str, str]]):
    """A pymarc record with one field per ``(tag, value)`` in ``spec``:
    a control field for a control tag, else a data field whose ``$a`` is
    ``value``."""
    record = pymarc.Record(leader=leader)
    for tag, value in spec:
        if tag < "010" and tag.isdigit():
            record.add_field(pymarc.Field(tag=tag, data=value))
        else:
            record.add_field(
                pymarc.Field(
                    tag=tag,
                    indicators=[" ", " "],
                    subfields=[pymarc.Subfield("a", value)],
                )
            )
    return record


def _spec(tags: list[str]) -> list[tuple[str, str]]:
    """Give each tag a distinct value so fields with equal tags differ."""
    return [(tag, f"{tag}-{i}") for i, tag in enumerate(tags)]


def _pymarc_entries(record) -> list[tuple[str, str]]:
    """``(tag, value)`` per field in record order: the data of a control
    field, ``$a`` of a data field."""
    return [
        (f.tag, f.data if f.is_control_field() else f["a"])
        for f in record.fields
    ]


def _mrrc_entries(fields) -> list[tuple[str, str]]:
    return [
        (f.tag, f.data if f.is_control_field() else f["a"]) for f in fields
    ]


def _issue_record_bytes() -> bytes:
    record = pymarc.Record(leader="00000nam a2200000 i 4500")
    record.add_field(pymarc.Field(tag="001", data="FRBNF123"))
    record.add_field(
        pymarc.Field(
            tag="200",
            indicators=[" ", " "],
            subfields=[pymarc.Subfield("a", "Title")],
        )
    )
    for link in ("1", "2"):
        for tag in ("423", "701"):
            record.add_field(
                pymarc.Field(
                    tag=tag,
                    indicators=[" ", " "],
                    subfields=[
                        pymarc.Subfield("9", link),
                        pymarc.Subfield("a", f"{tag} {link}"),
                    ],
                )
            )
    return record.as_marc()


class TestReadersKeepRecordOrder:
    def test_issue_example_reads_and_rewrites_unchanged(self):
        data = _issue_record_bytes()
        expected = next(iter(pymarc.MARCReader(io.BytesIO(data))))

        record = next(iter(mrrc.MARCReader(io.BytesIO(data))))

        assert [f.tag for f in record.fields()] == ISSUE_TAGS
        assert [f.tag for f in record.fields()] == [
            f.tag for f in expected.fields
        ]
        assert [f["9"] for f in record.get_fields("423", "701")] == [
            "1",
            "1",
            "2",
            "2",
        ]
        assert record.as_marc() == data

    def test_bibliographic_reader_matches_pymarc(self):
        tags = ["001", "005", "008", "650", "245", "500", "650", "880"]
        tags += ["504", "500", "700", "880", "700", "245"]
        expected = _pymarc_record("00000nam a2200000 i 4500", _spec(tags))
        data = expected.as_marc()

        record = next(iter(mrrc.MARCReader(io.BytesIO(data))))

        assert _mrrc_entries(record.get_fields()) == _pymarc_entries(expected)
        assert record.as_dict()["fields"] == expected.as_dict()["fields"]

    @pytest.mark.parametrize(
        ("reader", "leader", "tags"),
        [
            (
                mrrc.AuthorityMARCReader,
                "00000nz  a2200000n  4500",
                ["001", "100", "400", "500", "400", "670", "500", "670"],
            ),
            (
                mrrc.HoldingsMARCReader,
                "00000ny  a2200000   4500",
                ["001", "852", "863", "866", "852", "863", "866"],
            ),
        ],
    )
    def test_authority_and_holdings_readers_match_pymarc(
        self, reader, leader, tags
    ):
        expected = _pymarc_record(leader, _spec(tags))
        data = expected.as_marc()
        expected_control = [
            (f.tag, f.data) for f in expected.fields if f.is_control_field()
        ]
        expected_data = [
            (f.tag, f["a"])
            for f in expected.fields
            if not f.is_control_field()
        ]

        record = next(iter(reader(io.BytesIO(data))))

        assert record.control_fields() == expected_control
        assert [
            (f.tag, f.get_subfields("a")[0]) for f in record.fields()
        ] == expected_data
        assert [
            f.get_subfields("a")[0] for f in record.get_fields(tags[2])
        ] == [value for tag, value in expected_data if tag == tags[2]]

    def test_marcxml_reader_matches_pymarc(self):
        tags = ["001", "008", "650", "245", "650", "700", "100", "700"]
        expected = _pymarc_record("00000nam a2200000 i 4500", _spec(tags))
        xml = pymarc.record_to_xml(expected, namespace=True).decode()

        record = mrrc.xml_to_record(xml)

        assert _mrrc_entries(record.get_fields()) == _pymarc_entries(expected)


class TestLookupsKeepRecordOrder:
    @pytest.fixture
    def records(self):
        tags = ["001", "245", "650", "500", "600", "651", "520", "650"]
        tags += ["700", "830", "710", "490", "700", "500", "655"]
        expected = _pymarc_record("00000nam a2200000 i 4500", _spec(tags))
        record = next(iter(mrrc.MARCReader(io.BytesIO(expected.as_marc()))))
        return record, expected

    def test_get_fields_with_several_tags(self, records):
        record, expected = records
        wanted = ("700", "650", "001", "710")
        assert _mrrc_entries(record.get_fields(*wanted)) == _mrrc_entries(
            expected.get_fields(*wanted)
        )

    @pytest.mark.parametrize(
        "name", ["subjects", "notes", "addedentries", "series"]
    )
    def test_tag_group_properties(self, records, name):
        record, expected = records
        assert _mrrc_entries(getattr(record, name)) == _mrrc_entries(
            getattr(expected, name)
        )

    def test_getitem_returns_first_field_in_record_order(self, records):
        record, expected = records
        assert record["650"]["a"] == expected["650"]["a"]
        assert record["700"]["a"] == expected["700"]["a"]
        assert record.get_field("500")["a"] == expected.get("500")["a"]


class TestTagLookupsCoverBothKinds:
    """``in``, ``record[tag]``, and ``remove_fields`` find a field by its
    tag, whether it is a control field or a data field."""

    def test_control_field_with_a_data_field_tag(self):
        record = Record(fields=[_mrrc_field("245", "Title")])
        record.add_control_field("010", "control")

        assert "010" in record
        assert record["010"].data == "control"
        record.remove_fields("010")
        assert "010" not in record
        assert [f.tag for f in record.get_fields()] == ["245"]

    def test_data_field_with_a_control_field_tag(self):
        # Field("001", ...) always builds a control field, as in pymarc,
        # but MARCXML can carry a datafield with a control field tag.
        record = mrrc.xml_to_record(
            '<record xmlns="http://www.loc.gov/MARC21/slim">'
            "<leader>00000nam a2200000 i 4500</leader>"
            '<datafield tag="001" ind1=" " ind2=" ">'
            '<subfield code="a">x</subfield></datafield></record>'
        )

        assert "001" in record
        assert record["001"]["a"] == "x"
        record.remove_field("001")
        assert "001" not in record
        assert record.get_fields() == []


class TestOrderedAndGroupedInsertion:
    @pytest.mark.parametrize(
        "method", ["add_ordered_field", "add_grouped_field"]
    )
    def test_matches_pymarc_placement(self, method):
        rng = random.Random(496)
        pool = ["001", "003", "008", "100", "245", "260", "500", "504"]
        pool += ["600", "650", "651", "700", "710", "880", "999", "ABC"]
        for _ in range(50):
            start = [rng.choice(pool) for _ in range(rng.randint(0, 10))]
            additions = [rng.choice(pool) for _ in range(rng.randint(1, 6))]
            expected = _pymarc_record("00000nam a2200000 i 4500", _spec(start))
            record = Record(
                fields=[_mrrc_field(t, v) for t, v in _spec(start)]
            )
            for i, tag in enumerate(additions):
                value = f"added-{i}"
                getattr(expected, method)(
                    _pymarc_record(
                        "00000nam a2200000 i 4500", [(tag, value)]
                    ).fields[0]
                )
                getattr(record, method)(_mrrc_field(tag, value))
            assert _mrrc_entries(record.get_fields()) == _pymarc_entries(
                expected
            ), (start, additions)

    def test_insertion_before_the_end_keeps_handles(self):
        """Handles follow their fields past an insertion before them."""
        record = Record(
            fields=[_mrrc_field(t, v) for t, v in _spec(["001", "245", "650"])]
        )
        handle = record["650"]
        record.add_ordered_field(_mrrc_field("100", "Author"))
        assert handle["a"] == "650-2"
        handle["a"] = "Changed"
        assert record["650"]["a"] == "Changed"

    def test_insertion_at_the_end_keeps_handles(self):
        record = Record(
            fields=[_mrrc_field(t, v) for t, v in _spec(["001", "245", "650"])]
        )
        handle = record["650"]
        record.add_ordered_field(_mrrc_field("700", "Added"))
        record.add_field(_mrrc_field("500", "Note"))
        assert handle["a"] == "650-2"
        handle["a"] = "Changed"
        assert [f.tag for f in record.get_fields()] == [
            "001",
            "245",
            "650",
            "700",
            "500",
        ]
        assert record.get_fields("650")[0]["a"] == "Changed"


class TestHandlesAmongRepeatedTags:
    def test_write_through_reaches_the_handles_own_field(self):
        record = next(iter(mrrc.MARCReader(io.BytesIO(_issue_record_bytes()))))
        second_423 = record.get_fields("423")[1]
        second_423["a"] = "Changed"

        assert [f["a"] for f in record.get_fields("423", "701")] == [
            "423 1",
            "701 1",
            "Changed",
            "701 2",
        ]
        assert [f.tag for f in record.fields()] == ISSUE_TAGS

    def test_remove_field_removes_the_handles_own_field(self):
        record = next(iter(mrrc.MARCReader(io.BytesIO(_issue_record_bytes()))))
        record.remove_field(record.get_fields("701")[0])

        assert [f.tag for f in record.fields()] == [
            "001",
            "200",
            "423",
            "423",
            "701",
        ]
        assert record.get_fields("701")[0]["9"] == "2"


def _mrrc_field(tag: str, value: str) -> Field:
    if tag < "010" and tag.isdigit():
        return Field(tag, data=value)
    return Field(tag, " ", " ", subfields=[Subfield("a", value)])
