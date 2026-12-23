"""
Comprehensive pymarc compatibility test suite for mrrc Python wrapper.

This test suite aims for feature parity with pymarc's test coverage to ensure
the mrrc wrapper is a drop-in replacement for pymarc. It includes:
- Record creation and manipulation
- Field operations and subfield access
- Reader/Writer round-trip testing
- Format conversions (JSON, XML, Dublin Core)
- Edge cases and error handling
"""

import gc
import io
import json
import re
import weakref
from pathlib import Path

import pytest

import mrrc
from mrrc import (
    ControlField,
    Field,
    Indicators,
    Leader,
    MARCReader,
    MARCWriter,
    Record,
    Subfield,
    record_to_xml,
    xml_to_records,
)

# Test data directory relative to this file
TEST_DATA_DIR = Path(__file__).parent.parent / "data"


def create_field(tag, ind1="0", ind2="0", **subfields):
    """Helper to create a field with subfields."""
    field = Field(tag, ind1, ind2)
    for code, value in subfields.items():
        field.add_subfield(code, value)
    return field


class TestRecordCreation:
    """Test Record creation and basic properties."""

    def test_create_empty_record(self):
        """Test creating an empty record."""
        leader = Leader()
        record = Record(leader)
        assert record is not None
        assert len(record.fields()) == 0

    def test_record_with_leader(self):
        """Test that record preserves leader settings."""
        leader = Leader()
        leader.record_type = "c"
        leader.bibliographic_level = "d"
        record = Record(leader)
        # Note: accessing leader properties requires via the wrapper
        assert record.leader.record_type == "c"
        assert record.leader.bibliographic_level == "d"

    def test_record_equality(self):
        """Records compare by identity, as in pymarc; two records with the
        same content serialize to the same bytes."""
        leader1 = Leader()
        record1 = Record(leader1)
        record1.add_control_field("001", "test-id")

        leader2 = Leader()
        record2 = Record(leader2)
        record2.add_control_field("001", "test-id")

        assert record1 != record2
        assert record1.as_marc() == record2.as_marc()


class TestRecordFieldOperations:
    """Test adding, removing, and accessing fields."""

    def test_add_single_field(self):
        """Test adding a single field to a record."""
        record = Record(Leader())
        field = create_field("245", "1", "0", a="Test Title")
        record.add_field(field)

        retrieved = record.get_field("245")
        assert retrieved is not None

    def test_add_multiple_fields(self):
        """Test adding multiple fields with same tag."""
        record = Record(Leader())
        for i in range(3):
            field = create_field("650", " ", "0", a=f"Subject {i}")
            record.add_field(field)

        fields = record.get_fields("650")
        assert len(fields) == 3

    def test_add_control_field(self):
        """Test adding control fields."""
        record = Record(Leader())
        record.add_control_field("001", "12345")
        record.add_control_field("003", "ABC")

        assert record.control_field("001") == "12345"
        assert record.control_field("003") == "ABC"

    def test_control_field_dict_access(self):
        """Test accessing control fields via dict-style access (pymarc compatibility)."""
        record = Record(Leader())
        record.add_control_field("001", "12345")
        record.add_control_field("003", "DLC")

        # Access via dict notation should return Field with is_control_field()
        field_001 = record["001"]
        assert isinstance(field_001, Field)
        assert field_001.data == "12345"
        assert field_001.tag == "001"

    def test_control_field_value_property(self):
        """Test control field .data property (pymarc compatibility)."""
        record = Record(Leader())
        record.add_control_field("005", "20210315120000.0")

        # Access via dict notation and .data property
        assert record["005"].data == "20210315120000.0"

    def test_control_field_backward_compat(self):
        """Test that record.control_field() still works after adding dict access."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")

        # Both access patterns should work and return same value
        assert record["001"].data == record.control_field("001")
        assert record["001"].data == "test-id"

    def test_missing_control_field_raises_keyerror(self):
        """Test that missing control fields raise KeyError via dict access."""
        record = Record(Leader())
        with pytest.raises(KeyError):
            record["001"]
        with pytest.raises(KeyError):
            record["008"]

    def test_get_nonexistent_field(self):
        """Test getting a field that doesn't exist."""
        record = Record(Leader())
        field = record.get_field("999")
        assert field is None

    def test_get_all_fields(self):
        """Test retrieving all fields from a record."""
        record = Record(Leader())
        record.add_field(create_field("245", "1", "0", a="Title"))
        record.add_field(create_field("650", " ", "0", a="Subject"))

        all_fields = record.fields()
        assert len(all_fields) >= 2

    def test_remove_field(self):
        """Test removing a specific field."""
        record = Record(Leader())
        field = create_field("245", "1", "0", a="Title")
        record.add_field(field)

        # Verify field exists
        assert record.get_field("245") is not None

        # Remove the field
        record.remove_field("245")

        # Verify field is gone
        assert record.get_field("245") is None


class TestFieldSubfieldOperations:
    """Test field and subfield manipulation."""

    def test_field_creation_with_indicators(self):
        """Test creating fields with specific indicators."""
        field = Field("245", "1", "0")
        assert field.tag == "245"
        # Note: indicator access needs to be exposed in wrapper

    def test_add_subfield(self):
        """Test adding subfields to a field."""
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        field.add_subfield("b", "Subtitle")

        assert len(field.subfields()) == 2

    def test_multiple_subfields_same_code(self):
        """Test field with multiple subfields with same code."""
        field = Field("300", " ", " ")
        field.add_subfield("a", "256 pages")
        field.add_subfield("a", "24 cm")  # Multiple 'a' subfields

        assert len(field.subfields()) >= 2

    def test_subfield_access(self):
        """Test accessing specific subfields."""
        field = create_field(
            "245", "1", "0", a="Title", b="Subtitle", c="Creator"
        )
        # Verify subfields are accessible via the wrapper
        subfield_codes = [sf.code for sf in field.subfields()]
        assert "a" in subfield_codes
        assert "b" in subfield_codes
        assert "c" in subfield_codes

    def test_field_getitem_returns_value(self):
        """Test Field.__getitem__ returns subfield value (pymarc compatibility)."""
        field = create_field("245", "1", "0", a="Title")
        assert field["a"] == "Title"

    def test_field_getitem_raises_keyerror_for_missing(self):
        """Field.__getitem__ raises KeyError for a missing subfield, as
        pymarc 5 does; get() returns None instead."""
        field = create_field("245", "1", "0", a="Title")
        with pytest.raises(KeyError):
            field["z"]
        assert field.get("z") is None
        assert field.get("z", "default") == "default"

    def test_field_getitem_with_multiple_same_code(self):
        """Test Field.__getitem__ returns first value when multiple subfields have same code."""
        field = Field("300", " ", " ")
        field.add_subfield("a", "256 pages")
        field.add_subfield("a", "24 cm")
        # Should return first 'a' value
        assert field["a"] == "256 pages"

    def test_field_indicators_tuple_access(self):
        """Test Field.indicators property returns Indicators tuple-like
        object (pymarc compatibility).
        """
        field = Field("245", "1", "0")

        # Access via indicators property
        indicators = field.indicators
        assert isinstance(indicators, Indicators)
        assert indicators[0] == "1"
        assert indicators[1] == "0"

    def test_field_indicators_unpacking(self):
        """Test Field.indicators can be unpacked like a tuple (pymarc compatibility)."""
        field = Field("245", "1", "0")

        # Unpacking
        ind1, ind2 = field.indicators
        assert ind1 == "1"
        assert ind2 == "0"

    def test_field_indicators_backward_compat(self):
        """Test that field.indicator1/indicator2 still work alongside indicators property."""
        field = Field("245", "1", "0")

        # Both patterns should work
        assert field.indicator1 == field.indicators[0]
        assert field.indicator2 == field.indicators[1]

    def test_field_indicators_setter(self):
        """Test Field.indicators setter (pymarc compatibility)."""
        field = Field("245", "0", "0")

        # Set via Indicators object
        field.indicators = Indicators("1", "4")
        assert field.indicator1 == "1"
        assert field.indicator2 == "4"

        # Set via tuple
        field.indicators = ("1", "0")
        assert field.indicator1 == "1"
        assert field.indicator2 == "0"


