"""``str(record)``, ``record_to_xml``, and ``parse_xml_to_array``,
compared with pymarc.

``str()`` of a Record, AuthorityRecord, or HoldingsRecord is pymarc's
MARCMaker-style text, ``record_to_xml`` returns the bytes pymarc's function
of the same name returns, and ``parse_xml_to_array`` reads MARCXML as
pymarc's does, including its ``strict`` and ``normalize_form`` options.
"""

from __future__ import annotations

import functools
import io
from pathlib import Path

import pytest

import mrrc

pymarc = pytest.importorskip("pymarc")

_DATA = Path(__file__).resolve().parents[1] / "data"
# 1k_records.mrc holds the first 1,000 records of 5k_records.mrc and
# 10k_records.mrc, which come from the same generator; the comparisons leave
# the two larger files out to keep the run short.
_FIXTURES = [
    p
    for p in sorted((_DATA / "fixtures").glob("*.mrc"))
    if p.name not in {"5k_records.mrc", "10k_records.mrc"}
]
_LEADER = "00000cam a2200000 a 4500"
_MARC_NS = "http://www.loc.gov/MARC21/slim"

# pymarc's Record is its own iterator (``__iter__`` resets one position
# counter), so threads iterating the same cached pymarc record interfere
# with each other. Tests that iterate ``_pairs`` records in pymarc run on
# one thread under pytest-run-parallel.
_ITERATES_SHARED_PYMARC_RECORDS = pytest.mark.thread_unsafe(
    reason="iterates pymarc records shared between threads"
)


@functools.cache
def _pairs(path):
    """The records of a fixture as read by pymarc and by mrrc. The tests
    read them without changing them."""
    with open(path, "rb") as fh:
        expected = list(pymarc.MARCReader(fh))
    actual = list(mrrc.MARCReader(str(path)))
    return tuple(zip(expected, actual, strict=True))


def _pymarc_copy(record):
    """A pymarc record with the leader and fields of an mrrc record of any
    type, read from its MARC-in-JSON."""
    return pymarc.parse_json_to_array(io.StringIO(record.as_json()))[0]


def _typed_records():
    with open(_DATA / "simple_authority.mrc", "rb") as fh:
        authority = list(mrrc.AuthorityMARCReader(fh))
    with open(_DATA / "simple_holdings.mrc", "rb") as fh:
        holdings = list(mrrc.HoldingsMARCReader(fh))
    assert authority and holdings
    return authority + holdings


def _content(record):
    """Leader and fields of an mrrc or pymarc record, in order."""
    fields = record.fields if isinstance(record, pymarc.Record) else record
    return (
        str(record.leader),
        [
            (f.tag, f.data)
            if f.is_control_field()
            else (
                f.tag,
                f.indicator1,
                f.indicator2,
                [tuple(s) for s in f],
            )
            for f in fields
        ],
    )


def _records_with(fields):
    """A pymarc record and an mrrc record with the same leader and
    ``fields``: ``(tag, data)`` for a control field, ``(tag, ind1, ind2,
    [(code, value), ...])`` for a data field."""
    expected = pymarc.Record(leader=_LEADER)
    actual = mrrc.Record(leader=_LEADER)
    for spec in fields:
        if len(spec) == 2:
            tag, data = spec
            expected.add_field(pymarc.Field(tag=tag, data=data))
            actual.add_field(mrrc.Field(tag, data=data))
        else:
            tag, ind1, ind2, subfields = spec
            expected.add_field(
                pymarc.Field(
                    tag=tag,
                    indicators=pymarc.Indicators(ind1, ind2),
                    subfields=[pymarc.Subfield(c, v) for c, v in subfields],
                )
            )
            actual.add_field(
                mrrc.Field(
                    tag,
                    indicators=[ind1, ind2],
                    subfields=[mrrc.Subfield(c, v) for c, v in subfields],
                )
            )
    # pymarc's Record() sets leader positions 10-11 and 20-23, as mrrc does.
    assert str(expected.leader) == str(actual.leader)
    return expected, actual


# Values that exercise every escape ElementTree writes, characters outside
# ASCII inside and outside the Basic Multilingual Plane, empty values, a
# field with no subfields, and blank indicators.
_AWKWARD_FIELDS = [
    ("001", "id 1 & <2>"),
    ("003", ""),
    ("005", "  "),
    ("008", 'a "b"\tc\r\nd'),
    ("245", "1", "0", [("a", 'Caf\u00e9 & "tea" <\u4e2d\u6587>'), ("b", "")]),
    ("246", " ", " ", []),
    ("500", " ", "1", [("a", "line\r\nbreak\ttab \U0001f600")]),
    ("650", "\\", " ", [("&", "amp code"), ('"', "quote code")]),
    (
        "880",
        "1",
        " ",
        [("6", "245-01"), ("a", "\u0645\u0631\u062d\u0628\u0627")],
    ),
]


