"""Typed calls to mrrc's public API, checked by mypy and pyright.

Not a test module and never run: ``.cargo/check.sh`` and the CI type-check
job run both checkers on this file, so a stub that rejects an ordinary call
fails the build.
"""

from __future__ import annotations

import io

import mrrc


def format_functions_take_the_record_readers_return(path: str) -> None:
    for record in mrrc.MARCReader(path):
        if record is None:
            continue
        xml: bytes = mrrc.record_to_xml(record, namespace=True)
        mods: str = mrrc.record_to_mods(record)
        dublin_core: dict[str, list[str]] = mrrc.record_to_dublin_core(record)
        dublin_core_xml: str = mrrc.record_to_dublin_core_xml(record)
        print(xml, mods, dublin_core, dublin_core_xml)


def format_functions_take_a_constructed_record() -> None:
    record = mrrc.Record(fields=[mrrc.Field("245", "1", "0")])
    mrrc.record_to_xml(record)
    mrrc.record_to_mods(record)
    mrrc.record_to_dublin_core(record)
    mrrc.record_to_dublin_core_xml(record)


def record_to_xml_takes_authority_and_holdings_records(path: str) -> None:
    for authority in mrrc.AuthorityMARCReader(path):
        mrrc.record_to_xml(authority)
    for holdings in mrrc.HoldingsMARCReader(path):
        mrrc.record_to_xml(holdings)


def field_indicators_take_any_pair() -> None:
    mrrc.Field("245", indicators=["1", "0"])
    mrrc.Field("245", indicators=("1", "0"))
    mrrc.Field("245", indicators=mrrc.Indicators("1", "0"))
    field = mrrc.Field("650", indicators=mrrc.Indicators(" ", "0"))
    mrrc.Field("650", indicators=field.indicators)


def readers_and_writers_close() -> None:
    buffer = io.BytesIO()
    with mrrc.MARCWriter(buffer) as writer:
        writer.write(mrrc.Record())
    writer.close(close_fh=False)
    reader = mrrc.MARCReader(b"")
    reader.close()
    with mrrc.MARCReader(b"") as context_reader:
        for _ in context_reader:
            pass


def fields_take_a_new_tag() -> None:
    field = mrrc.Field("245")
    field.tag = "246"
    record = mrrc.Record(fields=[field])
    record["246"].tag = "247"
    has_a: bool = "a" in record["247"]
    print(has_a)


def records_pickle() -> None:
    import pickle

    record = mrrc.Record()
    restored: mrrc.Record = pickle.loads(pickle.dumps(record))
    print(restored.leader)
