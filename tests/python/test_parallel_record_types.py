"""Records and errors from ``ProducerConsumerPipeline`` and
``parse_batch_parallel``.

Both return ``mrrc.Record``, the same class ``MARCReader`` returns. The
pipeline cuts its input into records as ``MARCReader`` does and raises a
record's error, with the class and position ``MARCReader`` reports for it in
strict mode, when the consumer reaches that record, then goes on to the next
record.
"""

import time
import uuid
from pathlib import Path

import pytest

import mrrc
import mrrc.rayon_parser_pool

DATA = Path(__file__).parent.parent / "data"
GOOD = (DATA / "simple_book.mrc").read_bytes()
BAD_DIRECTORY = (
    DATA / "error_fixtures" / "e101_directory_non_digit_length.bin"
).read_bytes()
BAD_LENGTH = (
    DATA / "error_fixtures" / "e001_record_length_non_digit.bin"
).read_bytes()


@pytest.fixture
def marc_file(tmp_path):
    """Return ``write(data)``: the path of a file holding ``data``."""

    def write(data: bytes) -> str:
        # A new name for each file: under pytest-run-parallel, the threads
        # running one test share its tmp_path.
        path = tmp_path / f"input-{uuid.uuid4().hex}.mrc"
        path.write_bytes(data)
        return str(path)

    return write


def assert_wrapper_record(record):
    assert type(record) is mrrc.Record
    assert record.title == "The Great Gatsby"
    assert record["245"]["a"] == "The Great Gatsby"


def test_pipeline_iteration_yields_wrapper_records(marc_file):
    pipeline = mrrc.ProducerConsumerPipeline.from_file(marc_file(GOOD * 3))
    records = list(pipeline)
    assert len(records) == 3
    for record in records:
        assert_wrapper_record(record)


def test_pipeline_next_yields_wrapper_records(marc_file):
    pipeline = mrrc.ProducerConsumerPipeline.from_file(marc_file(GOOD * 2))
    assert_wrapper_record(pipeline.next())
    assert_wrapper_record(pipeline.next())
    assert pipeline.next() is None


def test_pipeline_try_next_yields_wrapper_records(marc_file):
    pipeline = mrrc.ProducerConsumerPipeline.from_file(marc_file(GOOD))
    deadline = time.monotonic() + 10
    record = None
    while record is None and time.monotonic() < deadline:
        record = pipeline.try_next()
        time.sleep(0.001)
    assert_wrapper_record(record)


@pytest.mark.parametrize(
    "parse",
    [mrrc.parse_batch_parallel, mrrc.rayon_parser_pool.parse_batch_parallel],
)
def test_parse_batch_parallel_yields_wrapper_records(parse):
    buffer = GOOD * 3
    boundaries = mrrc.RecordBoundaryScanner().scan(buffer)
    records = parse(boundaries, buffer)
    assert len(records) == 3
    for record in records:
        assert_wrapper_record(record)


@pytest.mark.parametrize(
    "parse",
    [
        mrrc.parse_batch_parallel_limited,
        mrrc.rayon_parser_pool.parse_batch_parallel_limited,
    ],
)
def test_parse_batch_parallel_limited_yields_wrapper_records(parse):
    buffer = GOOD * 3
    boundaries = mrrc.RecordBoundaryScanner().scan(buffer)
    records = parse(boundaries, buffer, 2)
    assert len(records) == 2
    for record in records:
        assert_wrapper_record(record)


@pytest.mark.parametrize("buffer_size", [7, 100, None])
def test_pipeline_raises_parse_errors_in_order(marc_file, buffer_size):
    path = marc_file(GOOD + BAD_DIRECTORY + GOOD + BAD_LENGTH + GOOD)
    pipeline = mrrc.ProducerConsumerPipeline.from_file(
        path, buffer_size=buffer_size
    )
    assert_wrapper_record(next(pipeline))
    with pytest.raises(mrrc.RecordDirectoryInvalid) as info:
        next(pipeline)
    assert info.value.record_index == 2
    assert info.value.byte_offset == len(GOOD) + info.value.record_byte_offset
    assert_wrapper_record(next(pipeline))
    with pytest.raises(mrrc.RecordLengthInvalid) as info:
        pipeline.next()
    assert info.value.record_index == 4
    assert info.value.byte_offset == 2 * len(GOOD) + len(BAD_DIRECTORY)
    assert_wrapper_record(pipeline.next())
    with pytest.raises(StopIteration):
        next(pipeline)


def outcome(read):
    """A record's title, or its error's class name and position."""
    try:
        record = read()
    except StopIteration:
        return None
    except mrrc.MrrcException as exc:
        return (type(exc).__name__, exc.record_index, exc.byte_offset)
    return None if record is None else record.title


def outcomes(read) -> list:
    result = []
    while (item := outcome(read)) is not None:
        result.append(item)
        assert len(result) < 20
    return result


NO_TERMINATOR = (
    DATA / "error_fixtures" / "e006_no_record_terminator.bin"
).read_bytes()
PIPELINE_CASES = {
    "no-terminator": GOOD + NO_TERMINATOR + GOOD,
    "short-length": GOOD + b"00030" + GOOD[5:] + GOOD,
    "long-length": b"%05d" % (len(GOOD) + 50) + GOOD[5:] + GOOD + GOOD,
    "bad-length": GOOD + BAD_LENGTH + GOOD,
    "newline-between": GOOD + b"\n" + GOOD,
    "crlf-between": GOOD + b"\r\n" + GOOD,
    "spaces-between": GOOD + b"   " + GOOD,
    "truncated-tail": GOOD + GOOD[:100],
}


