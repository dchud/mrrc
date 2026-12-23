"""Happy-path reading tests for AuthorityMARCReader and HoldingsMARCReader.

These mirror the Rust integration tests for the same fixtures
(``tests/data/simple_authority.mrc`` and ``tests/data/simple_holdings.mrc``)
and exercise the typed accessors on AuthorityRecord and HoldingsRecord.
Synthetic records built in-memory cover the accessors that the minimal
fixtures do not populate (tracings, locations, captions, enumeration,
textual holdings).
"""

import io
import json

import pytest

import mrrc

AUTHORITY_FIXTURE = "tests/data/simple_authority.mrc"
HOLDINGS_FIXTURE = "tests/data/simple_holdings.mrc"

FIELD_TERMINATOR = b"\x1e"
RECORD_TERMINATOR = b"\x1d"
SUBFIELD_DELIMITER = b"\x1f"


def build_record_bytes(record_type, control_fields, data_fields):
    """Build a minimal ISO 2709 record with the given leader type byte.

    ``control_fields`` is a list of ``(tag, value)`` pairs; ``data_fields``
    is a list of ``(tag, ind1, ind2, [(code, value), ...])`` tuples.
    """
    directory = b""
    data = b""
    for tag, value in control_fields:
        payload = value.encode() + FIELD_TERMINATOR
        directory += f"{tag}{len(payload):04}{len(data):05}".encode()
        data += payload
    for tag, ind1, ind2, subfields in data_fields:
        payload = (ind1 + ind2).encode()
        for code, value in subfields:
            payload += SUBFIELD_DELIMITER + code.encode() + value.encode()
        payload += FIELD_TERMINATOR
        directory += f"{tag}{len(payload):04}{len(data):05}".encode()
        data += payload
    directory += FIELD_TERMINATOR
    base_address = 24 + len(directory)
    record_length = base_address + len(data) + 1
    leader = f"{record_length:05}n{record_type}|  22{base_address:05}1a 4500".encode()
    assert len(leader) == 24
    return leader + directory + data + RECORD_TERMINATOR


def read_authority(data):
    reader = mrrc.AuthorityMARCReader(io.BytesIO(data))
    record = reader.read_record()
    assert record is not None
    return record


def read_holdings(data):
    reader = mrrc.HoldingsMARCReader(io.BytesIO(data))
    record = reader.read_record()
    assert record is not None
    return record


