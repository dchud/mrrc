"""
Tests for MARCReader to_unicode, permissive, and recovery_mode flags.

Verifies pymarc-compatible constructor kwargs and mrrc-native recovery_mode.
"""

import io
import warnings

import pytest

import mrrc

# ============================================================================
# Helpers
# ============================================================================


def _build_valid_record_bytes() -> bytes:
    """Build a minimal valid MARC record and return as bytes."""
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="test001"))
    record.add_field(
        mrrc.Field("008", data="230327s2023    wau    ef     000 1 eng d")
    )
    f245 = mrrc.Field("245", "1", "0")
    f245.add_subfield("a", "Test title")
    record.add_field(f245)
    output = io.BytesIO()
    writer = mrrc.MARCWriter(output)
    writer.write_record(record)
    writer.close(close_fh=False)
    return output.getvalue()


def _build_malformed_record_bytes() -> bytes:
    """Build a record with valid leader length but corrupt directory/data.

    The leader claims 50 bytes total with a base address of 25 (1 directory
    entry of 12 bytes + field terminator). The directory entry has an invalid
    tag and the data area is garbage. This is enough for the batch reader to
    read the correct number of bytes but causes a parse error.
    """
    # Leader: 00050nam  2200025   4500  (50 bytes total, base address 25)
    leader = b"00050nam  2200025   4500"
    # Directory: one 12-byte entry with garbage, then field terminator
    directory = b"XXX000100000" + b"\x1e"
    # Data area: fill to reach 50 bytes total, end with record terminator
    data_needed = (
        50 - len(leader) - len(directory) - 1
    )  # -1 for record terminator
    data = b"\xff" * data_needed + b"\x1d"
    return leader + directory + data


def _build_two_record_stream(inject_bad_second: bool = False) -> bytes:
    """Build a stream with two records; optionally corrupt the second."""
    good = _build_valid_record_bytes()
    if inject_bad_second:
        bad = _build_malformed_record_bytes()
        return good + bad
    second = good  # just duplicate the valid record
    return good + second


# ============================================================================
# to_unicode tests
# ============================================================================


class TestToUnicode:
    """Test to_unicode kwarg behavior."""

    def test_to_unicode_true_no_warning(self):
        """to_unicode=True (default) should not emit a warning."""
        data = _build_valid_record_bytes()
        with warnings.catch_warnings(record=True) as w:
            warnings.simplefilter("always")
            mrrc.MARCReader(io.BytesIO(data), to_unicode=True)
            assert len(w) == 0

    def test_to_unicode_default_no_warning(self):
        """Default (no to_unicode arg) should not emit a warning."""
        data = _build_valid_record_bytes()
        with warnings.catch_warnings(record=True) as w:
            warnings.simplefilter("always")
            mrrc.MARCReader(io.BytesIO(data))
            assert len(w) == 0

    def test_to_unicode_false_warns(self):
        """to_unicode=False should emit a warning."""
        data = _build_valid_record_bytes()
        with warnings.catch_warnings(record=True) as w:
            warnings.simplefilter("always")
            mrrc.MARCReader(io.BytesIO(data), to_unicode=False)
            assert len(w) == 1
            assert "to_unicode=False has no effect" in str(w[0].message)

    def test_to_unicode_false_still_reads(self):
        """to_unicode=False should still read records normally."""
        data = _build_valid_record_bytes()
        with warnings.catch_warnings(record=True):
            warnings.simplefilter("always")
            reader = mrrc.MARCReader(io.BytesIO(data), to_unicode=False)
            records = list(reader)
            assert len(records) == 1
            assert records[0].get_fields("001")[0].data == "test001"


# ============================================================================
# permissive tests
# ============================================================================


class TestPermissive:
    """Test permissive kwarg behavior (pymarc compatibility)."""

    def test_permissive_false_raises_on_bad_record(self):
        """``permissive=False`` paired with ``recovery_mode="strict"``
        raises on malformed records. Strict mode is opt-in since the
        wrapper's default ``recovery_mode`` flipped to ``"permissive"``
        in 0.8.1 for pymarc-shape compatibility, so a test that wants
        raise-on-malformation must say so explicitly.
        """
        data = _build_two_record_stream(inject_bad_second=True)
        reader = mrrc.MARCReader(
            io.BytesIO(data), permissive=False, recovery_mode="strict"
        )
        # First record should be fine
        record = next(reader)
        assert record is not None
        # Second record is malformed — should raise
        with pytest.raises(mrrc.exceptions.MrrcException):
            next(reader)

    def test_permissive_true_yields_none_for_bad_record(self):
        """permissive=True should yield None for malformed records."""
        data = _build_two_record_stream(inject_bad_second=True)
        reader = mrrc.MARCReader(io.BytesIO(data), permissive=True)
        records = list(reader)
        # Should get the good record and None for the bad one
        assert any(r is not None for r in records), (
            "Should have at least one valid record"
        )
        assert any(r is None for r in records), (
            "Should have None for malformed record"
        )

    def test_permissive_true_valid_records_normal(self):
        """permissive=True should return valid records normally."""
        data = _build_two_record_stream(inject_bad_second=False)
        reader = mrrc.MARCReader(io.BytesIO(data), permissive=True)
        records = list(reader)
        assert len(records) == 2
        assert all(r is not None for r in records)

    def test_permissive_pymarc_pattern(self):
        """The standard pymarc permissive pattern should work."""
        data = _build_two_record_stream(inject_bad_second=True)
        reader = mrrc.MARCReader(io.BytesIO(data), permissive=True)
        valid_count = 0
        error_count = 0
        for record in reader:
            if record is None:
                error_count += 1
                continue
            valid_count += 1
        assert valid_count >= 1
        assert error_count >= 1


