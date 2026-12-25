"""How the readers handle damaged input, on every backend.

Every backend (a path, ``bytes``, ``bytearray``, a file object) reads the
same records from the same bytes:

- A record whose leader length is not five digits, or is less than 24,
  raises ``RecordLengthInvalid``; the reader skips through the next record
  terminator and reads the record after it.
- Errors carry the record's 1-based index in the stream and byte offsets
  counted from the start of the stream, for errors found while cutting the
  stream into records and for errors found while parsing a record.
- Whitespace (space, tab, CR, LF) before a leader is skipped, so line
  endings between records, or after the last one, are not records.
- Fewer than 24 bytes left at the end of the input raise ``TruncatedRecord``.
- An error reading the source is raised in every mode and ends the stream.
"""

import io
import uuid
from pathlib import Path

import pytest

import mrrc

DATA = Path(__file__).parent.parent / "data"
FIXTURES = DATA / "error_fixtures"

GOOD = (DATA / "simple_book.mrc").read_bytes()
GOOD_AUTHORITY = (DATA / "simple_authority.mrc").read_bytes()
GOOD_HOLDINGS = (DATA / "simple_holdings.mrc").read_bytes()

BACKENDS = ["path", "bytes", "bytearray", "fileobj"]

# Reader settings: pymarc's permissive flag, and each recovery mode.
MODES = [
    {"permissive": True},
    {"recovery_mode": "strict"},
    {"recovery_mode": "lenient"},
    {"recovery_mode": "permissive"},
]
MODE_IDS = ["permissive=True", "strict", "lenient", "recovery-permissive"]


def fixture(name: str) -> bytes:
    return (FIXTURES / name).read_bytes()


@pytest.fixture
def make_source(tmp_path):
    """Return ``make(data, backend)``: a reader source holding ``data``."""

    def make(data: bytes, backend: str):
        if backend == "path":
            # A new name for each file: under pytest-run-parallel, the
            # threads running one test share its tmp_path.
            path = tmp_path / f"input-{uuid.uuid4().hex}.mrc"
            path.write_bytes(data)
            return str(path)
        if backend == "bytes":
            return bytes(data)
        if backend == "bytearray":
            return bytearray(data)
        return io.BytesIO(data)

    return make


class Swallowed:
    """A ``None`` that ``permissive=True`` yielded, with the exception the
    reader held in ``current_exception`` at that point."""

    def __init__(self, exc):
        self.exc = exc


def read_outcomes(reader, limit: int = 50) -> list:
    """Read to the end, catching errors: each item is a record, a
    ``Swallowed`` (``permissive=True``), or the exception a read raised."""
    outcomes: list = []
    while True:
        assert len(outcomes) < limit, "the reader did not reach the end"
        try:
            record = next(reader)
        except StopIteration:
            return outcomes
        except mrrc.MrrcException as exc:
            outcomes.append(exc)
            continue
        if record is None:
            outcomes.append(Swallowed(reader.current_exception))
        else:
            outcomes.append(record)


def error_of(outcome):
    """The error a bad record produced, however the reader reported it."""
    if isinstance(outcome, Swallowed):
        return outcome.exc
    if isinstance(outcome, Exception):
        return outcome
    assert outcome.errors, f"expected errors on {outcome!r}"
    return outcome.errors[0]


# ---------------------------------------------------------------------------
# A record whose length cannot be used
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
@pytest.mark.parametrize(
    "name",
    ["e001_record_length_non_digit.bin", "e001_record_length_below_24.bin"],
)
@pytest.mark.parametrize("bad_at", [0, 1, 2], ids=["start", "middle", "end"])
def test_unusable_record_length_is_skipped(
    make_source, backend, mode, name, bad_at
):
    records = [GOOD, GOOD, GOOD]
    records[bad_at] = fixture(name)
    reader = mrrc.MARCReader(make_source(b"".join(records), backend), **mode)
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 3
    for i, outcome in enumerate(outcomes):
        if i != bad_at:
            assert isinstance(outcome, mrrc.Record)
            assert outcome.title == "The Great Gatsby"
            continue
        if mode.get("permissive"):
            assert isinstance(outcome, Swallowed)
        err = error_of(outcome)
        assert isinstance(err, mrrc.RecordLengthInvalid)
        assert err.record_index == bad_at + 1
        assert err.byte_offset == bad_at * len(GOOD)


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
def test_unusable_record_length_without_terminator_ends_input(
    make_source, backend, mode
):
    bad = fixture("e001_record_length_non_digit.bin").replace(b"\x1d", b"")
    reader = mrrc.MARCReader(make_source(GOOD + bad, backend), **mode)
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 2
    assert isinstance(error_of(outcomes[1]), mrrc.RecordLengthInvalid)


