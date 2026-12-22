"""MARC-in-JSON reading and writing, compared with pymarc.

mrrc reads and writes JSON only as MARC-in-JSON, the form pymarc's
``Record.as_json``, ``Record.as_dict``, ``JSONReader``, ``JSONWriter``, and
``parse_json_to_array`` use. These tests check that every fixture record
survives a round trip unchanged, that pymarc reads what mrrc writes and mrrc
reads what pymarc writes, and that the readers and writers behave as
pymarc's do.
"""

from __future__ import annotations

import io
import json
from pathlib import Path

import pytest

import mrrc

_DATA = Path(__file__).resolve().parents[1] / "data"
_FIXTURES = sorted((_DATA / "fixtures").glob("*.mrc"))
# 1k_records.mrc holds the first 1,000 records of 5k_records.mrc and
# 10k_records.mrc, which come from the same generator; the pymarc comparisons
# leave the two larger files out to keep the run short.
_PYMARC_FIXTURES = [
    p for p in _FIXTURES if p.name not in {"5k_records.mrc", "10k_records.mrc"}
]
_AUTHORITY = _DATA / "simple_authority.mrc"
_HOLDINGS = _DATA / "simple_holdings.mrc"
_LEADER = "00000cam a2200000 a 4500"


def _content(record):
    """Leader and fields of an mrrc record, in order, for exact comparison."""
    return (
        str(record.leader),
        [
            (f.tag, f.data)
            if f.is_control_field()
            else (f.tag, f.indicator1, f.indicator2, [tuple(s) for s in f])
            for f in record
        ],
    )


def _pymarc_content(record):
    """Leader and fields of a pymarc record, in the same shape as _content."""
    return (
        str(record.leader),
        [
            (f.tag, f.data)
            if f.is_control_field()
            else (
                f.tag,
                f.indicator1,
                f.indicator2,
                [tuple(s) for s in f.subfields],
            )
            for f in record.fields
        ],
    )


def _same_record(rebuilt, record):
    """Assert two mrrc records have the same leader and the same fields,
    indicators, and subfields, in the same order."""
    assert str(rebuilt.leader) == str(record.leader)
    assert rebuilt.as_marc() == record.as_marc()


def _mrrc_records(path):
    return list(mrrc.MARCReader(str(path)))


def _pymarc_records(path):
    pymarc = pytest.importorskip("pymarc")
    with open(path, "rb") as fh:
        return list(pymarc.MARCReader(fh))


def _write_mrrc(records):
    out = io.StringIO()
    writer = mrrc.JSONWriter(out)
    for record in records:
        writer.write(record)
    writer.close(close_fh=False)
    return out.getvalue()


def _write_pymarc(records):
    pymarc = pytest.importorskip("pymarc")
    out = io.StringIO()
    writer = pymarc.JSONWriter(out)
    for record in records:
        writer.write(record)
    writer.close(close_fh=False)
    return out.getvalue()


def _record(*fields, leader=_LEADER):
    record = mrrc.Record(mrrc.Leader(leader))
    for field in fields:
        record.add_field(field)
    return record


def _data_field(tag, ind1, ind2, *pairs):
    return mrrc.Field(
        tag,
        indicators=[ind1, ind2],
        subfields=[mrrc.Subfield(code, value) for code, value in pairs],
    )


# ---------------------------------------------------------------------------
# Round trip
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("path", _FIXTURES, ids=lambda p: p.name)
def test_every_fixture_record_round_trips(path):
    records = _mrrc_records(path)
    assert records
    for record in records:
        _same_record(mrrc.json_to_record(record.as_json()), record)
    rebuilt = list(mrrc.JSONReader(_write_mrrc(records)))
    assert len(rebuilt) == len(records)
    for again, record in zip(rebuilt, records, strict=True):
        _same_record(again, record)
    # Spot-check the field-by-field comparison that as_marc() stands in for.
    for again, record in zip(rebuilt[:50], records[:50], strict=True):
        assert _content(again) == _content(record)


def test_fixtures_include_repeated_subfield_codes():
    repeated = 0
    for record in _mrrc_records(_DATA / "fixtures" / "fidelity_test_100.mrc"):
        for field in record:
            if not field.is_control_field():
                codes = [code for code, _ in field]
                repeated += len(codes) != len(set(codes))
    assert repeated > 0