class TestConvenienceMethods:
    """Test all pymarc-style convenience methods."""

    def test_title(self):
        """Test title() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("245", "1", "0", a="Test Title"))
        assert record.title == "Test Title"

    def test_author(self):
        """Test author() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("100", "1", " ", a="Author, Test"))
        assert "Author" in record.author

    def test_isbn(self):
        """Test isbn() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("020", " ", " ", a="0201616165"))
        assert record.isbn == "0201616165"

    def test_issn(self):
        """Test issn() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("022", " ", " ", a="0028-0836"))
        assert record.issn == "0028-0836"

    def test_publisher(self):
        """Test publisher() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("260", " ", " ", b="Test Publisher"))
        assert "Publisher" in record.publisher or "Test" in record.publisher

    def test_subjects(self):
        """Test subjects() convenience method."""
        record = Record(Leader())
        for i in range(3):
            record.add_field(create_field("650", " ", "0", a=f"Subject {i}"))

        subjects = record.subjects
        assert len(subjects) == 3

    def test_location(self):
        """Test location() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("852", " ", " ", a="Main Library"))

        locations = record.location
        assert [f["a"] for f in locations] == ["Main Library"]

    def test_notes(self):
        """Test notes() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("500", " ", " ", a="General note"))

        notes = record.notes
        assert [f["a"] for f in notes] == ["General note"]

    def test_series(self):
        """Test series() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("490", " ", " ", a="Series Name"))

        series = record.series
        assert [f["a"] for f in series] == ["Series Name"]

    def test_physical_description(self):
        """Test physical_description() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("300", " ", " ", a="256 pages"))

        phys_desc = record.physical_description
        assert [f["a"] for f in phys_desc] == ["256 pages"]

    def test_uniform_title(self):
        """Test uniform_title() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("130", " ", "0", a="Uniform Title"))

        uniform = record.uniform_title
        assert "Uniform" in uniform

    def test_sudoc(self):
        """Test sudoc() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("086", " ", " ", a="I 19.2:En 3"))

        sudoc = record.sudoc
        assert sudoc == "I 19.2:En 3"

    def test_issn_title(self):
        """Test issn_title() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("222", " ", " ", a="Key Title"))

        issn_title = record.issn_title
        assert "Key Title" in issn_title

    def test_pubyear(self):
        """Test pubyear() convenience method."""
        record = Record(Leader())
        record.add_field(create_field("260", " ", " ", c="2023"))

        year = record.pubyear
        assert year == "2023"


class TestRecordSerialization:
    """Test converting records to various formats."""

    def test_as_json(self):
        """Test JSON serialization."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        record.add_field(create_field("245", "1", "0", a="Title"))

        json_str = record.as_json()
        assert "test-id" in json_str
        assert "Title" in json_str

    def test_as_json_valid_json(self):
        """Test that JSON output is valid JSON."""
        record = Record(Leader())
        record.add_field(create_field("245", "1", "0", a="Title"))

        data = json.loads(record.as_json())
        assert isinstance(data, dict)

    def test_to_xml(self):
        """Test XML serialization."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")

        xml_str = record.to_xml()
        assert xml_str is not None
        assert "<" in xml_str

    def test_to_dublin_core(self):
        """Test Dublin Core serialization."""
        record = Record(Leader())
        record.add_field(create_field("245", "1", "0", a="Test Title"))

        dc = record.to_dublin_core()
        assert isinstance(dc, dict)
        # DC should have title from 245 field
        assert "title" in dc or len(dc) > 0


class TestRecordTypeDetection:
    """Test record type helper methods."""

    def test_is_book(self):
        """Test is_book() detection."""
        leader = Leader()
        leader.record_type = "a"
        leader.bibliographic_level = "m"
        record = Record(leader)

        assert record.is_book()

    def test_is_serial(self):
        """Test is_serial() detection."""
        leader = Leader()
        leader.bibliographic_level = "s"
        record = Record(leader)

        assert record.is_serial()

    def test_is_music(self):
        """Test is_music() detection."""
        leader = Leader()
        leader.record_type = "c"
        record = Record(leader)

        assert record.is_music()

    def test_is_audiovisual(self):
        """Test is_audiovisual() detection."""
        leader = Leader()
        leader.record_type = "g"
        record = Record(leader)

        assert record.is_audiovisual()


class TestMARCReaderWriter:
    """Test reading and writing MARC records (round-trip)."""

    @pytest.fixture
    def sample_record(self):
        """Create a sample MARC record for testing."""
        record = Record(Leader())
        record.add_control_field("001", "12345")
        record.add_field(
            create_field("245", "1", "0", a="Test Title", b="Subtitle")
        )
        record.add_field(create_field("100", "1", " ", a="Author, Test"))
        record.add_field(create_field("650", " ", "0", a="Subject"))
        return record

    def test_reader_creation(self, fixture_1k):
        """Test creating a MARCReader."""
        data = io.BytesIO(fixture_1k)
        reader = MARCReader(data)
        assert reader is not None

    def test_reader_iteration(self, fixture_1k):
        """Test iterating through records with MARCReader."""
        data = io.BytesIO(fixture_1k)
        reader = MARCReader(data)

        count = 0
        while record := reader.read_record():
            assert record is not None
            count += 1
            if count >= 3:
                break

        assert count > 0


class TestEdgeCases:
    """Test edge cases and error handling."""

    def test_empty_record_serialization(self):
        """Test serializing an empty record."""
        record = Record(Leader())

        # Should handle empty records gracefully
        assert record.as_dict()["fields"] == []
        assert (
            mrrc.json_to_record(record.as_json()).as_dict() == record.as_dict()
        )

    def test_record_with_many_fields(self):
        """Test record with many fields."""
        record = Record(Leader())

        # Add many fields
        for i in range(20):
            record.add_field(create_field("650", " ", "0", a=f"Subject {i}"))

        subjects = record.subjects
        assert len(subjects) == 20

    def test_field_with_many_subfields(self):
        """Test field with many subfields."""
        field = Field("300", " ", " ")

        for i in range(10):
            field.add_subfield("a", f"Value {i}")

        assert len(field.subfields()) == 10

    def test_special_characters_in_subfields(self):
        """Test special characters in subfield values."""
        field = create_field(
            "245",
            "1",
            "0",
            a='Title with "quotes"',
            b="Subtitle with 'apostrophes'",
        )

        assert len(field.subfields()) == 2


class TestFormatConversions:
    """Test format conversion compatibility."""

    def test_json_roundtrip(self):
        """Test MARC-in-JSON round-trip conversion."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        record.add_field(create_field("245", "1", "0", a="Title"))

        restored = mrrc.json_to_record(record.as_json())
        assert restored.as_marc() == record.as_marc()


class TestFieldCreation:
    """Test Field creation and basic properties (from pymarc test_field.py)."""

    def test_field_subfields_created(self):
        """Test subfields are properly created."""
        field = Field("245", "0", "1")
        field.add_subfield("a", "Title")
        field.add_subfield("b", "Subtitle")
        assert len(field.subfields()) == 2

    def test_field_indicators(self):
        """Test indicator access."""
        field = Field("245", "1", "0")
        field.add_subfield("a", "Test Title")
        assert field.indicator1 == "1"
        assert field.indicator2 == "0"

    def test_field_reassign_indicators(self):
        """Test changing indicators."""
        field = Field("245", "0", "1")
        field.indicator1 = "1"
        field.indicator2 = "0"
        assert field.indicator1 == "1"
        assert field.indicator2 == "0"

    def test_field_subfield_get_multiple(self):
        """Test getting multiple subfields by code."""
        field = Field("650", " ", "0")
        field.add_subfield("a", "First Subject")
        field.add_subfield("v", "Subdivision")
        result = field.subfields_by_code("a")
        assert "First Subject" in result

    def test_field_add_subfield(self):
        """Test adding subfields."""
        field = Field("245", "0", "1")
        field.add_subfield("a", "foo")
        field.add_subfield("b", "bar")
        subfields = field.subfields()
        assert len(subfields) == 2
        assert subfields[0].value == "foo"

    def test_field_is_subject_field(self):
        """Test identifying subject fields."""
        subject_field = Field("650", " ", "0")
        subject_field.add_subfield("a", "Python")
        title_field = Field("245", "1", "0")
        title_field.add_subfield("a", "Title")
        assert subject_field.is_subject_field()
        assert not title_field.is_subject_field()


class TestRecordAdvanced:
    """Advanced record tests (from pymarc test_record.py)."""

    def test_record_add_field(self):
        """Test adding fields to records."""
        record = Record(Leader())
        field = Field("245", "1", "0")
        field.add_subfield("a", "Python")
        field.add_subfield("c", "Guido")
        record.add_field(field)
        assert field in record.fields()

    def test_record_quick_access(self):
        """Test quick access via tags."""
        record = Record(Leader())
        title = Field("245", "1", "0")
        title.add_subfield("a", "Python")
        record.add_field(title)
        assert record["245"] == title

    def test_record_getitem_missing_tag(self):
        """Test Record.__getitem__ raises KeyError for missing tag (pymarc compatibility)."""
        record = Record(Leader())
        with pytest.raises(KeyError):
            record["999"]
        with pytest.raises(KeyError):
            record["245"]

    def test_record_membership(self):
        """Test checking if tag exists in record."""
        record = Record(Leader())
        title = Field("245", "1", "0")
        title.add_subfield("a", "Python")
        record.add_field(title)
        assert "245" in record
        assert "999" not in record

    def test_record_get_fields_multi(self):
        """Test retrieving multiple field types."""
        record = Record(Leader())
        subject1 = Field("650", " ", "0")
        subject1.add_subfield("a", "Programming")
        subject2 = Field("651", " ", "0")
        subject2.add_subfield("a", "Computer Science")
        record.add_field(subject1)
        record.add_field(subject2)
        fields = record.get_fields("650", "651")
        assert len(fields) == 2

    def test_record_remove_field(self):
        """Test removing fields."""
        record = Record(Leader())
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        record.add_field(field)
        assert "245" in record
        record.remove_field(field)
        assert record.get_field("245") is None


class TestReaderWriter:
    """Test MARC reading and writing (from pymarc test_reader.py, test_writer.py)."""

    def test_reader_from_file(self):
        """Test reading MARC records from file using direct path passing."""
        test_file = TEST_DATA_DIR / "simple_book.mrc"
        # Pass path directly to MARCReader (recommended - allows Rust to handle I/O)
        reader = MARCReader(test_file)
        record = next(reader)
        assert record is not None
        assert len(record.fields()) > 0

    def test_reader_iteration(self):
        """Test iterating through records using direct path passing."""
        test_file = TEST_DATA_DIR / "simple_book.mrc"
        # Pass path directly to MARCReader (recommended - allows Rust to handle I/O)
        reader = MARCReader(test_file)
        count = 0
        for record in reader:
            count += 1
            assert record is not None
        assert count > 0

    def test_writer_to_bytes(self):
        """Test writing records to bytes."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = Field("245", "1", "0")
        field.add_subfield("a", "Test Title")
        record.add_field(field)

        output = io.BytesIO()
        writer = MARCWriter(output)
        writer.write(record)
        written_bytes = output.getvalue()
        assert len(written_bytes) > 0

    def test_roundtrip_record(self):
        """Test writing then reading a record."""
        original = Record(Leader())
        original.add_control_field("001", "test-123")
        field = Field("245", "1", "0")
        field.add_subfield("a", "Test Title")
        original.add_field(field)

        # Write to bytes
        output = io.BytesIO()
        writer = MARCWriter(output)
        writer.write(original)

        # Read back
        output.seek(0)
        reader = MARCReader(output)
        read_record = next(reader)

        # Verify content
        assert read_record is not None
        assert read_record.control_field("001") == "test-123"


