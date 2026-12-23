"""Writers raise ``WriterError`` rather than write output their format
cannot represent."""

import io

import pytest

import mrrc


def record(value: str = "Title", ind1: str = "1") -> mrrc.Record:
    rec = mrrc.Record()
    rec.add_field(
        mrrc.Field(
            "245",
            indicators=[ind1, "0"],
            subfields=[mrrc.Subfield("a", value)],
        )
    )
    return rec


def write_iso2709(rec: mrrc.Record) -> None:
    mrrc.MARCWriter(io.BytesIO()).write(rec)


@pytest.mark.parametrize("byte", ["\x1d", "\x1e", "\x1f"])
@pytest.mark.parametrize("write", [write_iso2709, mrrc.Record.as_marc])
def test_iso2709_writers_refuse_structure_bytes_in_values(write, byte):
    with pytest.raises(mrrc.WriterError, match="245"):
        write(record(f"a{byte}b"))
    with pytest.raises(mrrc.WriterError, match="indicator"):
        write(record(ind1=byte))


LEADER_WRITERS = {
    "as_marc": lambda rec: rec.as_marc(),
    "MARCWriter": write_iso2709,
    "as_json": lambda rec: rec.as_json(),
    "as_json(indent)": lambda rec: rec.as_json(indent=2),
    "as_dict": lambda rec: rec.as_dict(),
    "to_xml": lambda rec: rec.to_xml(),
    "record_to_xml": mrrc.record_to_xml,
}


@pytest.mark.parametrize(
    "write", LEADER_WRITERS.values(), ids=LEADER_WRITERS.keys()
)
def test_a_non_ascii_leader_never_reaches_the_writers(write):
    """Python's Leader refuses a character that isn't ASCII, so the
    writers' own refusal of such a leader is reached only from Rust."""
    rec = record()
    leader = str(rec.leader)
    with pytest.raises(mrrc.BadLeaderValue):
        rec.leader = leader[:7] + "é" + leader[8:]
    assert str(rec.leader) == leader
    write(rec)


XML_WRITERS = {
    "Record.to_xml": lambda rec: rec.to_xml(),
    "record_to_xml": mrrc.record_to_xml,
    "record_to_mods": mrrc.record_to_mods,
    "record_to_dublin_core_xml": mrrc.record_to_dublin_core_xml,
    "dublin_core_to_xml": lambda rec: mrrc.dublin_core_to_xml(
        rec.to_dublin_core()
    ),
}


@pytest.mark.parametrize("char", ["\x01", "\x0b", "\ufffe"])
@pytest.mark.parametrize("write", XML_WRITERS.values(), ids=XML_WRITERS.keys())
def test_xml_writers_refuse_characters_xml_does_not_allow(write, char):
    with pytest.raises(mrrc.WriterError, match=r"XML 1\.0"):
        write(record(f"Title {char} here"))


@pytest.mark.parametrize("write", XML_WRITERS.values(), ids=XML_WRITERS.keys())
def test_xml_writers_write_tabs_and_line_breaks(write):
    write(record("Title\twith\r\nbreaks"))


def test_marcxml_keeps_whitespace_through_a_round_trip():
    rec = record("Title\twith\r\nbreaks")
    back = mrrc.xml_to_record(rec.to_xml())
    assert back["245"]["a"] == "Title\twith\r\nbreaks"
