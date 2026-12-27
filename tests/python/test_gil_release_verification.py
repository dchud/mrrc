"""
Deterministic verification that the GIL is actually released during iteration.

Uses sys.setswitchinterval(100.0) to suppress CPython's automatic GIL switching,
then proves a background counter thread makes progress during iteration. The counter
can ONLY advance if the main thread explicitly releases the GIL via py.detach().

If py.detach() were removed, automatic switching is disabled (100s interval),
so the counter stays at 0 and the test fails.

See: src-python/src/readers.rs lines 232-249 for the py.detach() call.
"""

import io
import os
import subprocess
import sys
import sysconfig
import threading
import time

import pytest

from mrrc import MARCReader


@pytest.fixture
def suppress_auto_switching():
    """Disable CPython automatic GIL switching for the duration of the test."""
    original = sys.getswitchinterval()
    sys.setswitchinterval(100.0)
    yield
    sys.setswitchinterval(original)


@pytest.fixture
def mrc_file(fixture_1k, tmp_path):
    """Write fixture to a temp .mrc file for RustFile backend."""
    path = tmp_path / "gil_test.mrc"
    path.write_bytes(fixture_1k)
    return path


def _run_with_counter_thread(iterate_fn):
    """Run iterate_fn on main thread while a background thread increments a counter.

    Returns (counter_value, record_count). The counter can only advance if the
    main thread releases the GIL during iteration.
    """
    counter = [0]
    stop = threading.Event()

    def count_loop():
        while not stop.is_set():
            counter[0] += 1
            # Yield GIL cooperatively so the main thread can re-acquire it
            # after py.detach() returns. Without this, setswitchinterval(100.0)
            # would let the counter hold the GIL for 100s, starving the main thread.
            time.sleep(0)

    t = threading.Thread(target=count_loop, daemon=True)
    t.start()
    record_count = iterate_fn()
    stop.set()
    t.join(timeout=2.0)
    return counter[0], record_count


# Checked after the mrrc import, which can turn the GIL on.
_GIL_ENABLED = getattr(sys, "_is_gil_enabled", lambda: True)()


@pytest.mark.skipif(
    not _GIL_ENABLED,
    reason="with the GIL disabled the counter thread runs whether or not "
    "the reader releases the GIL, so its progress shows nothing",
)
@pytest.mark.thread_unsafe(
    reason="the fixture changes the process-wide switch interval"
)
class TestGILReleaseVerification:
    """Verify that py.detach() actually releases the GIL during record parsing."""

    def test_rustfile_releases_gil(self, suppress_auto_switching, mrc_file):
        reader = MARCReader(str(mrc_file))
        assert reader.backend_type == "rust_file"

        def iterate():
            count = 0
            for _ in reader:
                count += 1
            return count

        counter, record_count = _run_with_counter_thread(iterate)
        assert record_count == 1000
        assert counter > 0, "Counter thread never ran — GIL was not released"

    def test_cursor_releases_gil(self, suppress_auto_switching, fixture_1k):
        reader = MARCReader(fixture_1k)
        assert reader.backend_type == "cursor"

        def iterate():
            count = 0
            for _ in reader:
                count += 1
            return count

        counter, record_count = _run_with_counter_thread(iterate)
        assert record_count == 1000
        assert counter > 0, "Counter thread never ran — GIL was not released"

    def test_python_file_releases_gil(
        self, suppress_auto_switching, fixture_1k
    ):
        reader = MARCReader(io.BytesIO(fixture_1k))
        assert reader.backend_type == "python_file"

        def iterate():
            count = 0
            for _ in reader:
                count += 1
            return count

        counter, record_count = _run_with_counter_thread(iterate)
        assert record_count == 1000
        assert counter > 0, "Counter thread never ran — GIL was not released"


@pytest.mark.skipif(
    not sysconfig.get_config_var("Py_GIL_DISABLED"),
    reason="needs a free-threaded interpreter",
)
def test_free_threaded_import_enables_gil():
    """The module declares it needs the GIL, so importing it on a
    free-threaded interpreter turns the GIL on."""
    env = {k: v for k, v in os.environ.items() if k != "PYTHON_GIL"}
    result = subprocess.run(
        [
            sys.executable,
            # Keeps the working directory off sys.path, so that run from a
            # checkout with mrrc installed from a wheel, the import finds
            # the wheel and not the source directory.
            "-P",
            "-W",
            "ignore::RuntimeWarning",
            "-c",
            "import sys; before = sys._is_gil_enabled(); import mrrc; "
            "print(before, sys._is_gil_enabled())",
        ],
        env=env,
        capture_output=True,
        text=True,
        check=True,
    )
    assert result.stdout.split() == ["False", "True"]