@pytest.mark.parametrize("backend", BACKENDS)
def test_unusable_record_length_spanning_chunks(make_source, backend):
    # A bad record larger than the file-object backend's read chunk, so the
    # skip to its terminator crosses chunk boundaries.
    bad = b"X0150" + b"x" * (600 * 1024) + b"\x1d"
    reader = mrrc.MARCReader(
        make_source(GOOD + bad + GOOD, backend), permissive=True
    )
    outcomes = read_outcomes(reader)
    assert [type(o) for o in outcomes] == [mrrc.Record, Swallowed, mrrc.Record]


@pytest.mark.parametrize(
    "reader_cls,good",
    [
        (mrrc.AuthorityMARCReader, GOOD_AUTHORITY),
        (mrrc.HoldingsMARCReader, GOOD_HOLDINGS),
    ],
)
@pytest.mark.parametrize("backend", BACKENDS)
def test_unusable_record_length_authority_holdings(
    make_source, reader_cls, good, backend
):
    bad = b"X" + good[1:]
    reader = reader_cls(make_source(good + bad + good, backend))
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 3
    assert isinstance(outcomes[1], mrrc.RecordLengthInvalid)
    assert outcomes[1].record_index == 2
    assert outcomes[1].byte_offset == len(good)
    assert not isinstance(outcomes[2], Exception)


# ---------------------------------------------------------------------------
# Stream positions on errors found while parsing a record
# ---------------------------------------------------------------------------

PARSE_ERRORS = [
    (
        "e101_directory_non_digit_length.bin",
        "structural",
        mrrc.RecordDirectoryInvalid,
    ),
    ("e106_expected_subfield_delimiter.bin", "strict_marc", mrrc.InvalidField),
    ("e201_bad_indicator.bin", "strict_marc", mrrc.InvalidIndicator),
]


def assert_positioned(err, record_index: int, record_start: int):
    assert err.record_index == record_index
    assert err.record_byte_offset is not None
    assert err.byte_offset == record_start + err.record_byte_offset
    if err.bytes_near is not None:
        start = err.bytes_near_offset
        assert start <= err.byte_offset <= start + len(err.bytes_near)


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
@pytest.mark.parametrize("name,level,exc_type", PARSE_ERRORS)
def test_parse_errors_carry_stream_positions(
    make_source, backend, mode, name, level, exc_type
):
    bad = fixture(name)
    data = GOOD + bad + GOOD + bad
    reader = mrrc.MARCReader(
        make_source(data, backend), validation_level=level, **mode
    )
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 4
    first = error_of(outcomes[1])
    second = error_of(outcomes[3])
    assert isinstance(first, exc_type)
    assert_positioned(first, 2, len(GOOD))
    assert_positioned(second, 4, 2 * len(GOOD) + len(bad))
    assert second.record_byte_offset == first.record_byte_offset


@pytest.mark.parametrize("backend", BACKENDS)
def test_parse_and_read_errors_are_counted_alike(make_source, backend):
    # good, good, bad length, good, bad directory: the directory error is
    # the fifth record, after a record whose length could not be used.
    bad_length = fixture("e001_record_length_non_digit.bin")
    bad_directory = fixture("e101_directory_non_digit_length.bin")
    data = GOOD + GOOD + bad_length + GOOD + bad_directory
    reader = mrrc.MARCReader(
        make_source(data, backend), recovery_mode="strict"
    )
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 5
    assert outcomes[2].record_index == 3
    assert outcomes[2].byte_offset == 2 * len(GOOD)
    assert_positioned(outcomes[4], 5, 3 * len(GOOD) + len(bad_length))