@pytest.mark.parametrize("buffer_size", [7, None])
@pytest.mark.parametrize(
    "data", PIPELINE_CASES.values(), ids=PIPELINE_CASES.keys()
)
def test_pipeline_matches_marc_reader(marc_file, data, buffer_size):
    path = marc_file(data)
    reader = mrrc.MARCReader(path, recovery_mode="strict")
    expected = outcomes(lambda: next(reader))
    kwargs = {} if buffer_size is None else {"buffer_size": buffer_size}
    pipeline = mrrc.ProducerConsumerPipeline.from_file(path, **kwargs)
    assert outcomes(pipeline.next) == expected
    assert expected.count("The Great Gatsby") >= 1


@pytest.mark.parametrize(
    "data", PIPELINE_CASES.values(), ids=PIPELINE_CASES.keys()
)
def test_scanned_batch_matches_marc_reader(data):
    reader = mrrc.MARCReader(data, recovery_mode="strict")
    expected = outcomes(lambda: next(reader))
    boundaries = mrrc.RecordBoundaryScanner().scan(data)
    assert len(boundaries) == len(expected)
    errors = [item for item in expected if isinstance(item, tuple)]
    try:
        records = mrrc.parse_batch_parallel(boundaries, data)
    except mrrc.MrrcException as exc:
        assert errors, f"unexpected {exc!r}"
        assert (type(exc).__name__, exc.record_index, exc.byte_offset) == (
            errors[0]
        )
    else:
        assert not errors
        assert [record.title for record in records] == expected


def record_with_title(coding: bytes, title: bytes) -> bytes:
    """A record whose 245 $a is ``title``, with ``coding`` at leader
    position 09."""
    field = b"10\x1fa" + title + b"\x1e"
    directory = b"245%04d00000" % len(field)
    base = 24 + len(directory) + 1
    total = base + len(field) + 1
    leader = b"%05dnam %s22%05d   4500" % (total, coding, base)
    return leader + directory + b"\x1e" + field + b"\x1d"


ENCODING_CASES = [
    # UTF-8 bytes in a record whose leader says MARC-8.
    (record_with_title(b" ", "café".encode()), {}),
    (record_with_title(b" ", "café".encode()), {"character_coding": "utf-8"}),
    (record_with_title(b" ", "café".encode()), {"character_coding": "detect"}),
    # Invalid UTF-8 in a record whose leader says UTF-8.
    (record_with_title(b"a", b"caf\xff"), {"utf8_handling": "replace"}),
    (record_with_title(b"a", b"caf\xff"), {"utf8_handling": "ignore"}),
]


@pytest.mark.parametrize(("data", "options"), ENCODING_CASES)
def test_parallel_parsers_take_the_reader_encoding_settings(
    marc_file, data, options
):
    reader = mrrc.MARCReader(data, recovery_mode="strict", **options)
    expected = next(reader).title
    boundaries = mrrc.RecordBoundaryScanner().scan(data)
    for parse in (
        mrrc.parse_batch_parallel,
        mrrc.rayon_parser_pool.parse_batch_parallel,
    ):
        assert parse(boundaries, data, **options)[0].title == expected
    for parse in (
        mrrc.parse_batch_parallel_limited,
        mrrc.rayon_parser_pool.parse_batch_parallel_limited,
    ):
        assert parse(boundaries, data, 1, **options)[0].title == expected
    pipeline = mrrc.ProducerConsumerPipeline.from_file(
        marc_file(data), **options
    )
    assert next(pipeline).title == expected


def test_encoding_settings_change_the_result():
    data = record_with_title(b" ", "café".encode())
    boundaries = mrrc.RecordBoundaryScanner().scan(data)
    leader = mrrc.parse_batch_parallel(boundaries, data)[0].title
    utf8 = mrrc.parse_batch_parallel(
        boundaries, data, character_coding="utf-8"
    )[0].title
    assert utf8 == "café"
    assert leader != utf8


def test_parallel_parsers_reject_unknown_encoding_settings(marc_file):
    boundaries = mrrc.RecordBoundaryScanner().scan(GOOD)
    with pytest.raises(ValueError):
        mrrc.parse_batch_parallel(boundaries, GOOD, character_coding="latin-1")
    with pytest.raises(ValueError):
        mrrc.parse_batch_parallel(boundaries, GOOD, utf8_handling="loose")
    with pytest.raises(ValueError):
        mrrc.ProducerConsumerPipeline.from_file(
            marc_file(GOOD), character_coding="latin-1"
        )


def test_pipeline_accepts_a_path(marc_file):
    pipeline = mrrc.ProducerConsumerPipeline.from_file(
        Path(marc_file(GOOD * 2))
    )
    assert len(list(pipeline)) == 2


def test_pipeline_trailing_bytes(marc_file):
    assert (
        len(
            list(
                mrrc.ProducerConsumerPipeline.from_file(
                    marc_file(GOOD + b"\n")
                )
            )
        )
        == 1
    )
    pipeline = mrrc.ProducerConsumerPipeline.from_file(
        marc_file(GOOD + b"00150nam")
    )
    assert_wrapper_record(next(pipeline))
    with pytest.raises(mrrc.TruncatedRecord):
        next(pipeline)
    with pytest.raises(StopIteration):
        next(pipeline)


def test_pipeline_missing_file_raises_file_not_found(tmp_path):
    with pytest.raises(FileNotFoundError):
        mrrc.ProducerConsumerPipeline.from_file(str(tmp_path / "missing.mrc"))


def test_pipeline_rejects_zero_buffer_size(marc_file):
    with pytest.raises(ValueError):
        mrrc.ProducerConsumerPipeline.from_file(marc_file(GOOD), buffer_size=0)


def test_pipeline_cannot_be_constructed_directly():
    with pytest.raises(TypeError):
        mrrc.ProducerConsumerPipeline()