class TestLeader:
    """Test Leader manipulation (from pymarc test_leader.py)."""

    def test_leader_defaults(self):
        """Test default leader values."""
        leader = Leader()
        assert leader is not None

    def test_leader_record_type(self):
        """Test setting record type."""
        leader = Leader()
        leader.record_type = "a"
        assert leader.record_type == "a"

    def test_leader_bibliographic_level(self):
        """Test setting bibliographic level."""
        leader = Leader()
        leader.bibliographic_level = "c"
        assert leader.bibliographic_level == "c"

    def test_leader_encoding_level(self):
        """Test setting encoding level."""
        leader = Leader()
        leader.encoding_level = "4"
        assert leader.encoding_level == "4"

    def test_leader_descriptor_cataloging_form(self):
        """Test descriptor cataloging form."""
        leader = Leader()
        leader.descriptive_cataloging_form = "c"
        assert leader.descriptive_cataloging_form == "c"

    def test_leader_multipart_resource_record_level(self):
        """Test multipart resource level."""
        leader = Leader()
        leader.multipart_resource_record_level = "a"
        assert leader.multipart_resource_record_level == "a"

    def test_leader_single_position_access(self):
        """Test Leader position-based access (pymarc compatibility)."""
        leader = Leader()
        leader.record_status = "c"
        # Access by position 5
        assert leader[5] == "c"

    def test_leader_slice_access(self):
        """Test Leader slice-based access (pymarc compatibility)."""
        leader = Leader()
        # leader[0:5] should return the record length as a string
        record_len_str = leader[0:5]
        assert isinstance(record_len_str, str)
        assert len(record_len_str) == 5

    def test_leader_setitem_by_position(self):
        """Test Leader position-based setting (pymarc compatibility)."""
        leader = Leader()
        leader[5] = "a"  # Set record status at position 5
        assert leader[5] == "a"
        assert leader.record_status == "a"

    def test_leader_position_and_property_stay_in_sync(self):
        """Test that position-based and property-based access stay synchronized."""
        leader = Leader()

        # Set via property
        leader.record_status = "d"
        assert leader[5] == "d"

        # Set via position
        leader[6] = "a"
        assert leader.record_type == "a"

    def test_leader_get_valid_values(self):
        """Test getting valid values for leader positions."""
        # Position 5: Record status
        values = Leader.get_valid_values(5)
        assert values is not None
        assert "a" in values
        assert "c" in values
        assert "d" in values
        assert "n" in values
        assert "p" in values

        # Position 6: Type of record
        values = Leader.get_valid_values(6)
        assert values is not None
        assert "a" in values
        assert "m" in values

        # Position 7: Bibliographic level
        values = Leader.get_valid_values(7)
        assert values is not None
        assert "m" in values
        assert "s" in values

        # Position 17: Encoding level
        values = Leader.get_valid_values(17)
        assert values is not None
        assert " " in values
        assert "1" in values

        # Position 18: Cataloging form
        values = Leader.get_valid_values(18)
        assert values is not None
        assert "a" in values

        # Position 0: No defined values
        values = Leader.get_valid_values(0)
        assert values is None

    def test_leader_is_valid_value(self):
        """Test validating values for leader positions."""
        # Position 5: Record status
        assert Leader.is_valid_value(5, "a") is True
        assert Leader.is_valid_value(5, "c") is True
        assert Leader.is_valid_value(5, "x") is False

        # Position 6: Type of record
        assert Leader.is_valid_value(6, "a") is True
        assert Leader.is_valid_value(6, "m") is True
        assert Leader.is_valid_value(6, "z") is False

        # Position 0: No validation (any value accepted)
        assert Leader.is_valid_value(0, "0") is True
        assert Leader.is_valid_value(0, "x") is True

    def test_leader_get_value_description(self):
        """Test getting descriptions of leader values."""
        # Position 5: Record status
        desc = Leader.get_value_description(5, "a")
        assert desc is not None
        assert "Increase in encoding level" in desc

        desc = Leader.get_value_description(5, "c")
        assert desc is not None
        assert "Corrected or revised" in desc

        # Invalid value
        desc = Leader.get_value_description(5, "x")
        assert desc is None

        # Position 6: Type of record
        desc = Leader.get_value_description(6, "a")
        assert desc is not None
        assert "Language material" in desc

        # Position 0: No descriptions
        desc = Leader.get_value_description(0, "5")
        assert desc is None


# The leader positions pymarc exposes as fixed-width strings of digits, keyed
# by property name, with the slice of the leader each one covers.
NUMERIC_LEADER_POSITIONS = {
    "record_length": slice(0, 5),
    "indicator_count": slice(10, 11),
    "subfield_code_count": slice(11, 12),
    "data_base_address": slice(12, 17),
    "base_address": slice(12, 17),
}
NUMERIC_LEADER = "00714cjm a2200205 i 4500"