@pytest.mark.parametrize(
    ("path", "reader"),
    [
        (_AUTHORITY, mrrc.AuthorityMARCReader),
        (_HOLDINGS, mrrc.HoldingsMARCReader),
    ],
    ids=["authority", "holdings"],
)
def test_authority_and_holdings_records_round_trip(path, reader):
    records = list(reader(str(path)))
    assert records
    for record in records:
        rebuilt = mrrc.json_to_record(record.as_json())
        assert type(rebuilt) is mrrc.Record
        assert str(rebuilt.leader) == str(record.leader)
        assert rebuilt.as_dict() == record.as_dict()
        written = io.BytesIO()
        mrrc.MARCWriter(written).write(record)
        assert rebuilt.as_marc() == written.getvalue()
    rebuilt = list(mrrc.JSONReader(_write_mrrc(records)))
    assert [r.as_dict() for r in rebuilt] == [r.as_dict() for r in records]


@pytest.mark.parametrize(
    ("path", "reader"),
    [pytest.param(p, mrrc.MARCReader, id=p.name) for p in _FIXTURES]
    + [
        pytest.param(_AUTHORITY, mrrc.AuthorityMARCReader, id="authority"),
        pytest.param(_HOLDINGS, mrrc.HoldingsMARCReader, id="holdings"),
    ],
)
def test_as_dict_is_the_parsed_json_text(path, reader):
    """as_dict() builds its dict directly; it equals as_json() parsed, with
    the same key order at every level."""
    for record in reader(str(path)):
        parsed = json.loads(record.as_json())
        built = record.as_dict()
        assert built == parsed
        assert json.dumps(built) == json.dumps(parsed)


# ---------------------------------------------------------------------------
# Subfield order and repeated codes
# ---------------------------------------------------------------------------


def test_repeated_codes_and_subfield_order_are_kept():
    record = _record(
        _data_field(
            "650",
            " ",
            "0",
            ("a", "Cats"),
            ("x", "Behavior"),
            ("a", "Dogs"),
            ("z", "France"),
            ("a", ""),
            ("x", "History"),
        )
    )
    assert record.as_dict()["fields"] == [
        {
            "650": {
                "ind1": " ",
                "ind2": "0",
                "subfields": [
                    {"a": "Cats"},
                    {"x": "Behavior"},
                    {"a": "Dogs"},
                    {"z": "France"},
                    {"a": ""},
                    {"x": "History"},
                ],
            }
        }
    ]
    rebuilt = mrrc.json_to_record(record.as_json())
    assert [tuple(s) for s in rebuilt["650"]] == [
        ("a", "Cats"),
        ("x", "Behavior"),
        ("a", "Dogs"),
        ("z", "France"),
        ("a", ""),
        ("x", "History"),
    ]


def test_field_order_is_kept_with_control_fields_between_data_fields():
    record = _record(
        _data_field("245", "1", "0", ("a", "Title")),
        mrrc.Field("001", data="id-1"),
        _data_field("650", " ", "0", ("a", "First")),
        mrrc.Field("008", data="200101s2020    xxu"),
        _data_field("650", " ", "0", ("a", "Second")),
    )
    tags = [next(iter(f)) for f in record.as_dict()["fields"]]
    assert tags == ["245", "001", "650", "008", "650"]
    rebuilt = mrrc.json_to_record(record.as_json())
    assert _content(rebuilt) == _content(record)


def test_text_is_escaped_as_pymarc_escapes_it():
    pymarc = pytest.importorskip("pymarc")
    value = 'quote " backslash \\ tab \t nl \n del \x7f é € 😀 \x01'
    record = _record(_data_field("245", "1", "0", ("a", value), ("a", "x")))
    theirs = pymarc.Record(leader=_LEADER)
    theirs.add_field(
        pymarc.Field(
            tag="245",
            indicators=pymarc.Indicators("1", "0"),
            subfields=[
                pymarc.Subfield("a", value),
                pymarc.Subfield("a", "x"),
            ],
        )
    )
    assert record.as_json() == theirs.as_json()
    assert record.as_json(separators=(",", ":")) == theirs.as_json(
        separators=(",", ":")
    )
    assert record.as_json(indent=2) == theirs.as_json(indent=2)
    assert record.as_dict() == theirs.as_dict()
    assert record.as_json().isascii()
    rebuilt = mrrc.json_to_record(record.as_json())
    assert [s.value for s in rebuilt["245"]] == [value, "x"]


# ---------------------------------------------------------------------------
# Interoperation with pymarc
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    "path", [*_PYMARC_FIXTURES, _AUTHORITY, _HOLDINGS], ids=lambda p: p.name
)
def test_pymarc_and_mrrc_read_each_others_json(path):
    pymarc = pytest.importorskip("pymarc")
    ours = _mrrc_records(path)
    theirs = _pymarc_records(path)
    assert len(ours) == len(theirs)
    assert None not in theirs

    our_text = _write_mrrc(ours)
    their_text = _write_pymarc(theirs)
    assert our_text == their_text

    read_by_pymarc = list(pymarc.JSONReader(our_text))
    assert [_pymarc_content(r) for r in read_by_pymarc] == [
        _content(r) for r in ours
    ]
    read_by_mrrc = list(mrrc.JSONReader(their_text))
    assert [_content(r) for r in read_by_mrrc] == [
        _pymarc_content(r) for r in theirs
    ]
    for record, their_record in zip(ours, theirs, strict=True):
        assert record.as_json() == their_record.as_json()
        assert record.as_dict() == their_record.as_dict()