class TestStr:
    @pytest.mark.parametrize("path", _FIXTURES, ids=lambda p: p.name)
    def test_matches_pymarc_on_fixture_records(self, path):
        for expected, actual in _pairs(path):
            assert str(actual) == str(expected)

    def test_matches_pymarc_on_authority_and_holdings_records(self):
        for record in _typed_records():
            text = str(record)
            assert text == str(_pymarc_copy(record))
            assert text.startswith(f"=LDR  {record.leader}\n")

    def test_matches_pymarc_on_awkward_values(self):
        expected, actual = _records_with(_AWKWARD_FIELDS)
        assert str(actual) == str(expected)

    def test_record_with_no_fields(self):
        expected, actual = _records_with([])
        assert str(actual) == str(expected) == f"=LDR  {_LEADER}\n"

    def test_shows_leader_edits(self):
        record = mrrc.Record(leader=_LEADER)
        record.leader.record_status = "d"
        assert str(record).startswith("=LDR  00000dam a2200000 a 4500\n")
        for typed in _typed_records():
            typed.leader.record_status = "d"
            assert str(typed).splitlines()[0] == f"=LDR  {typed.leader}"
            assert str(typed.leader)[5] == "d"

    def test_text_form(self):
        _, record = _records_with(
            [("008", "850101s  ab"), ("100", "1", " ", [("a", "Smith")])]
        )
        assert str(record) == (
            f"=LDR  {_LEADER}\n=008  850101s\\\\ab\n=100  1\\$aSmith\n"
        )

    def test_repr_is_unchanged(self):
        _, record = _records_with([("245", "1", "0", [("a", "T")])])
        assert repr(record).startswith("<Record ")


class TestRecordToXml:
    @_ITERATES_SHARED_PYMARC_RECORDS
    @pytest.mark.parametrize("path", _FIXTURES, ids=lambda p: p.name)
    @pytest.mark.parametrize("namespace", [False, True])
    def test_matches_pymarc_on_fixture_records(self, path, namespace):
        for expected, actual in _pairs(path):
            assert mrrc.record_to_xml(
                actual, namespace=namespace
            ) == pymarc.record_to_xml(expected, namespace=namespace)

    @pytest.mark.parametrize("namespace", [False, True])
    def test_matches_pymarc_on_authority_and_holdings_records(self, namespace):
        for record in _typed_records():
            assert mrrc.record_to_xml(
                record, namespace=namespace
            ) == pymarc.record_to_xml(
                _pymarc_copy(record), namespace=namespace
            )

    @pytest.mark.parametrize("namespace", [False, True])
    def test_matches_pymarc_on_awkward_values(self, namespace):
        expected, actual = _records_with(_AWKWARD_FIELDS)
        assert mrrc.record_to_xml(
            actual, namespace=namespace
        ) == pymarc.record_to_xml(expected, namespace=namespace)

    @pytest.mark.parametrize("namespace", [False, True])
    def test_writes_control_fields_before_data_fields(self, namespace):
        """The MARCXML schema puts every controlfield before every
        datafield. pymarc writes the fields in record order; mrrc writes
        what pymarc writes for the record with its control fields first,
        and leaves the record's order unchanged."""
        fields = [
            ("245", "1", "0", [("a", "Title")]),
            ("001", "x"),
            ("650", " ", "0", [("a", "Subject")]),
            ("005", "y"),
        ]
        _, actual = _records_with(fields)
        in_order, _ = _records_with(
            [f for f in fields if len(f) == 2]
            + [f for f in fields if len(f) != 2]
        )

        assert mrrc.record_to_xml(
            actual, namespace=namespace
        ) == pymarc.record_to_xml(in_order, namespace=namespace)
        assert [f.tag for f in actual.get_fields()] == [
            "245",
            "001",
            "650",
            "005",
        ]

    def test_signature_and_output_form(self):
        expected, actual = _records_with([("001", "x")])
        plain = mrrc.record_to_xml(actual)
        assert isinstance(plain, bytes)
        assert plain == (
            b"<record><leader>" + _LEADER.encode() + b"</leader>"
            b'<controlfield tag="001">x</controlfield></record>'
        )
        assert mrrc.record_to_xml(actual, True, True) == pymarc.record_to_xml(
            expected, True, True
        )
        assert mrrc.record_to_xml(actual, quiet=True) == plain
        with_ns = mrrc.record_to_xml(actual, namespace=True)
        assert with_ns.startswith(
            b'<record xmlns="http://www.loc.gov/MARC21/slim" '
            b'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" '
            b'xsi:schemaLocation="http://www.loc.gov/MARC21/slim '
            b'http://www.loc.gov/standards/marcxml/schema/MARC21slim.xsd">'
        )

    def test_reads_leader_edits(self):
        record = mrrc.Record(leader=_LEADER)
        record.leader.record_status = "d"
        assert b"<leader>00000dam a2200000 a 4500</leader>" in (
            mrrc.record_to_xml(record)
        )

    def test_rejects_other_objects(self):
        with pytest.raises(TypeError):
            mrrc.record_to_xml("not a record")

    def test_output_reads_back(self):
        """Both libraries read the bytes back to the same record. XML
        reads a carriage return written in text as a newline."""
        _, record = _records_with(_AWKWARD_FIELDS)
        for namespace in (False, True):
            xml = mrrc.record_to_xml(record, namespace=namespace)
            (reread,) = mrrc.parse_xml_to_array(io.BytesIO(xml))
            (expected,) = pymarc.parse_xml_to_array(io.BytesIO(xml))
            assert _content(reread) == _content(expected)
            assert reread["008"].data == 'a "b"\tc\nd'
            assert reread["245"]["a"] == record["245"]["a"]