class TestLeaderNumericPositions:
    """The numeric leader positions are strings of their full width, as in
    pymarc, over a leader that stores them as numbers."""

    @pytest.mark.parametrize("name", sorted(NUMERIC_LEADER_POSITIONS))
    def test_get_returns_the_leader_slice(self, name):
        value = getattr(Leader(NUMERIC_LEADER), name)
        assert value == NUMERIC_LEADER[NUMERIC_LEADER_POSITIONS[name]]

    def test_default_leader_values_are_zero_padded(self):
        leader = Leader()
        assert leader.record_length == "00000"
        assert leader.base_address == "00000"
        assert leader.indicator_count == "2"
        assert leader.subfield_code_count == "2"

    @pytest.mark.parametrize("name", sorted(NUMERIC_LEADER_POSITIONS))
    def test_set_writes_the_leader_slice(self, name):
        where = NUMERIC_LEADER_POSITIONS[name]
        value = "3" * (where.stop - where.start)
        leader = Leader(NUMERIC_LEADER)
        setattr(leader, name, value)
        assert getattr(leader, name) == value
        assert str(leader)[where] == value
        assert str(leader)[: where.start] == NUMERIC_LEADER[: where.start]
        assert str(leader)[where.stop :] == NUMERIC_LEADER[where.stop :]

    @pytest.mark.parametrize("name", sorted(NUMERIC_LEADER_POSITIONS))
    @pytest.mark.parametrize(
        "value", ["", "a", "33", "321", "003210", "0x321", " 0321"]
    )
    def test_set_rejects_wrong_width_or_non_digits(self, name, value):
        where = NUMERIC_LEADER_POSITIONS[name]
        width = where.stop - where.start
        leader = Leader(NUMERIC_LEADER)
        with pytest.raises(
            mrrc.BadLeaderValue, match=f"must be a {width}-digit str"
        ):
            setattr(leader, name, value)
        assert str(leader) == NUMERIC_LEADER

    @pytest.mark.parametrize("name", sorted(NUMERIC_LEADER_POSITIONS))
    @pytest.mark.parametrize("value", [3, 321, None, b"00321"])
    def test_set_rejects_non_str(self, name, value):
        leader = Leader(NUMERIC_LEADER)
        with pytest.raises(TypeError, match="-digit str"):
            setattr(leader, name, value)
        assert str(leader) == NUMERIC_LEADER

    @pytest.mark.parametrize(
        ("text", "name"),
        [
            ("x0714cjm a2200205 i 4500", "record_length"),
            ("  x14cjm a2200205 i 4500", "record_length"),
            ("00714cjm ax200205 i 4500", "indicator_count"),
            ("00714cjm a2x00205 i 4500", "subfield_code_count"),
            ("00714cjm a22  x05 i 4500", "data_base_address"),
        ],
    )
    def test_constructor_rejects_other_characters(self, text, name):
        with pytest.raises(ValueError, match=name):
            Leader(text)

    @pytest.mark.parametrize(
        ("text", "expected"),
        [
            ("     cjm a22      i 4500", "00000cjm a2200000 i 4500"),
            ("  714cjm a22  205 i 4500", "00714cjm a2200205 i 4500"),
            ("00714cjm a  00205 i 4500", "00714cjm a2200205 i 4500"),
            ("00714cjm a2200205 i     ", "00714cjm a2200205 i     "),
        ],
    )
    def test_leader_string_may_leave_numbers_blank(self, text, expected):
        assert str(Leader(text)) == expected
        record = Record()
        record.leader = text
        assert str(record.leader) == expected

    def test_position_edit_rejects_blank(self):
        leader = Leader(NUMERIC_LEADER)
        with pytest.raises(ValueError, match="record_length"):
            leader[0] = " "
        assert str(leader) == NUMERIC_LEADER

    def test_position_edit_rejects_non_digit(self):
        leader = Leader(NUMERIC_LEADER)
        with pytest.raises(ValueError, match="indicator_count"):
            leader[10] = "x"
        assert str(leader) == NUMERIC_LEADER

    def test_edit_reaches_the_record(self):
        record = Record(Leader(NUMERIC_LEADER))
        record.leader.indicator_count = "3"
        assert record.as_json().count('"00714cjm a3200205 i 4500"') == 1


# mrrc's names for the one-character leader positions.
ONE_CHARACTER_LEADER_POSITIONS = {
    "record_status": 5,
    "record_type": 6,
    "bibliographic_level": 7,
    "control_record_type": 8,
    "character_coding": 9,
    "encoding_level": 17,
    "cataloging_form": 18,
    "multipart_level": 19,
}


class TestLeaderSetterWidths:
    """Each leader setter takes a string of its position's width and
    raises BadLeaderValue, a ValueError, for any other, as pymarc does."""

    @pytest.mark.parametrize("name", sorted(ONE_CHARACTER_LEADER_POSITIONS))
    def test_one_character_position(self, name):
        position = ONE_CHARACTER_LEADER_POSITIONS[name]
        for leader in (Leader(NUMERIC_LEADER), mrrc._mrrc.Leader()):
            before = str(leader)
            for value in ("", "xx", "abc"):
                with pytest.raises(mrrc.BadLeaderValue, match=name):
                    setattr(leader, name, value)
            assert str(leader) == before
            setattr(leader, name, "q")
            assert str(leader)[position] == "q"
            with pytest.raises(TypeError):
                setattr(leader, name, 5)

    def test_reserved_takes_four_characters(self):
        for leader in (Leader(NUMERIC_LEADER), mrrc._mrrc.Leader()):
            for value in ("", "450", "45000"):
                with pytest.raises(mrrc.BadLeaderValue, match="reserved"):
                    leader.reserved = value
            assert str(leader).endswith("4500")
            leader.reserved = "3300"
            assert str(leader).endswith("3300")

    def test_bad_leader_value_is_a_value_error(self):
        assert issubclass(mrrc.BadLeaderValue, mrrc.MrrcException)
        assert issubclass(mrrc.BadLeaderValue, ValueError)
        leader = Leader(NUMERIC_LEADER)
        with pytest.raises(ValueError):
            leader.record_status = "xx"


def _written_leader(record):
    buffer = io.BytesIO()
    MARCWriter(buffer).write(record)
    return buffer.getvalue()[:24].decode("ascii")


def _json_written(record):
    out = io.StringIO()
    writer = mrrc.JSONWriter(out)
    writer.write(record)
    writer.close(close_fh=False)
    return out.getvalue()


def _xml_leader(xml):
    return re.search(r"<leader>(.{24})</leader>", xml).group(1)


# Every entry point that serializes a Record, each returning the 24-character
# leader it emitted.
SERIALIZED_LEADER = {
    "as_marc": lambda r: r.as_marc()[:24].decode("ascii"),
    "to_marc21": lambda r: bytes(r.to_marc21())[:24].decode("ascii"),
    "MARCWriter": _written_leader,
    "to_xml": lambda r: _xml_leader(r.to_xml()),
    "record_to_xml": lambda r: _xml_leader(record_to_xml(r).decode("ascii")),
    "as_json": lambda r: json.loads(r.as_json())["leader"],
    "as_dict": lambda r: r.as_dict()["leader"],
    "JSONWriter": lambda r: json.loads(_json_written(r))[0]["leader"],
}

BINARY_ENTRY_POINTS = ["as_marc", "to_marc21", "MARCWriter"]


def _constructed_record():
    record = Record()
    record.add_field(create_field("245", "1", "0", a="Title"))
    return record


def _constructed_record_with_leader():
    record = Record(Leader())
    record.add_field(create_field("245", "1", "0", a="Title"))
    return record


def _read_record():
    return next(iter(MARCReader(str(TEST_DATA_DIR / "simple_book.mrc"))))


RECORD_ORIGINS = {
    "Record()": _constructed_record,
    "Record(Leader())": _constructed_record_with_leader,
    "MARCReader": _read_record,
}


class TestLeaderEditsAreSerialized:
    """Edits made through ``record.leader`` reach every serializer."""

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_attribute_edit(self, origin, entry_point):
        record = RECORD_ORIGINS[origin]()
        record.leader.record_status = "c"
        assert SERIALIZED_LEADER[entry_point](record)[5] == "c"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_positional_edit(self, origin, entry_point):
        record = RECORD_ORIGINS[origin]()
        record.leader[5] = "c"
        assert SERIALIZED_LEADER[entry_point](record)[5] == "c"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    def test_pymarc_property_name_edit(self, entry_point):
        record = _constructed_record()
        record.leader.type_of_record = "j"
        record.leader.implementation_defined_length = "1"
        serialized = SERIALIZED_LEADER[entry_point](record)
        assert serialized[6] == "j"
        assert serialized[22] == "1"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    def test_leader_passed_to_constructor_stays_attached(self, entry_point):
        leader = Leader()
        record = Record(leader)
        record.add_field(create_field("245", "1", "0", a="Title"))
        leader.record_status = "c"
        assert record.leader is leader
        assert SERIALIZED_LEADER[entry_point](record)[5] == "c"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    def test_assigned_leader_and_later_edits(self, entry_point):
        record = _constructed_record()
        record.leader = Leader("00000cam a2200000   4500")
        record.leader.encoding_level = "7"
        serialized = SERIALIZED_LEADER[entry_point](record)
        assert serialized[5] == "c"
        assert serialized[17] == "7"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_leader_given_to_another_record_stays_with_its_record(
        self, origin, entry_point
    ):
        # pymarc's Record(leader=...) copies the leader it is given.
        record = RECORD_ORIGINS[origin]()
        other = Record(leader=record.leader)
        record.leader.record_status = "d"
        other.leader.record_status = "p"
        assert SERIALIZED_LEADER[entry_point](record)[5] == "d"
        assert SERIALIZED_LEADER[entry_point](other)[5] == "p"
        assert other.leader is not record.leader

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_leader_assigned_from_another_record_stays_with_its_record(
        self, origin, entry_point
    ):
        record = RECORD_ORIGINS[origin]()
        other = _constructed_record()
        other.leader = record.leader
        record.leader.record_status = "d"
        assert SERIALIZED_LEADER[entry_point](record)[5] == "d"
        assert str(other.leader)[5] == SERIALIZED_LEADER[entry_point](other)[5]
        other.leader.record_status = "p"
        assert SERIALIZED_LEADER[entry_point](other)[5] == "p"
        assert SERIALIZED_LEADER[entry_point](record)[5] == "d"

    @pytest.mark.parametrize("entry_point", sorted(SERIALIZED_LEADER))
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_replaced_leader_no_longer_changes_the_record(
        self, origin, entry_point
    ):
        record = RECORD_ORIGINS[origin]()
        old = record.leader
        record.leader = Leader("00000cam a2200000 a 4500")
        old.record_status = "x"
        old[6] = "z"
        serialized = SERIALIZED_LEADER[entry_point](record)
        assert serialized[5:7] == "ca"
        assert str(record.leader)[5:7] == "ca"

    def test_leader_given_to_a_second_constructor_is_not_changed(self):
        # The constructor's 22/4500 rewrite applies to the copy, not to the
        # leader of the record it came from.
        record = _read_record()
        record.leader[10:12] = "33"
        before = str(record.leader)
        other = Record(leader=record.leader)
        assert str(record.leader) == before
        assert str(other.leader)[10:12] == "22"

    def test_unattached_leader_given_to_constructor_is_shared(self):
        leader = Leader()
        record = Record(leader)
        assert record.leader is leader

    @pytest.mark.parametrize("entry_point", BINARY_ENTRY_POINTS)
    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_binary_output_declares_utf8(self, origin, entry_point):
        # Field values are always serialized as UTF-8, so the binary leader
        # declares UTF-8 even when position 09 says MARC-8 in memory.
        record = RECORD_ORIGINS[origin]()
        record.leader.character_coding = " "
        record.add_field(create_field("650", " ", "0", a="Café"))
        assert SERIALIZED_LEADER[entry_point](record)[9] == "a"