# ============================================================================
# recovery_mode tests
# ============================================================================


class TestRecoveryMode:
    """Test recovery_mode kwarg behavior."""

    def test_recovery_mode_default_strict(self):
        """Default recovery_mode should be strict."""
        data = _build_valid_record_bytes()
        reader = mrrc.MARCReader(io.BytesIO(data))
        records = list(reader)
        assert len(records) == 1

    def test_recovery_mode_lenient(self):
        """recovery_mode='lenient' should be accepted."""
        data = _build_valid_record_bytes()
        reader = mrrc.MARCReader(io.BytesIO(data), recovery_mode="lenient")
        records = list(reader)
        assert len(records) == 1

    def test_recovery_mode_permissive(self):
        """recovery_mode='permissive' should be accepted."""
        data = _build_valid_record_bytes()
        reader = mrrc.MARCReader(io.BytesIO(data), recovery_mode="permissive")
        records = list(reader)
        assert len(records) == 1

    def test_recovery_mode_invalid_raises(self):
        """Invalid recovery_mode should raise ValueError."""
        data = _build_valid_record_bytes()
        with pytest.raises(ValueError, match="Invalid recovery_mode"):
            mrrc.MARCReader(io.BytesIO(data), recovery_mode="invalid")


# ============================================================================
# Conflict validation tests
# ============================================================================


class TestConflictValidation:
    """Test that conflicting options are rejected."""

    def test_permissive_with_lenient_raises(self):
        """permissive=True + recovery_mode='lenient' should raise ValueError."""
        data = _build_valid_record_bytes()
        with pytest.raises(ValueError, match="Cannot combine"):
            mrrc.MARCReader(
                io.BytesIO(data), permissive=True, recovery_mode="lenient"
            )

    def test_permissive_with_permissive_recovery_raises(self):
        """permissive=True + recovery_mode='permissive' should raise ValueError."""
        data = _build_valid_record_bytes()
        with pytest.raises(ValueError, match="Cannot combine"):
            mrrc.MARCReader(
                io.BytesIO(data), permissive=True, recovery_mode="permissive"
            )

    def test_permissive_with_strict_ok(self):
        """permissive=True + recovery_mode='strict' (default) should be fine."""
        data = _build_valid_record_bytes()
        reader = mrrc.MARCReader(
            io.BytesIO(data), permissive=True, recovery_mode="strict"
        )
        records = list(reader)
        assert len(records) == 1


# ============================================================================
# pymarc's positional order
# ============================================================================


def _record_245(value: bytes, coding: bytes = b" ") -> bytes:
    """One-field ISO 2709 record whose leader position 09 is ``coding``."""
    field = b"10\x1fa" + value + b"\x1e"
    directory = b"245" + b"%04d%05d" % (len(field), 0) + b"\x1e"
    base = 24 + len(directory)
    leader = b"%05dnam %s22%05d   4500" % (
        base + len(field) + 1,
        coding,
        base,
    )
    return leader + directory + field + b"\x1d"


def _titles(reader) -> list:
    return [None if r is None else r["245"]["a"] for r in reader]


class TestPymarcPositionalOrder:
    """pymarc's parameters bind positionally in pymarc's order:
    (marc_target, to_unicode, force_utf8, hide_utf8_warnings,
    utf8_handling, file_encoding, permissive)."""

    def test_to_unicode_is_second(self):
        data = _build_valid_record_bytes()
        with pytest.warns(UserWarning, match="to_unicode=False"):
            mrrc.MARCReader(data, False)

    def test_force_utf8_is_third(self):
        data = _record_245("Café".encode())
        assert _titles(mrrc.MARCReader(data, True, True)) == ["Café"]

    @pytest.mark.parametrize("hide", [False, True])
    def test_hide_utf8_warnings_is_fourth_and_has_no_effect(self, hide, capfd):
        """An unmappable MARC-8 byte decodes to U+FFFD with nothing
        written to stderr, whatever hide_utf8_warnings says."""
        data = _record_245(b"x\xafy")
        reader = mrrc.MARCReader(data, True, False, hide)
        assert _titles(reader) == ["x�y"]
        assert capfd.readouterr().err == ""

    def test_utf8_handling_is_fifth(self):
        data = _record_245(b"Caf\xffe", coding=b"a")
        reader = mrrc.MARCReader(data, True, False, False, "replace")
        assert _titles(reader) == ["Caf�e"]

    def test_file_encoding_is_sixth(self):
        data = _record_245(b"Caf\xe2e")
        reader = mrrc.MARCReader(
            data, True, False, False, "strict", "iso8859-1"
        )
        assert _titles(reader) == ["Café"]

    @pytest.mark.parametrize(
        "encoding", ["cp1251", "utf-8", "latin-1", "iso-8859-1"]
    )
    def test_file_encoding_other_than_pymarc_default_raises(self, encoding):
        data = _record_245(b"Title")
        with pytest.raises(ValueError, match="Unsupported file_encoding"):
            mrrc.MARCReader(data, True, False, False, "strict", encoding)

    def test_permissive_is_seventh(self):
        data = _build_two_record_stream(inject_bad_second=True)
        reader = mrrc.MARCReader(
            data, True, False, False, "strict", "iso8859-1", True
        )
        assert _titles(reader) == ["Test title", None]

    def test_mrrc_options_are_keyword_only(self):
        data = _build_valid_record_bytes()
        with pytest.raises(TypeError, match="positional"):
            mrrc.MARCReader(
                data, True, False, False, "strict", "iso8859-1", True, "strict"
            )
        reader = mrrc.MARCReader(
            data,
            recovery_mode="strict",
            validation_level="strict_marc",
            max_errors=5,
            character_coding="leader",
        )
        assert len(list(reader)) == 1