def test_mrrc_reads_indented_pymarc_json():
    pymarc = pytest.importorskip("pymarc")
    theirs = _pymarc_records(_DATA / "fixtures" / "fidelity_test_100.mrc")
    for their_record in theirs:
        text = their_record.as_json(indent=4, sort_keys=True)
        rebuilt = mrrc.json_to_record(text)
        assert _content(rebuilt) == _pymarc_content(their_record)
    text = json.dumps([r.as_dict() for r in theirs], indent=2)
    assert [_content(r) for r in mrrc.parse_json_to_array(text)] == [
        _pymarc_content(r)
        for r in pymarc.parse_json_to_array(io.StringIO(text))
    ]


# ---------------------------------------------------------------------------
# JSONReader, JSONWriter, and parse_json_to_array
# ---------------------------------------------------------------------------


@pytest.fixture
def two_records():
    return _mrrc_records(_DATA / "multi_records.mrc")[:2]


def test_json_writer_with_no_records_writes_an_empty_array():
    assert _write_mrrc([]) == "[]" == _write_pymarc([])


def test_json_writer_close_closes_the_file_handle(two_records):
    out = io.StringIO()
    writer = mrrc.JSONWriter(out)
    writer.write(two_records[0])
    writer.close()
    assert out.closed


def test_json_writer_ignores_writes_after_close(two_records):
    out = io.StringIO()
    writer = mrrc.JSONWriter(out)
    writer.write(two_records[0])
    writer.close(close_fh=False)
    writer.write(two_records[1])
    writer.close(close_fh=False)
    assert len(json.loads(out.getvalue())) == 1


def test_json_writer_as_context_manager(tmp_path, two_records):
    path = tmp_path / "records.json"
    with open(path, "w") as fh, mrrc.JSONWriter(fh) as writer:
        for record in two_records:
            writer.write(record)
    assert fh.closed
    assert [_content(r) for r in mrrc.JSONReader(str(path))] == [
        _content(r) for r in two_records
    ]


@pytest.mark.parametrize("value", [None, "text", {"leader": _LEADER}])
def test_json_writer_rejects_a_non_record(value):
    writer = mrrc.JSONWriter(io.StringIO())
    with pytest.raises(TypeError):
        writer.write(value)


def test_json_reader_accepts_one_record_object(two_records):
    pymarc = pytest.importorskip("pymarc")
    text = two_records[0].as_json()
    ours = list(mrrc.JSONReader(text))
    theirs = list(pymarc.JSONReader(text))
    assert [_content(r) for r in ours] == [_pymarc_content(r) for r in theirs]
    assert len(ours) == 1


def test_json_reader_inputs(tmp_path, two_records):
    text = _write_mrrc(two_records)
    path = tmp_path / "records.json"
    path.write_text(text)
    expected = [_content(r) for r in two_records]
    with open(path) as text_fh, open(path, "rb") as binary_fh:
        sources = [
            text,
            text.encode("utf-8"),
            text.encode("utf-16"),
            str(path),
            path,
            io.StringIO(text),
            io.BytesIO(text.encode("utf-8")),
            text_fh,
            binary_fh,
        ]
        for source in sources:
            records = list(mrrc.JSONReader(source))
            assert [_content(r) for r in records] == expected
            assert all(type(r) is mrrc.Record for r in records)
    assert [
        _content(r) for r in mrrc.parse_json_to_array(str(path))
    ] == expected
    assert [_content(r) for r in mrrc.parse_json_to_array(text)] == expected


def test_json_reader_rejects_other_input_types():
    with pytest.raises(TypeError):
        mrrc.JSONReader(42)


def test_json_reader_iterates_again_with_new_records(two_records):
    pymarc = pytest.importorskip("pymarc")
    text = _write_mrrc(two_records)
    reader = mrrc.JSONReader(text)
    first = list(reader)
    second = list(reader)
    assert [_content(r) for r in first] == [_content(r) for r in second]
    assert all(a is not b for a, b in zip(first, second, strict=True))
    first[0].add_field(_data_field("500", " ", " ", ("a", "Note")))
    third = list(reader)
    assert _content(third[0]) == _content(two_records[0])

    their_reader = pymarc.JSONReader(text)
    assert len(list(their_reader)) == len(list(their_reader)) == len(first)