class TestLeaderDoesNotKeepRecordAlive:
    """A record is freed when its last reference goes, without waiting for
    the cycle collector: its leader must not hold it in a reference cycle."""

    @pytest.fixture(autouse=True)
    def _no_cycle_collector(self):
        gc.disable()
        yield
        gc.enable()

    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_record_is_freed_by_reference_counting(self, origin):
        record = RECORD_ORIGINS[origin]()
        ref = weakref.ref(record)
        del record
        assert ref() is None

    @pytest.mark.parametrize("origin", sorted(RECORD_ORIGINS))
    def test_record_with_accessed_leader_is_freed(self, origin):
        record = RECORD_ORIGINS[origin]()
        record.leader.record_status = "c"
        ref = weakref.ref(record)
        del record
        assert ref() is None

    def test_leader_outliving_its_record_accepts_edits(self):
        record = _constructed_record()
        leader = record.leader
        del record
        leader.record_status = "c"
        assert leader.record_status == "c"


class TestEncoding:
    """Test encoding handling (from pymarc test_utf8.py, test_marc8.py)."""

    def test_utf8_record_creation(self):
        """Test creating records with UTF-8 data."""
        record = Record(Leader())
        field = Field("245", "1", "0")
        field.add_subfield("a", "Rū Harison no wārudo")  # UTF-8 string
        record.add_field(field)
        assert record.get_field("245") is not None

    def test_special_characters(self):
        """Test handling special characters."""
        record = Record(Leader())
        field = Field("650", " ", "0")
        field.add_subfield("a", "Müller")  # Umlaut
        field.add_subfield("a", "Café")  # Accent
        record.add_field(field)
        assert record.get_field("650") is not None

    def test_encoding_to_marc(self):
        """Test encoding record to MARC."""
        record = Record(Leader())
        field = Field("245", "1", "0")
        field.add_subfield("a", "Test")
        record.add_field(field)
        encoded = record.to_marc21()
        assert encoded is not None
        assert record.as_marc() == encoded


class TestRecordBinarySerialization:
    def test_as_marc_returns_bytes(self):
        record = Record(
            fields=[
                Field(
                    "245", "1", "0", subfields=[Subfield("a", "Test Title")]
                ),
            ]
        )
        record.add_control_field("001", "test-id")
        result = record.as_marc()
        assert isinstance(result, bytes)
        assert len(result) > 0

    def test_as_marc21_alias(self):
        record = Record(
            fields=[
                Field("245", "1", "0", subfields=[Subfield("a", "Test")]),
            ]
        )
        record.add_control_field("001", "test-id")
        assert record.as_marc() == record.as_marc21()

    def test_as_marc_roundtrip(self):
        record = Record(
            fields=[
                Field(
                    "245",
                    "1",
                    "0",
                    subfields=[Subfield("a", "Roundtrip Test")],
                ),
            ]
        )
        record.add_control_field("001", "rt-001")
        marc_bytes = record.as_marc()
        reader = MARCReader(io.BytesIO(marc_bytes))
        recovered = next(reader)
        assert recovered.title == "Roundtrip Test"


class TestPymarcJsonSchema:
    def test_as_dict_structure(self):
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        record.add_field(
            Field(
                "245",
                "1",
                "0",
                subfields=[
                    Subfield("a", "Title"),
                    Subfield("c", "Author"),
                ],
            )
        )
        d = record.as_dict()
        assert "leader" in d
        assert "fields" in d
        assert isinstance(d["fields"], list)

    def test_as_dict_control_field_format(self):
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        d = record.as_dict()
        # Find the 001 field in the list
        cf = None
        for f in d["fields"]:
            if "001" in f:
                cf = f
                break
        assert cf == {"001": "test-id"}

    def test_as_dict_data_field_format(self):
        record = Record(
            fields=[
                Field(
                    "245",
                    "1",
                    "0",
                    subfields=[
                        Subfield("a", "Title"),
                        Subfield("c", "Author"),
                    ],
                ),
            ]
        )
        d = record.as_dict()
        # Find 245 in fields list
        df = None
        for f in d["fields"]:
            if "245" in f:
                df = f
                break
        assert df is not None
        inner = df["245"]
        assert inner["ind1"] == "1"
        assert inner["ind2"] == "0"
        assert isinstance(inner["subfields"], list)
        assert inner["subfields"][0] == {"a": "Title"}
        assert inner["subfields"][1] == {"c": "Author"}

    def test_as_dict_duplicate_subfield_codes_preserved(self):
        record = Record(
            fields=[
                Field(
                    "650",
                    " ",
                    "0",
                    subfields=[
                        Subfield("a", "Topic 1"),
                        Subfield("a", "Topic 2"),
                    ],
                ),
            ]
        )
        d = record.as_dict()
        df = None
        for f in d["fields"]:
            if "650" in f:
                df = f
                break
        sfs = df["650"]["subfields"]
        assert len(sfs) == 2
        assert sfs[0] == {"a": "Topic 1"}
        assert sfs[1] == {"a": "Topic 2"}

    def test_as_json_returns_string(self):
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        result = record.as_json()
        assert isinstance(result, str)
        parsed = json.loads(result)
        assert "leader" in parsed

    def test_as_json_kwargs_forwarded(self):
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        result = record.as_json(indent=2)
        assert "\n" in result