@pytest.mark.parametrize(
    "reader_cls,good,bad",
    [
        (
            mrrc.AuthorityMARCReader,
            GOOD_AUTHORITY,
            GOOD_AUTHORITY[:27] + b"X" + GOOD_AUTHORITY[28:],
        ),
        (
            mrrc.HoldingsMARCReader,
            GOOD_HOLDINGS,
            GOOD_HOLDINGS[:27] + b"X" + GOOD_HOLDINGS[28:],
        ),
    ],
)
@pytest.mark.parametrize("backend", ["path", "bytes", "fileobj"])
@pytest.mark.parametrize("recovery_mode", ["strict", "lenient", "permissive"])
def test_authority_holdings_errors_carry_stream_positions(
    make_source, reader_cls, good, bad, backend, recovery_mode
):
    data = good + bad + good + bad
    reader = reader_cls(
        make_source(data, backend), recovery_mode=recovery_mode
    )
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 4
    errors = [error_of(outcomes[1]), error_of(outcomes[3])]
    assert_positioned(errors[0], 2, len(good))
    assert_positioned(errors[1], 4, 2 * len(good) + len(bad))


# ---------------------------------------------------------------------------
# Bytes left at the end of the input
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
@pytest.mark.parametrize("tail", [b"00150nam", b"\x00", b"x"])
def test_trailing_partial_leader_is_truncated_record(
    make_source, backend, mode, tail
):
    reader = mrrc.MARCReader(make_source(GOOD + tail, backend), **mode)
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 2
    if mode.get("permissive"):
        assert isinstance(outcomes[1], Swallowed)
    err = error_of(outcomes[1])
    assert isinstance(err, mrrc.TruncatedRecord)
    assert err.record_index == 2
    assert err.byte_offset == len(GOOD)
    assert err.expected_length == 24
    assert err.actual_length == len(tail)


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
@pytest.mark.parametrize("tail", [b"\n", b"\r\n", b" \n\n"])
def test_trailing_whitespace_is_end_of_input(make_source, backend, mode, tail):
    reader = mrrc.MARCReader(make_source(GOOD + tail, backend), **mode)
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 1
    assert isinstance(outcomes[0], mrrc.Record)


@pytest.mark.parametrize(
    "reader_cls,good",
    [
        (mrrc.AuthorityMARCReader, GOOD_AUTHORITY),
        (mrrc.HoldingsMARCReader, GOOD_HOLDINGS),
    ],
)
@pytest.mark.parametrize("backend", BACKENDS)
def test_trailing_bytes_authority_holdings(
    make_source, reader_cls, good, backend
):
    outcomes = read_outcomes(reader_cls(make_source(good + b"\n", backend)))
    assert len(outcomes) == 1
    outcomes = read_outcomes(
        reader_cls(make_source(good + b"00160nz", backend))
    )
    assert len(outcomes) == 2
    assert isinstance(outcomes[1], mrrc.TruncatedRecord)
    assert outcomes[1].record_index == 2


# ---------------------------------------------------------------------------
# Whitespace between records
# ---------------------------------------------------------------------------

GAPS = [b"\n", b"\r\n", b"   ", b"\t\r\n"]
GAP_IDS = ["LF", "CRLF", "spaces", "tab-CRLF"]


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
@pytest.mark.parametrize("gap", GAPS, ids=GAP_IDS)
def test_whitespace_between_records_is_skipped(
    make_source, backend, mode, gap
):
    data = gap + GOOD + gap + GOOD + gap
    reader = mrrc.MARCReader(make_source(data, backend), **mode)
    outcomes = read_outcomes(reader)
    assert [type(o) for o in outcomes] == [mrrc.Record, mrrc.Record]
    assert not any(o.errors for o in outcomes)


@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("gap", GAPS, ids=GAP_IDS)
def test_errors_after_whitespace_point_at_the_record(
    make_source, backend, gap
):
    bad = fixture("e101_directory_non_digit_length.bin")
    data = GOOD + gap + bad + gap + GOOD
    reader = mrrc.MARCReader(
        make_source(data, backend), recovery_mode="strict"
    )
    outcomes = read_outcomes(reader)
    assert len(outcomes) == 3
    assert_positioned(outcomes[1], 2, len(GOOD) + len(gap))
    assert isinstance(outcomes[2], mrrc.Record)


@pytest.mark.parametrize(
    "reader_cls,good",
    [
        (mrrc.AuthorityMARCReader, GOOD_AUTHORITY),
        (mrrc.HoldingsMARCReader, GOOD_HOLDINGS),
    ],
)
@pytest.mark.parametrize("backend", BACKENDS)
@pytest.mark.parametrize("gap", GAPS, ids=GAP_IDS)
def test_whitespace_between_records_authority_holdings(
    make_source, reader_cls, good, backend, gap
):
    data = gap + good + gap + good + gap
    outcomes = read_outcomes(reader_cls(make_source(data, backend)))
    assert len(outcomes) == 2
    assert not any(isinstance(o, Exception) for o in outcomes)