def test_json_reader_accepts_control_characters_in_strings():
    pymarc = pytest.importorskip("pymarc")
    text = (
        '[{"leader":"' + _LEADER + '","fields":[{"001":"a\tb\x01c"},'
        '{"245":{"ind1":"1","ind2":"0","subfields":[{"a":"line\nbreak"}]}}]}]'
    )
    ours = list(mrrc.JSONReader(text))
    theirs = list(pymarc.JSONReader(text))
    assert [_content(r) for r in ours] == [_pymarc_content(r) for r in theirs]
    assert ours[0]["001"].data == "a\tb\x01c"


def test_json_reader_ignores_unknown_keys_and_reads_the_field_kind_from_the_value():
    # pymarc's JSONReader also ignores unknown keys, but it decides the field
    # kind from the tag, so it drops the value of a string under a data-field
    # tag and the subfields of an object under a control-field tag. mrrc
    # keeps both, as its MARCXML reader does.
    text = json.dumps(
        {
            "leader": _LEADER,
            "type": "Bibliographic",
            "fields": [
                {"001": "id-1"},
                {"500": "a control-field value under a data-field tag"},
                {
                    "009": {
                        "ind1": " ",
                        "ind2": " ",
                        "subfields": [{"a": "a data field under 009"}],
                        "extra": True,
                    }
                },
            ],
        }
    )
    (record,) = mrrc.JSONReader(text)
    assert _content(record) == (
        _LEADER,
        [
            ("001", "id-1"),
            ("500", "a control-field value under a data-field tag"),
            ("009", " ", " ", [("a", "a data field under 009")]),
        ],
    )


@pytest.mark.parametrize(
    "text",
    [
        "",
        "not json",
        "[",
        '{"leader": "' + _LEADER + '", "fields": [',
        "42",
        '"a string"',
        "[42]",
        '{"fields": []}',
        '{"leader": "' + _LEADER + '"}',
        '{"leader": 5, "fields": []}',
        '{"leader": "' + _LEADER + '", "fields": {}}',
        '{"leader": "' + _LEADER + '", "fields": [{}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"001": "a", "003": "b"}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"001": 5}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"245": {"ind1": " ", '
        '"subfields": []}}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"245": {"ind1": "10", '
        '"ind2": " ", "subfields": []}}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"245": {"ind1": " ", '
        '"ind2": " ", "subfields": [{"ab": "x"}]}}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"245": {"ind1": " ", '
        '"ind2": " ", "subfields": [{"a": "x", "b": "y"}]}}]}',
        '{"leader": "' + _LEADER + '", "fields": [{"245": {"ind1": " ", '
        '"ind2": " ", "subfields": [{"a": 1}]}}]}',
    ],
)
def test_malformed_json_raises_json_error(text):
    with pytest.raises(mrrc.JsonError) as excinfo:
        mrrc.JSONReader(text)
    assert excinfo.value.code == "E402"
    assert "line" in str(excinfo.value)
    with pytest.raises(mrrc.JsonError):
        mrrc.parse_json_to_array(text)


@pytest.mark.parametrize(
    "leader", ["short", _LEADER + "x", "00000cam a2X00000 a 4500"]
)
def test_bad_leader_raises_record_leader_invalid(leader):
    pymarc = pytest.importorskip("pymarc")
    text = json.dumps([{"leader": leader, "fields": []}])
    with pytest.raises(mrrc.RecordLeaderInvalid) as excinfo:
        mrrc.JSONReader(text)
    assert excinfo.value.record_index == 1
    if len(leader) != 24:
        with pytest.raises(pymarc.exceptions.RecordLeaderInvalid):
            list(pymarc.JSONReader(text))


def test_json_error_names_the_record(two_records):
    good = two_records[0].as_json()
    text = f'[{good}, {good}, {{"leader": "{_LEADER}"}}]'
    with pytest.raises(mrrc.JsonError) as excinfo:
        mrrc.JSONReader(text)
    assert excinfo.value.record_index == 3


def test_json_to_record_reads_one_record_object(two_records):
    text = _write_mrrc(two_records)
    with pytest.raises(mrrc.JsonError):
        mrrc.json_to_record(text)
    record = mrrc.json_to_record(two_records[0].as_json(indent=2))
    assert type(record) is mrrc.Record
    assert _content(record) == _content(two_records[0])


def test_as_json_forwards_json_dumps_arguments(two_records):
    record = two_records[0]
    as_dict = record.as_dict()
    for kwargs in [
        {},
        {"separators": (",", ":")},
        {"separators": None},
        {"indent": 2},
        {"sort_keys": True},
        {"ensure_ascii": False},
        {"separators": (", ", ": "), "indent": 1},
    ]:
        assert record.as_json(**kwargs) == json.dumps(as_dict, **kwargs)
    with pytest.raises(TypeError):
        record.as_json(no_such_argument=True)