class TestAuthorityFixtureReading:
    """Read the simple_authority.mrc fixture and check every populated accessor."""

    @pytest.fixture()
    def record(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            reader = mrrc.AuthorityMARCReader(fh)
            record = reader.read_record()
        assert record is not None
        return record

    def test_leader_record_type(self, record):
        assert record.leader.record_type == "z"
        assert record.record_type() == "z"

    def test_control_field(self, record):
        assert record.get_control_field("001") == "n79021800"
        assert record.get_control_field("999") is None

    def test_control_field_ends_as_marc_reader_reads_it(self, record):
        """The fixture's 008 directory length ends one byte past the
        value, on a space. Every reader drops that byte, as pymarc does."""
        pymarc = pytest.importorskip("pymarc")
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            marc_record = next(iter(mrrc.MARCReader(fh)))
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            pymarc_record = next(iter(pymarc.MARCReader(fh)))
        value = record.get_control_field("008")
        assert value == marc_record["008"].data
        assert value == pymarc_record["008"].data
        assert len(value) == 40

    def test_heading(self, record):
        heading = record.heading()
        assert heading is not None
        assert heading.tag == "100"
        assert heading.subfields_by_code("a") == ["Smith, John"]

    def test_heading_text(self, record):
        assert record.heading_text() == "Smith, John"

    def test_get_fields(self, record):
        fields = record.get_fields("100")
        assert fields is not None
        assert len(fields) == 1
        assert fields[0].tag == "100"
        assert record.get_fields("999") is None

    def test_get_field(self, record):
        field = record.get_field("100")
        assert field is not None
        assert field.tag == "100"
        assert record.get_field("999") is None

    def test_get_field_or_err_success(self, record):
        field = record.get_field_or_err("100")
        assert field.tag == "100"

    def test_no_parse_errors(self, record):
        assert record.errors == []

    def test_accessors_empty_on_minimal_fixture(self, record):
        assert record.see_from_tracings() == []
        assert record.see_also_tracings() == []
        assert record.notes() == []
        assert record.linking_entries() == []

    def test_repr_and_str(self, record):
        assert "AuthorityRecord" in repr(record)
        assert str(record)


class TestAuthorityIteration:
    """Iterator and context-manager protocols on AuthorityMARCReader."""

    def test_iteration_yields_single_record(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            reader = mrrc.AuthorityMARCReader(fh)
            records = list(reader)
        assert len(records) == 1
        assert records[0].record_type() == "z"

    def test_next_raises_stop_iteration_at_eof(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            reader = mrrc.AuthorityMARCReader(fh)
            next(reader)
            with pytest.raises(StopIteration):
                next(reader)

    def test_read_record_returns_none_at_eof(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            reader = mrrc.AuthorityMARCReader(fh)
            assert reader.read_record() is not None
            assert reader.read_record() is None

    def test_read_record_keeps_returning_none_after_the_end(self):
        """As ``MARCReader.read_record()`` does, and as the stub says."""
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            reader = mrrc.AuthorityMARCReader(fh)
            reader.read_record()
            assert [reader.read_record() for _ in range(3)] == [None] * 3
            with pytest.raises(StopIteration):
                next(reader)

    def test_read_record_returns_none_after_the_reader_is_closed(self):
        with (
            open(AUTHORITY_FIXTURE, "rb") as fh,
            mrrc.AuthorityMARCReader(fh) as reader,
        ):
            pass
        assert reader.read_record() is None

    def test_context_manager(self):
        with (
            open(AUTHORITY_FIXTURE, "rb") as fh,
            mrrc.AuthorityMARCReader(fh) as reader,
        ):
            record = next(reader)
        assert record.heading_text() == "Smith, John"

    def test_reads_from_bytesio(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            data = fh.read()
        record = read_authority(data)
        assert record.get_control_field("001") == "n79021800"

    def test_reads_multiple_records_from_stream(self):
        with open(AUTHORITY_FIXTURE, "rb") as fh:
            data = fh.read()
        reader = mrrc.AuthorityMARCReader(io.BytesIO(data * 3))
        records = list(reader)
        assert len(records) == 3
        assert all(r.heading_text() == "Smith, John" for r in records)


class TestAuthoritySyntheticAccessors:
    """Accessors for tracings, notes, and linking entries on a built record."""

    @pytest.fixture()
    def record(self):
        data = build_record_bytes(
            "z",
            [("001", "n79000001")],
            [
                ("100", "1", " ", [("a", "Twain, Mark"), ("d", "1835-1910")]),
                ("400", "1", " ", [("a", "Clemens, Samuel Langhorne")]),
                ("400", "1", " ", [("a", "Snodgrass, Quintus Curtius")]),
                ("500", "1", " ", [("a", "Conte, Louis de")]),
                ("667", " ", " ", [("a", "Machine-derived authority record")]),
                ("700", "1", " ", [("a", "Twain, Mark (alternate)")]),
            ],
        )
        return read_authority(data)

    def test_subfield_code_in_field(self, record):
        """``code in field`` answers as ``mrrc.Field`` and pymarc do."""
        heading = record.get_fields("100")[0]
        assert "a" in heading
        assert "d" in heading
        assert "z" not in heading
        assert "ad" not in heading
        assert 1 not in heading

    def test_heading_with_multiple_subfields(self, record):
        heading = record.heading()
        assert heading is not None
        assert heading.subfields_by_code("a") == ["Twain, Mark"]
        assert heading.subfields_by_code("d") == ["1835-1910"]
        assert record.heading_text() == "Twain, Mark"

    def test_see_from_tracings(self, record):
        tracings = record.see_from_tracings()
        assert [f.tag for f in tracings] == ["400", "400"]
        values = [f.subfields_by_code("a")[0] for f in tracings]
        assert values == [
            "Clemens, Samuel Langhorne",
            "Snodgrass, Quintus Curtius",
        ]

    def test_see_also_tracings(self, record):
        tracings = record.see_also_tracings()
        assert [f.tag for f in tracings] == ["500"]
        assert tracings[0].subfields_by_code("a") == ["Conte, Louis de"]

    def test_notes(self, record):
        notes = record.notes()
        assert [f.tag for f in notes] == ["667"]
        assert notes[0].subfields_by_code("a") == [
            "Machine-derived authority record"
        ]

    def test_linking_entries(self, record):
        entries = record.linking_entries()
        assert [f.tag for f in entries] == ["700"]
        assert entries[0].subfields_by_code("a") == ["Twain, Mark (alternate)"]


class TestHoldingsFixtureReading:
    """Read the simple_holdings.mrc fixture and check every populated accessor."""

    @pytest.fixture()
    def record(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            reader = mrrc.HoldingsMARCReader(fh)
            record = reader.read_record()
        assert record is not None
        return record

    def test_leader_record_type(self, record):
        assert record.leader.record_type == "x"
        assert record.record_type() == "x"

    def test_control_field(self, record):
        assert record.get_control_field("001") == "n79021800"
        assert record.get_control_field("999") is None

    def test_get_fields(self, record):
        fields = record.get_fields("100")
        assert fields is not None
        assert len(fields) == 1
        assert fields[0].subfields_by_code("a") == ["Smith, John"]
        assert record.get_fields("999") is None

    def test_get_field(self, record):
        field = record.get_field("100")
        assert field is not None
        assert field.tag == "100"
        assert record.get_field("999") is None

    def test_get_field_or_err_success(self, record):
        field = record.get_field_or_err("100")
        assert field.tag == "100"

    def test_no_parse_errors(self, record):
        assert record.errors == []

    def test_accessors_empty_on_minimal_fixture(self, record):
        assert record.locations() == []
        assert record.captions_basic() == []
        assert record.captions_supplements() == []
        assert record.captions_indexes() == []
        assert record.enumeration_basic() == []
        assert record.enumeration_supplements() == []
        assert record.enumeration_indexes() == []
        assert record.textual_holdings_basic() == []
        assert record.textual_holdings_supplements() == []
        assert record.textual_holdings_indexes() == []

    def test_repr_and_str(self, record):
        assert "HoldingsRecord" in repr(record)
        assert str(record)


class TestHoldingsIteration:
    """Iterator and context-manager protocols on HoldingsMARCReader."""

    def test_iteration_yields_single_record(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            reader = mrrc.HoldingsMARCReader(fh)
            records = list(reader)
        assert len(records) == 1
        assert records[0].record_type() == "x"

    def test_next_raises_stop_iteration_at_eof(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            reader = mrrc.HoldingsMARCReader(fh)
            next(reader)
            with pytest.raises(StopIteration):
                next(reader)

    def test_read_record_returns_none_at_eof(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            reader = mrrc.HoldingsMARCReader(fh)
            assert reader.read_record() is not None
            assert reader.read_record() is None

    def test_read_record_keeps_returning_none_after_the_end(self):
        """As ``MARCReader.read_record()`` does, and as the stub says."""
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            reader = mrrc.HoldingsMARCReader(fh)
            reader.read_record()
            assert [reader.read_record() for _ in range(3)] == [None] * 3
            with pytest.raises(StopIteration):
                next(reader)

    def test_read_record_returns_none_after_the_reader_is_closed(self):
        with (
            open(HOLDINGS_FIXTURE, "rb") as fh,
            mrrc.HoldingsMARCReader(fh) as reader,
        ):
            pass
        assert reader.read_record() is None

    def test_context_manager(self):
        with (
            open(HOLDINGS_FIXTURE, "rb") as fh,
            mrrc.HoldingsMARCReader(fh) as reader,
        ):
            record = next(reader)
        assert record.record_type() == "x"

    def test_reads_from_bytesio(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            data = fh.read()
        record = read_holdings(data)
        assert record.get_control_field("001") == "n79021800"

    def test_reads_multiple_records_from_stream(self):
        with open(HOLDINGS_FIXTURE, "rb") as fh:
            data = fh.read()
        reader = mrrc.HoldingsMARCReader(io.BytesIO(data * 3))
        records = list(reader)
        assert len(records) == 3
        assert all(r.record_type() == "x" for r in records)


class TestHoldingsSyntheticAccessors:
    """Location, caption, enumeration, and textual-holdings accessors."""

    @pytest.fixture()
    def record(self):
        data = build_record_bytes(
            "x",
            [("001", "ocm00098765")],
            [
                ("852", "0", " ", [("a", "DLC"), ("b", "Main Library")]),
                ("853", "2", "0", [("a", "v."), ("b", "no.")]),
                ("854", "2", "0", [("a", "suppl.")]),
                ("855", "2", "0", [("a", "index")]),
                ("863", "4", "0", [("a", "1"), ("b", "1")]),
                ("864", "4", "0", [("a", "1")]),
                ("865", "4", "0", [("a", "1")]),
                ("866", "4", "1", [("a", "v.1-v.10 (1990-1999)")]),
                ("867", "4", "1", [("a", "suppl. 1990")]),
                ("868", "4", "1", [("a", "index 1990-1999")]),
            ],
        )
        return read_holdings(data)

    def test_subfield_code_in_field(self, record):
        """``code in field`` answers as ``mrrc.Field`` and pymarc do."""
        location = record.get_fields("852")[0]
        assert "b" in location
        assert "z" not in location

    def test_control_field(self, record):
        assert record.get_control_field("001") == "ocm00098765"

    def test_locations(self, record):
        locations = record.locations()
        assert [f.tag for f in locations] == ["852"]
        assert locations[0].subfields_by_code("b") == ["Main Library"]

    def test_captions(self, record):
        assert [f.tag for f in record.captions_basic()] == ["853"]
        assert [f.tag for f in record.captions_supplements()] == ["854"]
        assert [f.tag for f in record.captions_indexes()] == ["855"]
        assert record.captions_basic()[0].subfields_by_code("a") == ["v."]

    def test_enumeration(self, record):
        assert [f.tag for f in record.enumeration_basic()] == ["863"]
        assert [f.tag for f in record.enumeration_supplements()] == ["864"]
        assert [f.tag for f in record.enumeration_indexes()] == ["865"]

    def test_textual_holdings(self, record):
        basic = record.textual_holdings_basic()
        assert [f.tag for f in basic] == ["866"]
        assert basic[0].subfields_by_code("a") == ["v.1-v.10 (1990-1999)"]
        assert [f.tag for f in record.textual_holdings_supplements()] == [
            "867"
        ]
        assert [f.tag for f in record.textual_holdings_indexes()] == ["868"]

    def test_repeated_locations(self):
        data = build_record_bytes(
            "x",
            [("001", "ocm00098766")],
            [
                ("852", "0", " ", [("b", "Main Library")]),
                ("852", "0", " ", [("b", "Branch Library")]),
            ],
        )
        record = read_holdings(data)
        locations = record.locations()
        assert len(locations) == 2
        values = [f.subfields_by_code("b")[0] for f in locations]
        assert values == ["Main Library", "Branch Library"]


def _first_authority():
    return next(iter(mrrc.AuthorityMARCReader(AUTHORITY_FIXTURE)))


def _first_holdings():
    return next(iter(mrrc.HoldingsMARCReader(HOLDINGS_FIXTURE)))


READ_RECORD = {"authority": _first_authority, "holdings": _first_holdings}


@pytest.mark.parametrize("kind", sorted(READ_RECORD))
class TestLeaderEdits:
    """Edits made through ``record.leader`` stay on the record."""

    def test_leader_is_the_same_object_each_time(self, kind):
        record = READ_RECORD[kind]()
        assert record.leader is record.leader

    def test_attribute_edit_persists(self, kind):
        record = READ_RECORD[kind]()
        record.leader.record_status = "c"
        assert record.leader.record_status == "c"

    def test_numeric_positions_are_strings(self, kind):
        """The record length, base address, and indicator and subfield code
        counts are strings of their full width, as in pymarc."""
        record = READ_RECORD[kind]()
        leader = str(record.leader)
        assert record.leader.record_length == leader[0:5]
        assert record.leader.indicator_count == leader[10]
        assert record.leader.subfield_code_count == leader[11]
        assert record.leader.data_base_address == leader[12:17]
        record.leader.data_base_address = "00321"
        assert str(record.leader)[12:17] == "00321"
        with pytest.raises(TypeError, match="1-digit str"):
            record.leader.indicator_count = 2

    def test_record_type_reflects_leader_edit(self, kind):
        record = READ_RECORD[kind]()
        record.leader.record_type = "q"
        assert record.record_type() == "q"
        assert "type=q" in repr(record)

    def test_assign_extension_leader(self, kind):
        record = READ_RECORD[kind]()
        leader = mrrc._mrrc.Leader()
        leader.record_status = "d"
        record.leader = leader
        assert record.leader is leader
        assert record.leader.record_status == "d"

    def test_assign_python_leader(self, kind):
        record = READ_RECORD[kind]()
        leader = mrrc.Leader("00000dz  a2200000n  4500")
        record.leader = leader
        assert record.leader.record_status == "d"
        leader.record_status = "c"
        assert record.leader.record_status == "c"

    def test_assign_non_leader_raises(self, kind):
        record = READ_RECORD[kind]()
        with pytest.raises(TypeError, match="Leader"):
            record.leader = "00000dz  a2200000n  4500"


AUTHORITY_BYTES = build_record_bytes(
    "z",
    [("001", "n79000001"), ("005", "20200101000000.0")],
    [
        ("100", "1", " ", [("a", "Twain, Mark"), ("d", "1835-1910")]),
        ("400", "1", " ", [("a", "Clemens, Samuel Langhorne")]),
        ("670", " ", " ", [("a", "Source"), ("b", "data")]),
    ],
)
HOLDINGS_BYTES = build_record_bytes(
    "x",
    [("001", "ocm00098765"), ("004", "ocm12345")],
    [
        ("852", "0", " ", [("a", "DLC"), ("b", "Main Library")]),
        ("866", "4", "1", [("a", "v.1-v.10 (1990-1999)")]),
    ],
)
RECORD_BYTES = {
    "authority": (AUTHORITY_BYTES, read_authority),
    "holdings": (HOLDINGS_BYTES, read_holdings),
}


def _written(record) -> bytes:
    buffer = io.BytesIO()
    writer = mrrc.MARCWriter(buffer)
    writer.write(record)
    writer.close(close_fh=False)
    return buffer.getvalue()


def _utf8_coded(data: bytes) -> bytes:
    """``data`` with leader position 09 set to ``a``, as writers set it."""
    return data[:9] + b"a" + data[10:]


def _content(record):
    """The leader, control fields, and data fields of a record."""
    return (
        str(record.leader),
        record.control_fields(),
        [
            (f.tag, f.indicator1, f.indicator2, [tuple(sf) for sf in f])
            for f in record.fields()
        ],
    )


@pytest.mark.parametrize("kind", sorted(RECORD_BYTES))
class TestWritingAndJson:
    """MARCWriter writes authority and holdings records as ISO 2709, and
    ``as_json()`` and ``as_dict()`` serialize the record as
    ``Record.as_json()`` and ``Record.as_dict()`` do."""

    def test_marcwriter_round_trips_the_record(self, kind):
        data, read = RECORD_BYTES[kind]
        record = read(data)
        written = _written(record)
        assert written == _utf8_coded(data)
        again = read(written)
        assert type(again) is type(record)
        assert _content(again)[1:] == _content(record)[1:]

    def test_marcwriter_writes_leader_edits(self, kind):
        data, read = RECORD_BYTES[kind]
        record = read(data)
        record.leader.record_status = "c"
        written = _written(record)
        assert written[5:6] == b"c"
        assert read(written).leader.record_status == "c"

    def test_write_record_and_native_writer(self, kind):
        data, read = RECORD_BYTES[kind]
        buffer = io.BytesIO()
        writer = mrrc._mrrc.MARCWriter(buffer)
        writer.write_record(read(data))
        writer.write(read(data))
        writer.close()
        assert buffer.getvalue() == _utf8_coded(data) * 2

    def test_as_json_serializes_the_record(self, kind):
        data, read = RECORD_BYTES[kind]
        record = read(data)
        bib = mrrc.MARCReader(data).read_record()
        assert record.as_json() == bib.as_json()
        assert record.as_json(indent=2) == bib.as_json(indent=2)
        assert record.as_dict() == bib.as_dict()
        as_dict = record.as_dict()
        assert as_dict["leader"] == data[:24].decode()
        assert [next(iter(item)) for item in as_dict["fields"]] == [
            tag for tag, _ in record.control_fields()
        ] + [f.tag for f in record.fields()]

    def test_as_json_round_trips_through_json_to_record(self, kind):
        data, read = RECORD_BYTES[kind]
        record = read(data)
        rebuilt = mrrc.json_to_record(record.as_json())
        assert rebuilt.as_marc() == _written(record) == _utf8_coded(data)

    def test_as_json_reflects_leader_edits(self, kind):
        data, read = RECORD_BYTES[kind]
        record = read(data)
        record.leader.record_status = "d"
        assert record.as_dict()["leader"][5] == "d"
        assert json.loads(record.as_json())["leader"][5] == "d"

    def test_json_writer_writes_the_record(self, kind):
        data, read = RECORD_BYTES[kind]
        out = io.StringIO()
        writer = mrrc.JSONWriter(out)
        writer.write(read(data))
        writer.close(close_fh=False)
        (rebuilt,) = mrrc.JSONReader(out.getvalue())
        assert rebuilt.as_marc() == _utf8_coded(data)


@pytest.mark.parametrize(
    "value",
    [None, "record", b"bytes", mrrc.Field("245", "1", "0"), mrrc.Leader()],
    ids=["None", "str", "bytes", "Field", "Leader"],
)
def test_marcwriter_rejects_other_objects(value):
    """MARCWriter raises TypeError for an object that is not a record, and
    writes nothing."""
    buffer = io.BytesIO()
    writer = mrrc.MARCWriter(buffer)
    with pytest.raises(
        TypeError, match="Record, AuthorityRecord, or HoldingsRecord"
    ):
        writer.write(value)
    writer.close(close_fh=False)
    assert buffer.getvalue() == b""
