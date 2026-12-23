"""MARC 21 per-tag indicator rules applied at validation_level="strict_marc".

Each case names a tag, an indicator pair the MARC 21 Format for
Bibliographic Data defines, and a pair it does not define.
"""

import io

import pytest

import mrrc

BIBLIOGRAPHIC_LEADER = "00000nam a2200000 i 4500"
AUTHORITY_LEADER = "00000nz  a2200000n  4500"
HOLDINGS_LEADER = "00000nx  a22000001  4500"


def _record_bytes(
    tag: str, ind1: str, ind2: str, leader: str = BIBLIOGRAPHIC_LEADER
) -> bytes:
    record = mrrc.Record(leader=mrrc.Leader(leader))
    record.add_field(mrrc.Field("001", data="ind-test"))
    record.add_field(
        mrrc.Field(
            tag,
            indicators=[ind1, ind2],
            subfields=[mrrc.Subfield("a", "value")],
        )
    )
    output = io.BytesIO()
    writer = mrrc.MARCWriter(output)
    writer.write_record(record)
    writer.close(close_fh=False)
    return output.getvalue()


def _read_strict_marc(data: bytes) -> list:
    reader = mrrc.MARCReader(
        data, recovery_mode="strict", validation_level="strict_marc"
    )
    return list(reader)


CASES = [
    ("024", ("7", " "), (" ", " ")),
    ("028", ("6", "2"), ("0", "4")),
    ("037", ("3", " "), ("1", " ")),
    ("110", ("0", " "), ("3", " ")),
    ("260", ("3", " "), (" ", "0")),
    ("264", (" ", "1"), (" ", " ")),
    ("264", ("3", "4"), (" ", "5")),
    ("300", (" ", " "), ("0", " ")),
    ("505", ("0", "0"), (" ", " ")),
    ("520", ("4", " "), ("5", " ")),
    ("588", ("0", " "), ("2", " ")),
    ("610", ("0", "0"), ("3", "0")),
    ("650", ("0", "0"), ("3", "0")),
    ("650", ("1", "7"), (" ", "8")),
    ("650", ("2", "2"), ("4", "0")),
    ("655", ("0", "7"), ("1", "7")),
    ("655", (" ", "0"), (" ", "8")),
    ("710", ("0", " "), ("3", " ")),
    ("800", ("1", " "), (" ", " ")),
    ("830", (" ", "0"), (" ", " ")),
    ("856", ("4", "1"), ("5", " ")),
]


@pytest.mark.parametrize(("tag", "valid", "invalid"), CASES)
def test_strict_marc_accepts_defined_indicators(tag, valid, invalid):
    records = _read_strict_marc(_record_bytes(tag, *valid))
    assert len(records) == 1
    field = records[0].get_fields(tag)[0]
    assert field.indicators == valid


@pytest.mark.parametrize(("tag", "valid", "invalid"), CASES)
def test_strict_marc_rejects_undefined_indicators(tag, valid, invalid):
    with pytest.raises(mrrc.InvalidIndicator) as excinfo:
        _read_strict_marc(_record_bytes(tag, *invalid))
    assert excinfo.value.field_tag == tag


@pytest.mark.parametrize("ind1", [" ", "0", "1", "2"])
def test_650_first_indicator_level_of_subject(ind1):
    """650 first indicator: blank, 0 (no level specified), 1 (primary),
    2 (secondary)."""
    records = _read_strict_marc(_record_bytes("650", ind1, "0"))
    assert records[0]["650"].indicator1 == ind1


def test_invalid_indicator_names_the_allowed_values():
    with pytest.raises(mrrc.InvalidIndicator) as excinfo:
        _read_strict_marc(_record_bytes("650", "3", "0"))
    assert excinfo.value.expected == "blank, '0', '1', or '2'"


# The per-tag rules are MARC 21 Bibliographic: the authority and holdings
# readers apply only the byte-level indicator check at strict_marc.

READERS = {
    AUTHORITY_LEADER: mrrc.AuthorityMARCReader,
    HOLDINGS_LEADER: mrrc.HoldingsMARCReader,
}


def _read_other_strict_marc(data: bytes, leader: str) -> list:
    reader = READERS[leader](
        data, recovery_mode="strict", validation_level="strict_marc"
    )
    return list(reader)


@pytest.mark.parametrize(
    ("leader", "tag", "indicators"),
    [
        # Authority 500 (See Also From Tracing - Personal Name), surname.
        (AUTHORITY_LEADER, "500", ("1", " ")),
        (AUTHORITY_LEADER, "650", (" ", "4")),
        # Holdings 852 (Location), other shelving scheme.
        (HOLDINGS_LEADER, "852", ("8", " ")),
        (HOLDINGS_LEADER, "500", ("1", " ")),
    ],
)
def test_authority_and_holdings_skip_bibliographic_rules(
    leader, tag, indicators
):
    data = _record_bytes(tag, *indicators, leader=leader)
    records = _read_other_strict_marc(data, leader)
    field = records[0].get_fields(tag)[0]
    assert (field.indicator1, field.indicator2) == indicators


@pytest.mark.parametrize("leader", [AUTHORITY_LEADER, HOLDINGS_LEADER])
def test_authority_and_holdings_keep_byte_check(leader):
    data = _record_bytes("500", ":", " ", leader=leader)
    with pytest.raises(mrrc.InvalidIndicator):
        _read_other_strict_marc(data, leader)


def test_bibliographic_500_first_indicator_rejected():
    with pytest.raises(mrrc.InvalidIndicator):
        _read_strict_marc(_record_bytes("500", "1", " "))


@pytest.mark.parametrize(
    ("ind1", "ind2", "position"), [("2", " ", 1), ("1", "0", 2)]
)
def test_invalid_indicator_error_numbers_indicators_from_one(
    ind1, ind2, position
):
    # 100: first indicator 0, 1, or 3; second indicator blank.
    data = _record_bytes("100", ind1, ind2)
    with pytest.raises(mrrc.InvalidIndicator) as excinfo:
        _read_strict_marc(data)
    error = excinfo.value
    assert error.indicator_position == position
    assert f"ind{position}" in str(error)
    assert f"indicator {position}:" in error.detailed()