# ---------------------------------------------------------------------------
# Records that straddle file-object read chunks
# ---------------------------------------------------------------------------

# The file-object backend reads 256 KiB per read() call; a path is read in
# 64 KiB chunks. Both have a chunk boundary at this offset.
CHUNK_BOUNDARY = 256 * 1024


class SmallReads:
    """A file object whose ``read`` returns at most 7 bytes per call."""

    def __init__(self, data: bytes):
        self._data = io.BytesIO(data)

    def read(self, size: int = -1) -> bytes:
        return self._data.read(7 if size < 0 else min(size, 7))


@pytest.mark.parametrize("source_kind", ["path", "fileobj", "small-reads"])
@pytest.mark.parametrize("mode", MODES, ids=MODE_IDS)
def test_parse_error_across_a_chunk_boundary(make_source, source_kind, mode):
    # The bad record starts 20 bytes before the boundary; the byte its
    # error points at (27 bytes in) is after it.
    bad = fixture("e101_directory_non_digit_length.bin")
    count = (CHUNK_BOUNDARY - 20) // len(GOOD)
    pad = CHUNK_BOUNDARY - 20 - count * len(GOOD)
    data = GOOD * count + b" " * pad + bad + GOOD
    if source_kind == "small-reads":
        source = SmallReads(data)
    else:
        source = make_source(data, source_kind)
    reader = mrrc.MARCReader(source, **mode)
    outcomes = read_outcomes(reader, limit=count + 10)
    assert len(outcomes) == count + 2
    err = error_of(outcomes[count])
    assert isinstance(err, mrrc.RecordDirectoryInvalid)
    assert_positioned(err, count + 1, CHUNK_BOUNDARY - 20)
    assert err.byte_offset > CHUNK_BOUNDARY
    assert isinstance(outcomes[-1], mrrc.Record)


# ---------------------------------------------------------------------------
# Every error carries its position
# ---------------------------------------------------------------------------

DAMAGED = [path.read_bytes() for path in sorted(FIXTURES.glob("e*.bin"))] + [
    # A record length shorter than the record: the next record starts
    # inside this one, and its directory walk meets non-digits.
    b"00030" + GOOD[5:],
    b"99999" + GOOD[5:],
    b"X" + GOOD[1:-1],
]


def all_errors(outcomes) -> list:
    errors = []
    for outcome in outcomes:
        if isinstance(outcome, Swallowed):
            errors.append(outcome.exc)
        elif isinstance(outcome, Exception):
            errors.append(outcome)
        else:
            errors.extend(outcome.errors)
    return errors


@pytest.mark.parametrize("backend", BACKENDS)
def test_every_error_carries_its_position(make_source, backend):
    seen = 0
    for bad in DAMAGED:
        for data in (bad, GOOD + bad + GOOD, GOOD + b"\n" + bad):
            readers = [
                mrrc.MARCReader(
                    make_source(data, backend), validation_level=level, **mode
                )
                for mode in MODES
                for level in ("structural", "strict_marc")
            ] + [
                reader_cls(
                    make_source(data, backend), recovery_mode=recovery_mode
                )
                for reader_cls in (
                    mrrc.AuthorityMARCReader,
                    mrrc.HoldingsMARCReader,
                )
                for recovery_mode in ("strict", "lenient", "permissive")
            ]
            for reader in readers:
                for err in all_errors(read_outcomes(reader)):
                    assert err.record_index is not None, repr(err)
                    assert err.byte_offset is not None, repr(err)
                    seen += 1
    assert seen > 500