class TestSerialization:
    """Test serialization formats (from pymarc test_json.py, test_xml.py)."""

    def test_json_serialization(self):
        """Test JSON serialization."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        record.add_field(field)

        parsed = json.loads(record.as_json())
        assert parsed["fields"][0] == {"001": "test-id"}

    def test_xml_serialization(self):
        """Test XML serialization."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        record.add_field(field)

        xml_str = record.to_xml()
        assert xml_str is not None
        assert "<" in xml_str

    def test_dublin_core_serialization(self):
        """Test Dublin Core serialization."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        record.add_field(field)

        dc_xml = record.to_dublin_core()
        assert dc_xml is not None


class TestConstructorKwargs:
    """Test Field and Record constructor keyword arguments for pymarc parity."""

    def test_field_with_indicators_kwarg(self):
        """Test Field with indicators= kwarg."""
        field = Field("245", indicators=["1", "0"])
        assert field.indicator1 == "1"
        assert field.indicator2 == "0"

    def test_field_with_subfields_kwarg(self):
        """Test Field with subfields= kwarg."""
        field = Field("245", "1", "0", subfields=[Subfield("a", "Test Title")])
        assert field["a"] == "Test Title"
        assert len(field.subfields()) == 1

    def test_field_with_indicators_and_subfields(self):
        """Test Field with both indicators= and subfields= kwargs."""
        field = Field(
            "245",
            indicators=["1", "0"],
            subfields=[
                Subfield("a", "Pragmatic Programmer"),
                Subfield("c", "Hunt and Thomas"),
            ],
        )
        assert field.indicator1 == "1"
        assert field.indicator2 == "0"
        assert field["a"] == "Pragmatic Programmer"
        assert field["c"] == "Hunt and Thomas"
        assert len(field.subfields()) == 2

    def test_record_with_fields_kwarg(self):
        """Test Record with fields= kwarg."""
        title = Field("245", "1", "0", subfields=[Subfield("a", "My Book")])
        author = Field("100", "1", " ", subfields=[Subfield("a", "Doe, John")])
        record = Record(fields=[title, author])
        assert record.title == "My Book"
        assert record.get_field("100") is not None

    def test_full_inline_construction(self):
        """Test the exact pattern from the issue: full inline construction."""
        record = Record(
            fields=[
                Field(
                    "245",
                    indicators=["0", "1"],
                    subfields=[
                        Subfield("a", "Pragmatic Programmer"),
                    ],
                ),
                Field(
                    "100",
                    "1",
                    " ",
                    subfields=[
                        Subfield("a", "Hunt, Andrew"),
                    ],
                ),
                Field(
                    "650",
                    " ",
                    "0",
                    subfields=[
                        Subfield("a", "Computer programming"),
                    ],
                ),
            ]
        )
        assert record.title == "Pragmatic Programmer"
        assert len(record.get_fields("650")) == 1

    def test_field_backward_compat_positional_indicators(self):
        """Test backward compatibility: Field('245', '0', '1') still works."""
        field = Field("245", "0", "1")
        assert field.indicator1 == "0"
        assert field.indicator2 == "1"

    def test_record_backward_compat_no_args(self):
        """Test backward compatibility: Record() with no args still works."""
        record = Record()
        assert record is not None
        assert len(record.fields()) == 0

    def test_record_with_leader_and_fields(self):
        """Test Record with both leader and fields kwargs."""
        leader = Leader()
        leader.record_type = "a"
        leader.bibliographic_level = "m"
        record = Record(
            leader,
            fields=[
                Field("245", "1", "0", subfields=[Subfield("a", "Title")]),
            ],
        )
        assert record.leader.record_type == "a"
        assert record.title == "Title"


class TestFieldUnification:
    """Test unified Field class for both control and data fields (pymarc compatibility)."""

    def test_field_with_data_creates_control_field(self):
        """Field('001', data='12345') creates a control field."""
        field = Field("001", data="12345")
        assert field.is_control_field()
        assert field.tag == "001"
        assert field.data == "12345"

    def test_data_field_is_not_control(self):
        """Field('245', '1', '0') is not a control field."""
        field = Field("245", "1", "0")
        assert not field.is_control_field()
        assert field.data is None

    def test_control_field_isinstance(self):
        """ControlField is a subclass of Field."""
        cf = ControlField("001", "12345")
        assert isinstance(cf, Field)
        assert cf.is_control_field()

    def test_control_field_backward_compat_class(self):
        """ControlField class still works as backward-compatible alias."""
        cf = ControlField("003", "DLC")
        assert cf.tag == "003"
        assert cf.data == "DLC"
        assert cf.is_control_field()

    def test_control_field_keeps_any_tag(self):
        """ControlField makes a control field even for a tag that Field
        would make a data field, and MARCXML, which marks control fields
        explicitly, keeps it one. (ISO 2709 readers decide by tag.)"""
        cf = ControlField("FMT", "BK")
        assert cf.is_control_field()
        assert cf.data == "BK"
        record = Record(Leader())
        record.add_field(cf)
        assert record["FMT"].data == "BK"
        reread = xml_to_records(record_to_xml(record).decode("ascii"))[0]
        assert reread["FMT"].is_control_field()
        assert reread["FMT"].data == "BK"

    def test_record_getitem_returns_field_for_control(self):
        """Record['001'] returns a Field instance (not ControlField)."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = record["001"]
        assert isinstance(field, Field)
        assert field.data == "test-id"

    def test_record_getitem_raises_keyerror(self):
        """Record['999'] raises KeyError."""
        record = Record(Leader())
        with pytest.raises(KeyError):
            record["999"]

    def test_record_get_returns_none_for_missing(self):
        """record.get('999') returns None."""
        record = Record(Leader())
        assert record.get("999") is None
        assert record.get("001") is None

    def test_record_get_returns_field_for_existing(self):
        """record.get('001') returns a Field for existing control fields."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        field = record.get("001")
        assert isinstance(field, Field)
        assert field.data == "test-id"

    def test_get_fields_includes_control_fields(self):
        """get_fields() returns Field instances for both control and data fields."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        record.add_control_field("003", "DLC")
        record.add_field(
            Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        )

        all_fields = record.get_fields()
        tags = [f.tag for f in all_fields]
        assert "001" in tags
        assert "003" in tags
        assert "245" in tags
        for f in all_fields:
            assert isinstance(f, Field)

    def test_get_fields_by_control_tag(self):
        """get_fields('001') returns a list with the control field."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        fields = record.get_fields("001")
        assert len(fields) == 1
        assert fields[0].data == "test-id"

    def test_add_field_with_control_field(self):
        """add_field() accepts a Field created with data=."""
        record = Record(Leader())
        record.add_field(Field("001", data="12345"))
        assert record.control_field("001") == "12345"

    def test_fields_method_includes_control_fields(self):
        """record.fields() includes control fields as Field instances."""
        record = Record(Leader())
        record.add_control_field("001", "test-id")
        record.add_field(
            Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        )

        all_fields = record.fields()
        tags = [f.tag for f in all_fields]
        assert "001" in tags
        assert "245" in tags

    def test_default_indicators_are_spaces(self):
        """Default indicators should be spaces (matching pymarc)."""
        field = Field("245")
        assert field.indicator1 == " "
        assert field.indicator2 == " "


class TestFieldStringRepresentation:
    """Test Field.__str__ and __repr__ match pymarc format."""

    def test_data_field_str(self):
        """str(field) returns pymarc MARC display format for data fields."""
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("a", "The Great Gatsby"),
                Subfield("c", "F. Scott Fitzgerald"),
            ],
        )
        assert str(field) == "=245  10$aThe Great Gatsby$cF. Scott Fitzgerald"

    def test_control_field_str(self):
        """str(field) returns pymarc format for control fields."""
        field = Field("001", data="12345")
        assert str(field) == "=001  12345"

    def test_data_field_str_blank_indicators(self):
        """Blank indicators display as backslash."""
        field = Field("650", " ", "0", subfields=[Subfield("a", "Python")])
        assert str(field) == "=650  \\0$aPython"

    def test_field_repr(self):
        """repr(field) should be informative."""
        field = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        r = repr(field)
        assert "245" in r

    def test_control_field_repr(self):
        """repr for control field."""
        field = Field("001", data="12345")
        r = repr(field)
        assert "001" in r


class TestRecordPropertyAccessors:
    """Verify Record convenience accessors are properties (not methods)."""

    def _make_record(self):
        """Create a record with various fields for testing."""
        record = Record()
        record.add_field(create_field("245", "1", "0", a="Test Title"))
        record.add_field(create_field("100", "1", " ", a="Smith, John"))
        record.add_field(create_field("020", " ", " ", a="0201616165"))
        record.add_field(create_field("022", " ", " ", a="0028-0836"))
        record.add_field(
            create_field(
                "260", " ", " ", a="Place :", b="Publisher,", c="2023"
            )
        )
        record.add_field(create_field("650", " ", "0", a="Testing."))
        record.add_field(create_field("852", " ", " ", a="Library"))
        record.add_field(create_field("500", " ", " ", a="A note."))
        record.add_field(create_field("130", " ", " ", a="Uniform"))
        record.add_field(create_field("086", " ", " ", a="Y 1.1/2:"))
        record.add_field(create_field("222", " ", " ", a="ISSN Title"))
        record.add_field(create_field("024", "8", " ", a="1234-5678"))
        record.add_field(create_field("490", "1", " ", a="Series Name"))
        record.add_field(create_field("300", " ", " ", a="100 p."))
        record.add_field(create_field("700", "1", " ", a="Jones, Mary"))
        return record

    def test_title_is_property(self):
        """record.title returns a value, not a bound method."""
        record = self._make_record()
        assert record.title == "Test Title"
        assert not callable(record.title) or isinstance(record.title, str)

    def test_author_is_property(self):
        record = self._make_record()
        assert "Smith" in record.author

    def test_isbn_is_property(self):
        record = self._make_record()
        assert record.isbn == "0201616165"

    def test_issn_is_property(self):
        record = self._make_record()
        assert record.issn == "0028-0836"

    def test_subjects_is_property(self):
        record = self._make_record()
        assert isinstance(record.subjects, list)
        assert [f["a"] for f in record.subjects] == ["Testing."]

    def test_publisher_is_property(self):
        record = self._make_record()
        assert record.publisher is not None

    def test_location_is_property(self):
        record = self._make_record()
        assert isinstance(record.location, list)

    def test_notes_is_property(self):
        record = self._make_record()
        assert isinstance(record.notes, list)

    def test_uniform_title_is_property(self):
        record = self._make_record()
        assert record.uniform_title is not None

    def test_sudoc_is_property(self):
        record = self._make_record()
        assert record.sudoc is not None

    def test_issn_title_is_property(self):
        record = self._make_record()
        assert record.issn_title is not None

    def test_issnl_is_property(self):
        """issnl reads 022 $l."""
        record = self._make_record()
        assert record.issnl is None
        record["022"].add_subfield("l", "0028-0836")
        assert record.issnl == "0028-0836"

    def test_pubyear_returns_str(self):
        """pubyear must return str, not int, matching pymarc."""
        record = self._make_record()
        year = record.pubyear
        assert year is not None
        assert isinstance(year, str)
        assert year == "2023"

    def test_pubyear_none_returns_none(self):
        """pubyear returns None when no year field exists."""
        record = Record()
        assert record.pubyear is None

    def test_series_is_property(self):
        record = self._make_record()
        assert record.series is not None

    def test_physical_description_is_property(self):
        record = self._make_record()
        assert record.physical_description is not None

    def test_physicaldescription_alias(self):
        """physicaldescription is an alias for physical_description."""
        record = self._make_record()
        assert record.physicaldescription == record.physical_description

    def test_uniformtitle_alias(self):
        """uniformtitle is an alias for uniform_title."""
        record = self._make_record()
        assert record.uniformtitle == record.uniform_title

    def test_addedentries(self):
        """addedentries returns the 7XX added entry fields."""
        record = self._make_record()
        entries = record.addedentries
        assert isinstance(entries, list)
        assert len(entries) >= 1
        assert any("Jones" in str(e) for e in entries)


class TestBulkFieldOperations:
    """Test bulk add/remove field operations (pymarc compatibility)."""

    def test_add_multiple_fields(self):
        """add_field(*fields) accepts multiple fields at once."""
        record = Record(Leader())
        f1 = Field("100", "1", " ", subfields=[Subfield("a", "Author")])
        f2 = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        f3 = Field("650", " ", "0", subfields=[Subfield("a", "Subject")])
        record.add_field(f1, f2, f3)
        assert record.get_field("100") is not None
        assert record.get_field("245") is not None
        assert record.get_field("650") is not None

    def test_add_field_single_still_works(self):
        """add_field still works with a single argument (backward compat)."""
        record = Record(Leader())
        f = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        record.add_field(f)
        assert record.get_field("245") is not None

    def test_remove_field_by_object(self):
        """remove_field accepts a Field object."""
        record = Record(Leader())
        f = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        record.add_field(f)
        record.remove_field(f)
        assert record.get_field("245") is None

    def test_remove_field_multiple(self):
        """remove_field accepts multiple Field objects."""
        record = Record(Leader())
        f1 = Field("100", "1", " ", subfields=[Subfield("a", "Author")])
        f2 = Field("650", " ", "0", subfields=[Subfield("a", "Subject")])
        record.add_field(f1, f2)
        record.remove_field(f1, f2)
        assert record.get_field("100") is None
        assert record.get_field("650") is None

    def test_remove_field_returns_none(self):
        """remove_field returns None (not a list)."""
        record = Record(Leader())
        f = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        record.add_field(f)
        result = record.remove_field(f)
        assert result is None

    def test_remove_fields_by_tags(self):
        """remove_fields(*tags) removes all fields with given tags."""
        record = Record(Leader())
        record.add_field(
            Field("650", " ", "0", subfields=[Subfield("a", "Subject")])
        )
        record.add_field(
            Field("700", "1", " ", subfields=[Subfield("a", "Author")])
        )
        record.remove_fields("650", "700")
        assert record.get_field("650") is None
        assert record.get_field("700") is None

    def test_remove_fields_returns_none(self):
        """remove_fields returns None."""
        record = Record(Leader())
        record.add_field(
            Field("650", " ", "0", subfields=[Subfield("a", "Subject")])
        )
        result = record.remove_fields("650")
        assert result is None


class TestOrderedFieldInsertion:
    """Test ordered and grouped field insertion (pymarc compatibility)."""

    def test_add_ordered_field(self):
        """add_ordered_field inserts field in tag-sorted position."""
        record = Record(
            fields=[
                Field("100", "1", " ", subfields=[Subfield("a", "Author")]),
                Field("650", " ", "0", subfields=[Subfield("a", "Subject")]),
            ]
        )
        f245 = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        record.add_ordered_field(f245)
        tags = [f.tag for f in record.get_fields()]
        # Filter to just data field tags (not control fields)
        data_tags = [t for t in tags if t >= "010"]
        assert data_tags == ["100", "245", "650"]

    def test_add_ordered_field_at_end(self):
        record = Record(
            fields=[
                Field("100", "1", " ", subfields=[Subfield("a", "Author")]),
            ]
        )
        f650 = Field("650", " ", "0", subfields=[Subfield("a", "Subject")])
        record.add_ordered_field(f650)
        data_tags = [f.tag for f in record.get_fields() if f.tag >= "010"]
        assert data_tags == ["100", "650"]

    def test_add_grouped_field(self):
        record = Record(
            fields=[
                Field("650", " ", "0", subfields=[Subfield("a", "Subject 1")]),
                Field("650", " ", "0", subfields=[Subfield("a", "Subject 2")]),
                Field("700", "1", " ", subfields=[Subfield("a", "Author")]),
            ]
        )
        f650 = Field("650", " ", "0", subfields=[Subfield("a", "Subject 3")])
        record.add_grouped_field(f650)
        data_tags = [f.tag for f in record.get_fields() if f.tag >= "010"]
        assert data_tags == ["650", "650", "650", "700"]

    def test_add_grouped_field_no_existing(self):
        record = Record(
            fields=[
                Field("100", "1", " ", subfields=[Subfield("a", "Author")]),
                Field("650", " ", "0", subfields=[Subfield("a", "Subject")]),
            ]
        )
        f245 = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        record.add_grouped_field(f245)
        data_tags = [f.tag for f in record.get_fields() if f.tag >= "010"]
        assert data_tags == ["100", "245", "650"]


class TestFieldLinkage:
    def test_linkage_occurrence_num(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("6", "880-03"),
                Subfield("a", "Title"),
            ],
        )
        assert field.linkage_occurrence_num() == "03"

    def test_linkage_occurrence_num_no_subfield_6(self):
        field = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        assert field.linkage_occurrence_num() is None

    def test_linkage_occurrence_num_no_dash(self):
        """A $6 without a hyphen raises IndexError, as in pymarc."""
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("6", "880"),
                Subfield("a", "Title"),
            ],
        )
        with pytest.raises(IndexError):
            field.linkage_occurrence_num()


class TestSubfieldPositionalInsert:
    def test_add_subfield_default_appends(self):
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        field.add_subfield("c", "Author")
        subs = field.subfields()
        assert subs[0].code == "a"
        assert subs[1].code == "c"

    def test_add_subfield_at_position(self):
        field = Field("245", "1", "0")
        field.add_subfield("a", "Title")
        field.add_subfield("c", "Author")
        field.add_subfield("b", "Subtitle", pos=1)
        subs = field.subfields()
        assert subs[0].code == "a"
        assert subs[1].code == "b"
        assert subs[2].code == "c"

    def test_add_subfield_at_zero(self):
        field = Field("245", "1", "0")
        field.add_subfield("c", "Author")
        field.add_subfield("a", "Title", pos=0)
        subs = field.subfields()
        assert subs[0].code == "a"
        assert subs[1].code == "c"


class TestFieldValueMethods:
    def test_value_data_field(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("a", "The Great Gatsby"),
                Subfield("c", "F. Scott Fitzgerald"),
            ],
        )
        assert field.value() == "The Great Gatsby F. Scott Fitzgerald"

    def test_value_control_field(self):
        field = Field("001", data="12345")
        assert field.value() == "12345"

    def test_value_single_subfield(self):
        field = Field("020", " ", " ", subfields=[Subfield("a", "0201616165")])
        assert field.value() == "0201616165"

    def test_format_field_data(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("a", "The Great Gatsby"),
                Subfield("c", "F. Scott Fitzgerald"),
            ],
        )
        assert field.format_field() == "The Great Gatsby F. Scott Fitzgerald"

    def test_format_field_control(self):
        field = Field("001", data="12345")
        assert field.format_field() == "12345"

    def test_format_field_subject_subdivisions(self):
        field = Field(
            "650",
            " ",
            "0",
            subfields=[
                Subfield("a", "Cats"),
                Subfield("x", "Behavior"),
                Subfield("z", "France"),
                Subfield("v", "Juvenile literature."),
            ],
        )
        assert (
            field.format_field()
            == "Cats -- Behavior -- France -- Juvenile literature."
        )

    def test_format_field_skips_linkage(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[Subfield("6", "880-02"), Subfield("a", "Title")],
        )
        assert field.format_field() == "Title"
        assert field.value() == "880-02 Title"

    def test_value_strips_each_subfield(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[Subfield("a", " Title / "), Subfield("c", "A. ")],
        )
        assert field.value() == "Title / A."

    def test_str_control_field_spaces_as_backslashes(self):
        field = Field("008", data="850101s1985    nyu")
        assert str(field) == "=008  850101s1985\\\\\\\\nyu"


class TestFieldBinarySerialization:
    def test_field_as_marc_returns_bytes(self):
        field = Field("245", "1", "0", subfields=[Subfield("a", "Title")])
        result = field.as_marc()
        assert isinstance(result, bytes)
        assert len(result) > 0

    def test_control_field_as_marc(self):
        field = Field("001", data="12345")
        result = field.as_marc()
        assert isinstance(result, bytes)
        assert b"12345" in result

    def test_field_as_marc21_alias(self):
        field = Field("245", "1", "0", subfields=[Subfield("a", "Test")])
        assert field.as_marc() == field.as_marc21()

    def test_field_as_marc_contains_subfield_data(self):
        field = Field(
            "245",
            "1",
            "0",
            subfields=[
                Subfield("a", "Title"),
                Subfield("c", "Author"),
            ],
        )
        result = field.as_marc()
        assert b"Title" in result
        assert b"Author" in result


class TestConvenienceFunctions:
    def test_map_records(self):
        """map_records applies a function to each record in a file."""
        from pathlib import Path

        test_file = Path(__file__).parent.parent / "data" / "simple_book.mrc"
        titles = []
        from mrrc import map_records

        map_records(lambda r: titles.append(r.title), str(test_file))
        assert len(titles) > 0

    def test_parse_json_to_array(self):
        """parse_json_to_array parses pymarc-format JSON."""
        from mrrc import parse_json_to_array

        record = Record(
            fields=[
                Field("245", "1", "0", subfields=[Subfield("a", "Title")]),
            ]
        )
        record.add_control_field("001", "test-id")
        json_str = record.as_json()
        json_array = "[" + json_str + "]"
        records = parse_json_to_array(json_array)
        assert len(records) == 1
        assert isinstance(records[0], Record)


class TestMarcConstants:
    def test_constants_importable(self):
        from mrrc import (
            DIRECTORY_ENTRY_LEN,
            END_OF_FIELD,
            END_OF_RECORD,
            LEADER_LEN,
            SUBFIELD_INDICATOR,
        )

        assert LEADER_LEN == 24
        assert DIRECTORY_ENTRY_LEN == 12
        assert END_OF_FIELD == "\x1e"
        assert END_OF_RECORD == "\x1d"
        assert SUBFIELD_INDICATOR == "\x1f"

    def test_xml_constants(self):
        from mrrc import MARC_XML_NS, MARC_XML_SCHEMA

        assert "loc.gov" in MARC_XML_NS
        assert "loc.gov" in MARC_XML_SCHEMA


class TestExceptionHierarchy:
    def test_exception_classes_importable(self):
        from mrrc import (
            BaseAddressInvalid,
            BaseAddressNotFound,
            EndOfRecordNotFound,
            FatalReaderError,
            FieldNotFound,
            MrrcException,
            RecordDirectoryInvalid,
            RecordLeaderInvalid,
            RecordLengthInvalid,
        )

        assert issubclass(RecordLengthInvalid, MrrcException)
        assert issubclass(RecordLeaderInvalid, MrrcException)
        assert issubclass(BaseAddressInvalid, MrrcException)
        assert issubclass(BaseAddressNotFound, MrrcException)
        assert issubclass(RecordDirectoryInvalid, MrrcException)
        assert issubclass(EndOfRecordNotFound, MrrcException)
        assert issubclass(FieldNotFound, MrrcException)
        assert issubclass(FatalReaderError, MrrcException)

    def test_exception_hierarchy(self):
        from mrrc import MrrcException, RecordLengthInvalid

        try:
            raise RecordLengthInvalid("bad length")
        except MrrcException as e:
            assert "bad length" in str(e)

    def test_exceptions_are_exceptions(self):
        from mrrc import MrrcException

        assert issubclass(MrrcException, Exception)


class TestLegacySubfields:
    def test_convert_legacy_subfields(self):
        result = Field.convert_legacy_subfields(
            ["a", "Title", "b", "Subtitle"]
        )
        assert len(result) == 2
        assert result[0].code == "a"
        assert result[0].value == "Title"
        assert result[1].code == "b"
        assert result[1].value == "Subtitle"

    def test_convert_empty_list(self):
        result = Field.convert_legacy_subfields([])
        assert result == []


class TestParseXmlToArray:
    def test_parse_xml_from_string(self):
        xml = """<?xml version="1.0" encoding="UTF-8"?>
        <collection xmlns="http://www.loc.gov/MARC21/slim">
          <record>
            <leader>00000nam a2200000 a 4500</leader>
            <controlfield tag="001">test-id</controlfield>
            <datafield tag="245" ind1="1" ind2="0">
              <subfield code="a">Test Title</subfield>
            </datafield>
          </record>
        </collection>"""
        from mrrc import parse_xml_to_array

        records = parse_xml_to_array(xml)
        assert len(records) >= 1
        assert isinstance(records[0], Record)

    def test_parse_xml_from_file_object(self):
        import io

        xml = """<?xml version="1.0" encoding="UTF-8"?>
        <collection xmlns="http://www.loc.gov/MARC21/slim">
          <record>
            <leader>00000nam a2200000 a 4500</leader>
            <controlfield tag="001">test-id</controlfield>
          </record>
        </collection>"""
        from mrrc import parse_xml_to_array

        records = parse_xml_to_array(io.StringIO(xml))
        assert len(records) >= 1

    def test_parse_xml_returns_list(self):
        xml = """<?xml version="1.0" encoding="UTF-8"?>
        <collection xmlns="http://www.loc.gov/MARC21/slim">
        </collection>"""
        from mrrc import parse_xml_to_array

        records = parse_xml_to_array(xml)
        assert isinstance(records, list)

    @pytest.mark.parametrize(
        "path", ["no-such-file.xml", "records/missing.xml", "not xml at all"]
    )
    def test_parse_xml_missing_path_raises(self, path, tmp_path, monkeypatch):
        """A string that is not XML text is a path, and a missing file
        raises, as in pymarc; it returned an empty list."""
        from mrrc import parse_xml_to_array

        monkeypatch.chdir(tmp_path)
        with pytest.raises(FileNotFoundError):
            parse_xml_to_array(path)

    def test_parse_xml_missing_pathlib_path_raises(self, tmp_path):
        from mrrc import parse_xml_to_array

        with pytest.raises(FileNotFoundError):
            parse_xml_to_array(tmp_path / "missing.xml")

    @pytest.mark.parametrize("prefix", ["", "  \n\t", "\ufeff"])
    def test_parse_xml_text_with_leading_whitespace_or_bom(self, prefix):
        from mrrc import parse_xml_to_array

        xml = (
            '<collection xmlns="http://www.loc.gov/MARC21/slim"><record>'
            "<leader>00000nam a2200000 a 4500</leader>"
            '<controlfield tag="001">x</controlfield></record></collection>'
        )
        (record,) = parse_xml_to_array(prefix + xml)
        assert record["001"].data == "x"

    @staticmethod
    def _declared(encoding: str) -> bytes:
        return (
            f'<?xml version="1.0" encoding="{encoding}"?>\n'
            '<collection xmlns="http://www.loc.gov/MARC21/slim"><record>'
            "<leader>00000nam a2200000 a 4500</leader>"
            '<datafield tag="245" ind1="1" ind2="0">'
            '<subfield code="a">Caf\u00e9 \u00e0 Paris</subfield>'
            "</datafield></record></collection>"
        ).encode(encoding)

    @pytest.mark.parametrize(
        "encoding", ["ISO-8859-1", "windows-1252", "UTF-16", "UTF-8"]
    )
    @pytest.mark.parametrize("source", ["bytes", "BytesIO", "path", "file"])
    def test_parse_xml_honors_the_declared_encoding(
        self, encoding, source, tmp_path
    ):
        """Bytes, a path, and a binary file are decoded as the XML
        declaration (or a byte order mark) says, as pymarc does."""
        import io

        from mrrc import parse_xml_to_array

        data = self._declared(encoding)
        path = tmp_path / "records.xml"
        path.write_bytes(data)
        if source == "file":
            with open(path, "rb") as fh:
                (record,) = parse_xml_to_array(fh)
        else:
            (record,) = parse_xml_to_array(
                {"bytes": data, "BytesIO": io.BytesIO(data), "path": path}[
                    source
                ]
            )
        assert record["245"]["a"] == "Caf\u00e9 \u00e0 Paris"

    def test_parse_xml_declared_encoding_matches_pymarc(self):
        import io

        pymarc = pytest.importorskip("pymarc")
        from mrrc import parse_xml_to_array

        data = self._declared("ISO-8859-1")
        ours = parse_xml_to_array(io.BytesIO(data))
        theirs = pymarc.parse_xml_to_array(io.BytesIO(data))
        assert ours[0]["245"]["a"] == theirs[0]["245"]["a"]

    def test_parse_xml_unknown_declared_encoding_raises(self):
        from mrrc import parse_xml_to_array

        with pytest.raises(LookupError):
            parse_xml_to_array(
                self._declared("UTF-8").replace(b"UTF-8", b"x-none")
            )

    def test_parse_xml_from_path_string(self, tmp_path):
        from mrrc import parse_xml_to_array

        path = tmp_path / "one.xml"
        path.write_text(
            '<collection xmlns="http://www.loc.gov/MARC21/slim"><record>'
            "<leader>00000nam a2200000 a 4500</leader>"
            '<controlfield tag="001">y</controlfield></record></collection>',
            encoding="utf-8",
        )
        (record,) = parse_xml_to_array(str(path))
        assert record["001"].data == "y"


if __name__ == "__main__":
    pytest.main([__file__, "-v"])