def _collection(records):
    return (
        f'<collection xmlns="{_MARC_NS}">'.encode()
        + b"".join(pymarc.record_to_xml(r) for r in records)
        + b"</collection>"
    )


_BODY = (
    f"<leader>{_LEADER}</leader>"
    '<controlfield tag="001">x</controlfield>'
    '<datafield tag="245" ind1="1" ind2="0">'
    '<subfield code="a">Cafe\u0301 \ufb01</subfield></datafield>'
)
_PARSE_CASES = {
    "default namespace": (
        f'<collection xmlns="{_MARC_NS}"><record>{_BODY}</record></collection>'
    ),
    "prefixed": (
        f'<marc:collection xmlns:marc="{_MARC_NS}"><marc:record>'
        + _BODY.replace("<", "<marc:").replace("<marc:/", "</marc:")
        + "</marc:record></marc:collection>"
    ),
    "no namespace": f"<collection><record>{_BODY}</record></collection>",
    "other namespace": (
        '<collection xmlns="http://example.org/x">'
        f"<record>{_BODY}</record></collection>"
    ),
    "bare record": f'<record xmlns="{_MARC_NS}">{_BODY}</record>',
    "no indicators": (
        f"<collection><record><leader>{_LEADER}</leader>"
        '<datafield tag="245"><subfield code="a">T</subfield></datafield>'
        "</record></collection>"
    ),
    "mixed namespaces": (
        f'<collection xmlns="{_MARC_NS}" xmlns:x="http://example.org/x">'
        f"<x:note>skipped</x:note><record>{_BODY}</record></collection>"
    ),
    "pretty printed": (
        f"<collection>\n  <record>\n    <leader>{_LEADER}</leader>\n"
        '    <datafield tag="245" ind1="1" ind2="0">\n'
        '      <subfield code="a">T</subfield>\n'
        "    </datafield>\n  </record>\n</collection>"
    ),
}