# ---------------------------------------------------------------------------
# The recovered-error cap
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("backend", BACKENDS)
def test_recovery_cap_error_points_at_the_record_that_tripped_it(
    make_source, backend
):
    # A record skipped for its length and a record that raised count as
    # records: the cap trips on the fourth.
    bad_length = fixture("e001_record_length_non_digit.bin")
    bad_base = fixture("e003_base_address_non_digit.bin")
    bad_directory = fixture("e101_directory_non_digit_length.bin")
    data = bad_length + bad_base + bad_directory + bad_directory + GOOD
    reader = mrrc.MARCReader(
        make_source(data, backend), recovery_mode="lenient", max_errors=1
    )
    outcomes = read_outcomes(reader)
    assert [type(o) for o in outcomes] == [
        mrrc.RecordLengthInvalid,
        mrrc.BaseAddressInvalid,
        mrrc.Record,
        mrrc.FatalReaderError,
    ]
    fatal = outcomes[3]
    assert fatal.record_index == 4
    assert fatal.byte_offset == len(bad_length) + len(bad_base) + len(
        bad_directory
    )


# ---------------------------------------------------------------------------
# A source that cannot be read
# ---------------------------------------------------------------------------

READERS = [
    (mrrc.MARCReader, GOOD),
    (mrrc.AuthorityMARCReader, GOOD_AUTHORITY),
    (mrrc.HoldingsMARCReader, GOOD_HOLDINGS),
]
READER_IDS = ["MARCReader", "AuthorityMARCReader", "HoldingsMARCReader"]

# Each reader with each recovery mode, and MARCReader with pymarc's
# permissive flag.
READ_FAILURE_CASES = [
    pytest.param(
        reader_cls, good, {"recovery_mode": mode}, id=f"{name}-{mode}"
    )
    for (reader_cls, good), name in zip(READERS, READER_IDS, strict=True)
    for mode in ("strict", "lenient", "permissive")
] + [
    pytest.param(
        mrrc.MARCReader, GOOD, {"permissive": True}, id="MARCReader-pymarc"
    )
]


class FailingFile:
    """A file object whose ``read`` raises."""

    def read(self, size: int = -1) -> bytes:
        raise OSError("synthetic read failure")


class FailAfter:
    """A file object that returns ``data``, then raises on every read."""

    def __init__(self, data: bytes):
        self._data = io.BytesIO(data)

    def read(self, size: int = -1) -> bytes:
        chunk = self._data.read(size)
        if not chunk:
            raise OSError("synthetic read failure")
        return chunk


class CustomReadError(Exception):
    """An exception class only a test file object raises."""


class RaisingFile:
    """A file object that returns ``data`` in reads of at most ``chunk``
    bytes, then calls ``fail()`` and raises what it returns once
    ``fail_at`` bytes have been read."""

    def __init__(self, data: bytes, fail, fail_at=None, chunk=1 << 20):
        self._data = io.BytesIO(data)
        self._fail = fail
        self._fail_at = len(data) if fail_at is None else fail_at
        self._chunk = chunk
        self.raised = None

    def read(self, size: int = -1) -> bytes:
        left = self._fail_at - self._data.tell()
        if left <= 0:
            self.raised = self._fail()
            raise self.raised
        if size is None or size < 0:
            size = left
        return self._data.read(min(size, left, self._chunk))


def custom_error_with_cause():
    try:
        raise LookupError("root cause")
    except LookupError as root:
        try:
            raise CustomReadError("synthetic", 42) from root
        except CustomReadError as exc:
            return exc


READ_EXCEPTIONS = [
    pytest.param(KeyboardInterrupt, id="KeyboardInterrupt"),
    pytest.param(
        lambda: ValueError("I/O operation on closed file."), id="ValueError"
    ),
    pytest.param(custom_error_with_cause, id="custom"),
]


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
@pytest.mark.parametrize("fail", READ_EXCEPTIONS)
def test_read_exception_propagates_unchanged(reader_cls, good, mode, fail):
    source = RaisingFile(good + good, fail)
    reader = reader_cls(source, **mode)
    assert next(reader) is not None
    assert next(reader) is not None
    with pytest.raises(BaseException) as info:
        next(reader)
    # The exception object read() raised, with its own args, cause, and
    # traceback, which reaches into read().
    exc = info.value
    assert exc is source.raised
    names = []
    tb = exc.__traceback__
    while tb is not None:
        names.append(tb.tb_frame.f_code.co_name)
        tb = tb.tb_next
    assert "read" in names
    if isinstance(exc, CustomReadError):
        assert exc.args == ("synthetic", 42)
        assert isinstance(exc.__cause__, LookupError)
        assert exc.__cause__.args == ("root cause",)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
