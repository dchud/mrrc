"""Pickling and copying records, fields, and leaders.

A record pickles as its leader characters and its fields, in record
order, and unpickles exactly: the same leader, the same fields, and each
field the same kind, whatever its tag. ``copy.copy`` stays shallow.
"""

from __future__ import annotations

import copy
import pickle

import pytest

import mrrc

REALISTIC = "tests/data/fixtures/realistic.mrc"


def _content(record: mrrc.Record) -> tuple:
    """The leader and every field of ``record``, with each field's kind."""
    return (
        str(record.leader),
        tuple(
            (f.tag, "control", f.data)
            if f.is_control_field()
            else (f.tag, f.indicators, tuple(f.subfields()))
            for f in record.get_fields()
        ),
    )


def _unusual_record() -> mrrc.Record:
    """A record whose leader keeps characters the constructor would
    rewrite, with a control field whose tag is not below 010 and a data
    field whose tag is."""
    record = mrrc.Record()
    record.leader[10:12] = "33"
    record.leader[20:24] = "1234"
    record.add_field(mrrc.Field("001", data="ocm1"))
    record.add_field(mrrc.ControlField("FMT", "BK"))
    record.add_field(
        mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "T")])
    )
    record.add_field(
        mrrc.Field("500", subfields=[mrrc.Subfield("a", "Caf\u00e9")])
    )
    record.add_field(mrrc.Field("650", " ", "0"))
    record["500"].tag = "009"
    return record


@pytest.mark.parametrize("protocol", range(pickle.HIGHEST_PROTOCOL + 1))
def test_record_pickles_exactly(protocol: int) -> None:
    record = _unusual_record()
    restored = pickle.loads(pickle.dumps(record, protocol=protocol))
    assert type(restored) is mrrc.Record
    assert _content(restored) == _content(record)
    assert str(restored.leader)[10:12] == "33"
    assert restored["FMT"].is_control_field()
    assert not restored["009"].is_control_field()
    assert restored.as_json() == record.as_json()


def test_every_realistic_record_pickles_exactly() -> None:
    for record in mrrc.MARCReader(REALISTIC):
        restored = pickle.loads(pickle.dumps(record))
        assert _content(restored) == _content(record)
        assert restored.as_marc() == record.as_marc()


def test_record_deepcopy_is_exact_and_independent() -> None:
    record = _unusual_record()
    leader = str(record.leader)
    duplicate = copy.deepcopy(record)
    assert _content(duplicate) == _content(record)
    duplicate["245"]["a"] = "Changed"
    duplicate.leader.record_status = "d"
    assert record["245"]["a"] == "T"
    assert str(record.leader) == leader


def test_unpickled_record_takes_edits() -> None:
    restored = pickle.loads(pickle.dumps(_unusual_record()))
    restored.leader.record_status = "c"
    restored["245"]["a"] = "New"
    restored.add_field(mrrc.Field("700", subfields=[mrrc.Subfield("a", "B")]))
    assert restored.as_dict()["leader"][5] == "c"
    assert restored["245"]["a"] == "New"
    assert restored["700"]["a"] == "B"


def test_record_copy_stays_shallow() -> None:
    record = _unusual_record()
    shallow = copy.copy(record)
    shallow["245"]["a"] = "Shared"
    assert record["245"]["a"] == "Shared"


def _first_realistic_record() -> mrrc.Record:
    with open(REALISTIC, "rb") as handle:
        return next(iter(mrrc.MARCReader(handle)))


def test_leader_copy_is_independent() -> None:
    """A copy of a record's leader is detached, as a copy of pymarc's
    leader is."""
    record = _unusual_record()
    before = record.as_json()
    status = record.leader.record_status
    leader = copy.copy(record.leader)
    leader.record_status = "d"
    assert record.leader.record_status == status
    assert record.as_json() == before


def test_record_copy_takes_over_the_leader_of_a_freed_original() -> None:
    record = _first_realistic_record()
    assert record.leader.record_status != "d"
    shallow = copy.copy(record)
    del record
    shallow.leader.record_status = "d"
    assert shallow.as_marc()[5:6] == b"d"


def test_record_copy_shares_one_leader() -> None:
    """Edits through either record's leader reach the shared fields and
    both leaders, though the leader was not built before the copy."""
    record = _first_realistic_record()
    shallow = copy.copy(record)
    shallow.leader.record_status = "d"
    record.leader.type_of_record = "c"
    assert str(shallow.leader)[5:7] == "dc"
    assert str(record.leader)[5:7] == "dc"
    assert shallow.as_marc()[5:7] == b"dc"


class _TaggedRecord(mrrc.Record):
    pass


def test_record_subclass_keeps_its_attributes() -> None:
    record = _TaggedRecord()
    record.add_field(mrrc.Field("001", data="ocm1"))
    record.batch = {"source": "vendor"}
    for restored in (
        pickle.loads(pickle.dumps(record)),
        copy.deepcopy(record),
    ):
        assert type(restored) is _TaggedRecord
        assert restored.batch == {"source": "vendor"}
        assert restored["001"].data == "ocm1"
    deep = copy.deepcopy(record)
    deep.batch["source"] = "local"
    assert record.batch["source"] == "vendor"


@pytest.mark.parametrize(
    "field",
    [
        mrrc.Field("245", "1", "0", subfields=[mrrc.Subfield("a", "T")]),
        mrrc.Field("650", indicators=(" ", "0")),
        mrrc.Field("001", data="ocm1"),
        mrrc.Field("001"),
        mrrc.ControlField("FMT", "BK"),
    ],
    ids=["data", "no-subfields", "control", "control-no-data", "FMT"],
)
def test_detached_field_pickles_and_deepcopies(field: mrrc.Field) -> None:
    for duplicate in (pickle.loads(pickle.dumps(field)), copy.deepcopy(field)):
        assert type(duplicate) is type(field)
        assert duplicate.tag == field.tag
        assert duplicate.is_control_field() == field.is_control_field()
        assert duplicate.data == field.data
        assert duplicate == field
        assert str(duplicate) == str(field)


def test_field_from_a_record_unpickles_detached() -> None:
    record = _unusual_record()
    handle = record["245"]
    restored = pickle.loads(pickle.dumps(handle))
    assert restored == handle
    restored["a"] = "Detached"
    assert record["245"]["a"] == "T"


def test_field_copy_keeps_a_handle_live() -> None:
    record = _unusual_record()
    shallow = copy.copy(record["245"])
    shallow["a"] = "Through"
    assert record["245"]["a"] == "Through"


def test_leader_pickles_detached() -> None:
    record = _unusual_record()
    leader = str(record.leader)
    restored = pickle.loads(pickle.dumps(record.leader))
    assert str(restored) == leader
    restored.record_status = "d"
    assert str(record.leader) == leader


def test_extension_classes_name_their_module() -> None:
    """The extension's classes report ``mrrc._mrrc`` as their module, so
    errors and pickling name them."""
    for name in (
        "Record",
        "Field",
        "Leader",
        "Subfield",
        "AuthorityRecord",
        "HoldingsRecord",
        "MARCReader",
        "MARCWriter",
        "FieldQuery",
    ):
        assert getattr(mrrc._mrrc, name).__module__ == "mrrc._mrrc", name


def test_authority_record_pickling_names_the_class() -> None:
    authority = next(
        iter(mrrc.AuthorityMARCReader("tests/data/simple_authority.mrc"))
    )
    with pytest.raises(TypeError, match=r"mrrc\._mrrc\.AuthorityRecord"):
        pickle.dumps(authority)