class TestParseXmlToArray:
    @pytest.mark.parametrize("case", list(_PARSE_CASES))
    @pytest.mark.parametrize("strict", [False, True])
    @pytest.mark.parametrize("normalize_form", [None, "NFC", "NFKD"])
    def test_matches_pymarc(self, case, strict, normalize_form):
        xml = _PARSE_CASES[case]
        expected = pymarc.parse_xml_to_array(
            io.StringIO(xml), strict=strict, normalize_form=normalize_form
        )
        actual = mrrc.parse_xml_to_array(
            io.StringIO(xml), strict=strict, normalize_form=normalize_form
        )
        assert [_content(r) for r in actual] == [_content(r) for r in expected]

    @_ITERATES_SHARED_PYMARC_RECORDS
    @pytest.mark.parametrize("path", _FIXTURES, ids=lambda p: p.name)
    @pytest.mark.parametrize("strict", [False, True])
    def test_matches_pymarc_on_fixture_records(self, path, strict):
        xml = _collection(expected for expected, _ in _pairs(path))
        expected = pymarc.parse_xml_to_array(io.BytesIO(xml), strict=strict)
        actual = mrrc.parse_xml_to_array(io.BytesIO(xml), strict=strict)
        assert [_content(r) for r in actual] == [_content(r) for r in expected]

    @_ITERATES_SHARED_PYMARC_RECORDS
    @pytest.mark.parametrize("normalize_form", ["NFC", "NFKD"])
    def test_normalizes_fixture_records_as_pymarc_does(self, normalize_form):
        path = _DATA / "fixtures" / "realistic.mrc"
        xml = _collection(expected for expected, _ in _pairs(path)[:300])
        expected = pymarc.parse_xml_to_array(
            io.BytesIO(xml), normalize_form=normalize_form
        )
        actual = mrrc.parse_xml_to_array(
            io.BytesIO(xml), normalize_form=normalize_form
        )
        assert [_content(r) for r in actual] == [_content(r) for r in expected]

    def test_rejects_an_unknown_normalization_form(self):
        xml = _PARSE_CASES["default namespace"]
        with pytest.raises(ValueError) as expected:
            pymarc.parse_xml_to_array(io.StringIO(xml), normalize_form="NFX")
        with pytest.raises(ValueError) as actual:
            mrrc.parse_xml_to_array(io.StringIO(xml), normalize_form="NFX")
        assert str(actual.value) == str(expected.value)

    def test_reads_text_bytes_paths_and_files(self, tmp_path):
        xml = _PARSE_CASES["default namespace"]
        path = tmp_path / "records.xml"
        path.write_text(xml, encoding="utf-8")
        expected = [_content(r) for r in mrrc.parse_xml_to_array(xml)]
        assert len(expected) == 1
        for source in (
            xml.encode(),
            path,
            str(path),
            io.StringIO(xml),
            io.BytesIO(xml.encode()),
        ):
            records = mrrc.parse_xml_to_array(source)
            assert [_content(r) for r in records] == expected

    def test_xml_to_records_strict(self):
        assert (
            mrrc.xml_to_records(_PARSE_CASES["no namespace"], strict=True)
            == []
        )
        assert len(mrrc.xml_to_records(_PARSE_CASES["no namespace"])) == 1
        (record,) = mrrc.xml_to_records(
            _PARSE_CASES["mixed namespaces"], strict=True
        )
        assert record["001"].data == "x"


def test_marcxml_reader_keeps_field_text_that_looks_like_markup():
    record = mrrc.Record()
    record.add_field(
        mrrc.Field(
            "245",
            indicators=["1", "0"],
            subfields=[
                mrrc.Subfield("a", 'see xmlns="http://x" here'),
                mrrc.Subfield("b", "a <b:c> tag"),
            ],
        )
    )
    back = mrrc.xml_to_record(record.to_xml())
    assert back["245"]["a"] == 'see xmlns="http://x" here'
    assert back["245"]["b"] == "a <b:c> tag"


_XML_LEADER = "<leader>00000nam a2200000   4500</leader>"


def _marcxml(datafield):
    return (
        '<collection xmlns="http://www.loc.gov/MARC21/slim">'
        f"<record>{_XML_LEADER}{datafield}</record></collection>"
    )


@pytest.mark.parametrize(
    ("datafield", "message"),
    [
        (
            '<datafield tag="245" ind1="10" ind2="0">'
            '<subfield code="a">T</subfield></datafield>',
            'datafield 245: ind1 "10" is not one character',
        ),
        (
            '<datafield tag="245" ind1="1" ind2="07">'
            '<subfield code="a">T</subfield></datafield>',
            'datafield 245: ind2 "07" is not one character',
        ),
        (
            '<datafield tag="245" ind1="1" ind2="0">'
            '<subfield code="ab">T</subfield></datafield>',
            'datafield 245: subfield code "ab" is not one character',
        ),
        (
            '<datafield tag="245" ind1="1" ind2="0">'
            '<subfield code="">T</subfield></datafield>',
            'datafield 245: subfield code "" is not one character',
        ),
    ],
)
def test_marcxml_reader_rejects_codes_and_indicators_not_one_character(
    datafield, message
):
    xml = _marcxml(datafield)
    for read in (
        mrrc.xml_to_record,
        mrrc.xml_to_records,
        mrrc.parse_xml_to_array,
        functools.partial(mrrc.parse_xml_to_array, strict=True),
    ):
        with pytest.raises(mrrc.XmlError) as excinfo:
            read(xml)
        assert message in str(excinfo.value)
        assert excinfo.value.record_index == 1


def test_marcxml_reader_reads_an_empty_indicator_as_blank():
    xml = _marcxml(
        '<datafield tag="245" ind1="" ind2="0">'
        '<subfield code="a">T</subfield></datafield>'
    )
    (record,) = mrrc.parse_xml_to_array(xml)
    assert record["245"].indicators == (" ", "0")