def test_closed_file_raises_value_error(reader_cls, good, mode, tmp_path):
    path = tmp_path / "input.mrc"
    path.write_bytes(good)
    with open(path, "rb") as f:
        reader = reader_cls(f, **mode)
    with pytest.raises(ValueError, match="closed file"):
        next(reader)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
@pytest.mark.parametrize("chunk", [7, 4096, 1 << 20])
@pytest.mark.parametrize(
    "fail",
    [
        pytest.param(lambda: OSError("synthetic read failure"), id="OSError"),
        pytest.param(lambda: CustomReadError("synthetic"), id="custom"),
    ],
)
def test_read_exception_in_the_middle_of_a_skip(
    reader_cls, good, mode, chunk, fail
):
    # The second record's length cannot be used, so the reader skips toward
    # its terminator, 20 000 bytes on; the read fails 5 000 bytes before
    # it. The record's error comes first, then the read's exception, then
    # the end of the stream.
    bad = b"X" + good[1:-1] + b"y" * 20000 + b"\x1d"
    data = good + bad + good
    source = RaisingFile(
        data, fail, fail_at=len(good) + len(bad) - 5000, chunk=chunk
    )
    reader = reader_cls(source, **mode)
    assert next(reader) is not None
    if mode.get("permissive"):
        assert next(reader) is None
        err = reader.current_exception
    else:
        with pytest.raises(mrrc.RecordLengthInvalid) as info:
            next(reader)
        err = info.value
    assert isinstance(err, mrrc.RecordLengthInvalid)
    assert err.record_index == 2
    assert err.byte_offset == len(good)
    with pytest.raises(BaseException) as info:
        next(reader)
    assert info.value is source.raised
    with pytest.raises(StopIteration):
        next(reader)


class TextReader:
    """A file object whose ``read`` returns ``str``."""

    def read(self, size: int = -1) -> str:
        return "00150nam a2200073   4500"


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
def test_read_failure_ends_the_stream(reader_cls, good, mode):
    reader = reader_cls(FailingFile(), **mode)
    with pytest.raises(OSError, match="synthetic read failure"):
        next(reader)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
def test_read_failure_after_records_ends_the_stream(reader_cls, good, mode):
    reader = reader_cls(FailAfter(good + good), **mode)
    assert next(reader) is not None
    assert next(reader) is not None
    with pytest.raises(OSError, match="synthetic read failure"):
        next(reader)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
def test_read_failure_while_skipping_a_record_ends_the_stream(
    reader_cls, good, mode
):
    # The second record's length cannot be used and no record terminator
    # follows it: the skip meets the read failure. The record's error comes
    # first, then the read failure, then the end of the stream.
    bad = b"X" + good[1:-1]
    reader = reader_cls(FailAfter(good + bad), **mode)
    assert next(reader) is not None
    if mode.get("permissive"):
        assert next(reader) is None
        err = reader.current_exception
    else:
        with pytest.raises(mrrc.RecordLengthInvalid) as info:
            next(reader)
        err = info.value
    assert isinstance(err, mrrc.RecordLengthInvalid)
    assert err.record_index == 2
    with pytest.raises(OSError, match="synthetic read failure"):
        next(reader)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize("reader_cls,good", READERS, ids=READER_IDS)
def test_text_mode_source_raises_type_error(reader_cls, good, tmp_path):
    path = tmp_path / "input.mrc"
    path.write_bytes(good)
    with (
        open(path, encoding="latin-1") as text,
        pytest.raises(TypeError, match="binary mode"),
    ):
        reader_cls(text)
    with pytest.raises(TypeError, match="binary mode"):
        reader_cls(io.StringIO(good.decode("latin-1")))


@pytest.mark.parametrize("reader_cls,good,mode", READ_FAILURE_CASES)
def test_read_returning_str_raises_type_error(reader_cls, good, mode):
    reader = reader_cls(TextReader(), **mode)
    with pytest.raises(TypeError, match="binary mode"):
        next(reader)
    with pytest.raises(StopIteration):
        next(reader)


@pytest.mark.parametrize(
    "reader_cls",
    [mrrc.MARCReader, mrrc.AuthorityMARCReader, mrrc.HoldingsMARCReader],
)
def test_os_error_has_no_internal_cause(reader_cls):
    reader = reader_cls(FailingFile(), recovery_mode="strict")
    with pytest.raises(OSError) as info:
        next(reader)
    assert "synthetic read failure" in str(info.value)
    assert info.value.__cause__ is None
