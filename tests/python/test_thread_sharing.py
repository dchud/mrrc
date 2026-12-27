"""Records shared between threads.

Each test starts its threads together at a barrier and repeats the race
many times, so on a free-threaded build the threads overlap. On a build
with the GIL they overlap less, and the tests still check the results.
"""

import io
import threading

import pytest

import mrrc

THREADS = 4
TRIALS = 200


def run_together(fn, *args, threads=THREADS):
    """Call ``fn(i, *args)`` on ``threads`` threads started together.

    Returns one ``("ok", result)`` or ``("raised", exception)`` per thread.
    Catches BaseException, so a Rust panic (``PanicException``) is
    reported too.
    """
    barrier = threading.Barrier(threads)
    results = [None] * threads

    def work(i):
        barrier.wait()
        try:
            results[i] = ("ok", fn(i, *args))
        except BaseException as error:
            results[i] = ("raised", error)

    workers = [
        threading.Thread(target=work, args=(i,)) for i in range(threads)
    ]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    return results


def make_record(subjects=30):
    record = mrrc.Record()
    record.add_field(mrrc.Field("001", data="id1"))
    for i in range(subjects):
        record.add_field(
            mrrc.Field(
                "650",
                " ",
                "0",
                subfields=[mrrc.Subfield("a", f"subject {i}")],
            )
        )
    return record


def with_record_type(data, record_type):
    """``data`` with leader position 06 (type of record) replaced."""
    return data[:6] + record_type + data[7:]


def read_leader(i, record):
    return record.leader


def read_subfield_a(i, field):
    return field["a"]


def test_threads_reading_a_new_record_leader_get_one_leader():
    data = make_record().as_marc()
    for _ in range(TRIALS):
        record = next(mrrc.MARCReader(data))
        results = run_together(read_leader, record)
        leaders = [value for kind, value in results if kind == "ok"]
        assert len(leaders) == THREADS, results
        assert all(leader is record.leader for leader in leaders)


@pytest.mark.parametrize(
    ("reader", "record_type"),
    [
        (mrrc.AuthorityMARCReader, b"z"),
        (mrrc.HoldingsMARCReader, b"y"),
    ],
    ids=["authority", "holdings"],
)
def test_threads_reading_an_authority_or_holdings_leader_get_one_leader(
    reader, record_type
):
    data = with_record_type(make_record().as_marc(), record_type)
    for _ in range(TRIALS):
        record = next(reader(io.BytesIO(data)))
        results = run_together(read_leader, record)
        leaders = [value for kind, value in results if kind == "ok"]
        assert len(leaders) == THREADS, results
        assert all(leader is record.leader for leader in leaders)


def test_threads_reading_a_moved_field_handle_get_its_field():
    """A handle whose field moved (an earlier field was removed before the
    record was shared) follows its field once, whichever thread reads it
    first."""
    for _ in range(TRIALS):
        record = make_record()
        handle = record.get_fields("650")[20]
        record.remove_field(record.get_fields("650")[3])
        results = run_together(read_subfield_a, handle)
        assert results == [("ok", "subject 20")] * THREADS
        assert handle["a"] == "subject 20"


def assert_only_runtime_errors(results):
    """Each result succeeded or raised RuntimeError (not TypeError, not a
    Rust panic)."""
    for kind, value in results:
        if kind == "raised":
            assert type(value) is RuntimeError, repr(value)


def write_record(record):
    mrrc.MARCWriter(io.BytesIO()).write(record)


def change_or_read_record(i, record):
    """Thread 0 adds fields; the others write or convert the record."""
    if i == 0:
        for k in range(20):
            record.add_field(
                mrrc.Field("500", subfields=[mrrc.Subfield("a", str(k))])
            )
        return
    read = (write_record, mrrc.record_to_xml, mrrc.record_to_mods)[i % 3]
    for _ in range(20):
        read(record)


def test_reading_a_record_while_another_thread_changes_it_raises_runtime_error():
    """Writing or converting a record that another thread is changing
    succeeds or raises RuntimeError."""
    for _ in range(TRIALS // 4):
        record = make_record(100)
        assert_only_runtime_errors(run_together(change_or_read_record, record))


def change_or_read_leader(i, record, leader):
    """Thread 0 edits the leader; the others read it through the record."""
    for _ in range(50):
        if i == 0:
            leader.record_status = "c"
        elif i == 1:
            record.record_type()
        elif i == 2:
            str(record)
        else:
            write_record(record)


@pytest.mark.parametrize(
    ("reader", "record_type"),
    [
        (mrrc.AuthorityMARCReader, b"z"),
        (mrrc.HoldingsMARCReader, b"y"),
    ],
    ids=["authority", "holdings"],
)
def test_reading_a_leader_while_another_thread_changes_it_raises_runtime_error(
    reader, record_type
):
    data = with_record_type(make_record().as_marc(), record_type)
    for _ in range(TRIALS // 4):
        record = next(reader(io.BytesIO(data)))
        assert_only_runtime_errors(
            run_together(change_or_read_leader, record, record.leader)
        )
