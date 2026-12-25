"""
MRRC: Fast MARC library written in Rust with Python bindings.

This module provides Python access to the Rust MARC library, enabling fast
reading, writing, and manipulation of MARC bibliographic records.

The Python wrapper aims for API compatibility with pymarc.
"""

import copy
import os
import weakref
from collections.abc import Iterator, Sequence
from typing import Any, ClassVar, Literal, NamedTuple, Optional, Union, cast

from . import _mrrc
from ._mrrc import (
    AuthorityMARCReader,
    AuthorityRecord,
    # Query DSL classes
    FieldQuery,
    HoldingsMARCReader,
    HoldingsRecord,
    RecordBoundaryScanner,
    Subfield,
    SubfieldPatternQuery,
    SubfieldValueQuery,
    TagRangeQuery,
    dublin_core_to_xml,
)
from ._mrrc import (
    Field as _Field,
)
from ._mrrc import (
    Leader as _Leader,
)
from ._mrrc import (
    MARCReader as _MARCReader,
)
from ._mrrc import (
    MARCWriter as _MARCWriter,
)
from ._mrrc import (
    ProducerConsumerPipeline as _ProducerConsumerPipeline,
)
from ._mrrc import (
    Record as _Record,
)
from ._mrrc import (
    json_to_record as _json_to_record,
)
from ._mrrc import (
    json_to_records as _json_to_records,
)
from ._mrrc import (
    mods_collection_to_records as _mods_collection_to_records,
)
from ._mrrc import (
    mods_to_record as _mods_to_record,
)
from ._mrrc import (
    parse_batch_parallel as _parse_batch_parallel,
)
from ._mrrc import (
    parse_batch_parallel_limited as _parse_batch_parallel_limited,
)
from ._mrrc import (
    record_to_dublin_core as _record_to_dublin_core,
)
from ._mrrc import (
    record_to_dublin_core_xml as _record_to_dublin_core_xml,
)
from ._mrrc import (
    record_to_mods as _record_to_mods,
)
from ._mrrc import (
    record_to_xml as _record_to_xml,
)
from ._mrrc import (
    xml_to_record as _xml_to_record,
)
from ._mrrc import (
    xml_to_records as _xml_to_records,
)

# Exception hierarchy — re-exported from mrrc.exceptions so the public API
# (`mrrc.InvalidIndicator`, `mrrc.RecordLeaderInvalid`, etc.) is unchanged.
# See mrrc/exceptions.py for the full hierarchy and per-class behavior.
from .exceptions import (
    BadLeaderValue,
    BadSubfieldCode,
    BadSubfieldCodeWarning,
    BaseAddressInvalid,
    BaseAddressNotFound,
    EncodingError,
    EndOfRecordNotFound,
    FatalReaderError,
    FieldNotFound,
    InvalidField,
    InvalidIndicator,
    JsonError,
    Marc8Error,
    MissingLinkedFields,
    MrrcException,
    RecordDirectoryInvalid,
    RecordLeaderInvalid,
    RecordLengthInvalid,
    TruncatedRecord,
    WriterError,
    XmlError,
)

__version__ = _mrrc.__version__
__author__ = "MRRC Contributors"


class StaleFieldError(MrrcException):
    """A field handle's field is no longer in its record.

    Fields obtained from a record, and fields added to one, are live
    handles: reads and writes go through to the record. A handle follows
    its field when other fields are added or removed; once its own field
    is removed, reading or writing through it raises this error. Re-fetch
    the field from the record (e.g., ``record[tag]`` or
    ``record.get_fields(tag)``) and retry.
    """


def _wrap_field(
    rust_field,
    parent: "Record | None" = None,
    index: int = 0,
    version: int | None = None,
) -> "Field":
    """Wrap a Rust _Field in a Python Field wrapper.

    With ``parent``, the wrapper is a live handle: ``index`` is the
    field's position in the parent record, and reads/writes go through
    to the parent record. ``version`` is the parent's current change
    counter; callers wrapping many fields read it once and pass it.
    """
    wrapper = Field.__new__(Field)
    wrapper._data = None
    wrapper._inner = rust_field
    wrapper._parent = parent
    if version is None:
        version = parent._inner.version if parent is not None else 0
    wrapper._pos = (index, version)
    return wrapper


def _wrap_control_field(
    parent: "Record", tag: str, index: int, value: str
) -> "Field":
    """Create a live control-field handle bound to ``parent``.

    ``index`` is the field's position in the parent record.
    """
    wrapper = Field.__new__(Field)
    wrapper._data = value
    wrapper._inner = _Field(tag, " ", " ")
    wrapper._parent = parent
    wrapper._pos = (index, parent._inner.version)
    return wrapper


class _NoData(str):
    """Type of ``_NO_DATA``."""

    __slots__ = ()


# The stored data of a control field built without ``data``. Being a str,
# it reads as an empty string wherever a control field's data is used,
# while ``Field.data`` reports it as None, as pymarc does.
_NO_DATA = _NoData()


def _field_value_key(rust_field) -> tuple:
    """Comparable value identity of a data field: tag, indicators, subfields."""
    return (
        rust_field.tag,
        rust_field.indicator1,
        rust_field.indicator2,
        tuple((sf.code, sf.value) for sf in rust_field.subfields()),
    )


# Control field tags for enumeration (when we need to iterate all possible control fields)
_CONTROL_TAGS = ("001", "002", "003", "004", "005", "006", "007", "008", "009")

# The tags that make a Field a control field. pymarc's rule is
# ``tag < "010" and tag.isdigit()``; of the three-character tags a Field
# accepts, exactly 000-009 satisfy it, and a set lookup is faster than
# evaluating the rule.
_CONTROL_FIELD_TAGS = frozenset(f"{n:03}" for n in range(10))


def _pymarc_tag(tag: Any) -> str:
    """The tag pymarc's ``Field`` stores when given ``tag``.

    A string of digits that is not three characters long, and a value
    that is not a string, become a number formatted with at least three
    digits: ``"1"``, ``"0001"``, and ``1`` give ``"001"``, and ``245``
    gives ``"245"``. Any other string is kept, and a value ``int()``
    rejects becomes its ``str()``. This is pymarc's code; ``Field``
    raises ValueError for a result that is not three characters long.
    """
    if isinstance(tag, str):
        if tag.isdigit():
            return tag if len(tag) == 3 else f"{int(tag):03}"
        return tag
    try:
        return f"{int(tag):03}"
    except (TypeError, ValueError):
        return f"{tag}"


def _linkage(field: "Field") -> tuple[str, str] | None:
    """The tag and occurrence number in ``field``'s ``$6`` linkage, or
    None if ``field`` has no ``$6``, an empty one, or one with no hyphen.

    The occurrence number is read as :meth:`Field.linkage_occurrence_num`
    reads it: ``("245", "01")`` for ``$6 245-01/(N``.
    """
    sub6 = field.get("6")
    if not sub6 or "-" not in sub6:
        return None
    parts = sub6.split("-")
    return parts[0], parts[1].split("/")[0]


# MARC format constants (pymarc compatibility)
LEADER_LEN = 24
DIRECTORY_ENTRY_LEN = 12
END_OF_FIELD = "\x1e"
END_OF_RECORD = "\x1d"
SUBFIELD_INDICATOR = "\x1f"
MARC_XML_NS = "http://www.loc.gov/MARC21/slim"
MARC_XML_SCHEMA = "http://www.loc.gov/standards/marcxml/schema/MARC21slim.xsd"


class Indicators(NamedTuple):
    """A data field's two indicators: a named tuple of ``first`` and
    ``second``, as pymarc's ``Indicators`` is.

    Being a tuple, it compares equal to the tuple ``(first, second)`` and
    cannot be changed: ``field.indicators[0] = '1'`` raises TypeError. To
    change an indicator, set ``field.indicator1`` or ``field.indicator2``,
    or assign a new pair to ``field.indicators``.
    """

    first: str
    second: str


def _check_indicator(value: Any) -> None:
    """Raise unless ``value`` can be stored as an indicator: TypeError for
    a value that is not a string, ValueError for a string that is not
    exactly one character."""
    if not isinstance(value, str):
        raise TypeError(f"Indicator must be a str, got {type(value).__name__}")
    if len(value) != 1:
        raise ValueError(
            f"Indicator must be exactly one character, got '{value}'"
        )


class Field:
    """Enhanced Field wrapper with pymarc-compatible API.

    Supports both control fields and data fields (like pymarc.Field). As
    in pymarc, the tag decides which: a tag below ``010`` made of digits
    is a control field, whose value is ``data`` (``Field('001',
    data='12345')``); any other tag is a data field, with indicators and
    subfields.
    """

    def __init__(
        self,
        tag: str,
        indicator1: str = " ",
        indicator2: str = " ",
        *,
        subfields: list[Subfield] | None = None,
        indicators: Sequence[str] | None = None,
        data: str | None = None,
    ):
        """Create a new Field.

        A tag below ``010`` made of digits creates a control field: its
        value is ``data``, and the indicators and subfields are ignored.
        Any other tag creates a data field, and ``data`` is ignored. This
        is pymarc's rule.

        As in pymarc, a string of digits that is not three characters
        long, or a tag that is not a string, is first made into a number
        with at least three digits: ``Field('1')``, ``Field('0001')``,
        and ``Field(1)`` all have tag ``'001'``. A tag that is still not
        three characters long, such as ``'1234'`` or ``'ab'``, raises
        ValueError.

        Args:
            tag: 3-character field tag.
            indicator1: First indicator (default ' ').
            indicator2: Second indicator (default ' ').
            subfields: Optional list of Subfield objects to add.
            indicators: Optional pair of indicators, as an Indicators,
                tuple, or list; overrides indicator1/indicator2.
            data: For control fields, the data string value. A control
                field built without it has ``data`` of None until set.
        """
        self._parent: Record | None = None
        # A live handle's field position in its record, and the record's
        # version when the handle last read or wrote the field. One tuple,
        # read once and replaced in one assignment, so a thread never sees
        # a position paired with the version of another state.
        self._pos: tuple[int, int] = (0, 0)
        # A three-character string tag takes this path with no extra
        # check. Any other tag fails the set lookup (unhashable) or the
        # native constructor (not a string, or not three characters),
        # and is normalized below.
        try:
            if tag in _CONTROL_FIELD_TAGS:
                # Control field: create a minimal _inner for tag access only
                self._data: str | None = _NO_DATA if data is None else data
                self._inner = _Field(tag, " ", " ")
            else:
                self._data = None
                self._inner = _Field(
                    tag,
                    indicator1,
                    indicator2,
                    subfields=subfields,
                    indicators=None
                    if indicators is None
                    else list(indicators),
                )
            return
        except (TypeError, ValueError):
            normalized = _pymarc_tag(tag)
            if normalized == tag:
                # The tag needs no normalization, so the error is about
                # the tag's length or another argument.
                raise
        # Outside the except block, so an error from the normalized tag
        # is not reported as raised while handling the first one.
        Field.__init__(
            self,
            normalized,
            indicator1,
            indicator2,
            subfields=subfields,
            indicators=indicators,
            data=data,
        )

    def _follow(self, inner: _Record, index: int, version: int) -> int:
        """The current position of the field that was at ``index`` when
        the record's version was ``version``, after fields before it were
        inserted or removed.

        Raises StaleFieldError if the handle's own field was removed, or if
        the record no longer remembers the changes made since the handle
        last read or wrote its field.
        """
        try:
            resolved = inner.resolve_index(index, version)
        except LookupError:
            raise StaleFieldError(
                f"field handle for tag {self._inner.tag!r} was held across "
                "too many changes to the record - re-fetch the field from "
                "the record"
            ) from None
        if resolved is None:
            raise StaleFieldError(
                f"field handle for tag {self._inner.tag!r}: its field was "
                "removed from the record - re-fetch the field from the record"
            )
        return resolved

    def _refresh(self) -> None:
        """Re-sync a live handle from its record; no-op when detached.

        Skips the re-read when the record's fields have not changed since
        the handle last read or wrote its field (the record's ``version``
        is unchanged). Follows the field to its new position when fields
        were inserted or removed since, and raises StaleFieldError if the
        field itself was removed.
        """
        parent = self._parent
        if parent is None:
            return
        inner = parent._inner
        version = inner.version
        index, seen = self._pos
        if version == seen:
            return
        if inner.removed_at > seen:
            index = self._follow(inner, index, seen)
        if self._data is not None:
            value = inner.control_field_value_at(index)
            if value is None:
                raise StaleFieldError(
                    f"control field handle for tag {self._inner.tag!r} no longer "
                    "resolves - re-fetch the field from the record"
                )
            object.__setattr__(self, "_data", value)
            tag = inner.tag_at(index)
            if tag is not None and tag != self._inner.tag:
                # Another handle to this field changed its tag.
                object.__setattr__(self, "_inner", _Field(tag, " ", " "))
        else:
            fresh = inner.field_at(index)
            if fresh is None:
                raise StaleFieldError(
                    f"field handle for tag {self._inner.tag!r} no longer "
                    "resolves - re-fetch the field from the record"
                )
            object.__setattr__(self, "_inner", fresh)
        # Last, so a thread that sees the new position also sees the field
        # content read from it.
        object.__setattr__(self, "_pos", (index, version))

    def _writeback(self) -> None:
        """Push a live handle's state back to its record; no-op when detached.

        Follows the field to its new position when fields were inserted or
        removed since the handle last read or wrote it, and raises
        StaleFieldError if the field itself was removed.
        """
        parent = self._parent
        if parent is None:
            return
        inner = parent._inner
        index, seen = self._pos
        if inner.removed_at > seen:
            index = self._follow(inner, index, seen)
        if self._data is not None:
            ok = inner.set_control_field_value_at(index, self._data)
        else:
            ok = inner.replace_field_at(index, self._inner)
        if not ok:
            raise StaleFieldError(
                f"field handle for tag {self._inner.tag!r} no longer "
                "resolves - re-fetch the field from the record"
            )
        object.__setattr__(self, "_pos", (index, inner.version))

    def __getattr__(self, name: str) -> Any:
        """Delegate attribute access to the inner Rust Field."""
        if name in (
            "_inner",
            "_data",
            "_parent",
            "_pos",
        ):
            raise AttributeError(name)
        if self._parent is not None:
            self._refresh()
        return getattr(self._inner, name)

    def __copy__(self) -> "Field":
        """A shallow copy: a handle stays a live handle to the same field,
        and a detached field shares its data."""
        new = type(self).__new__(type(self))
        new.__dict__.update(self.__dict__)
        return new

    def __reduce__(self) -> tuple:
        """Pickle the field's tag, indicators, subfields, or data. A field
        from a record unpickles as a field detached from any record."""
        if self._parent is not None:
            self._refresh()
        return (_field_from_state, (type(self), self._state()))

    def _state(self) -> tuple:
        """The field's content: ``(tag, data)`` for a control field, with
        None for one built without data, and ``(tag, indicator1,
        indicator2, ((code, value), ...))`` for a data field."""
        inner = self._inner
        data = self._data
        if data is not None:
            return (inner.tag, None if data is _NO_DATA else str(data))
        return (
            inner.tag,
            inner.indicator1,
            inner.indicator2,
            tuple((sf.code, sf.value) for sf in inner.subfields()),
        )

    def __deepcopy__(self, memo: dict) -> "Field":
        """Return an independent, detached copy of this field.

        ``copy.copy`` keeps shallow semantics (a handle stays a live handle;
        a detached field shares its data). ``copy.deepcopy`` snapshots the
        field's current data into a new detached field that owns its data
        and writes through to no record, matching pymarc.
        """
        if self._parent is not None:
            self._refresh()
        new = type(self).__new__(type(self))
        new._data = self._data
        new._parent = None
        new._pos = (0, 0)
        new._inner = self._inner.__deepcopy__(memo)
        memo[id(self)] = new
        return new

    def __getitem__(self, code: str) -> str:
        """Get the value of the first subfield with ``code`` (pymarc
        compatibility).

        Raises KeyError if the field has no subfield with ``code``; a
        control field has no subfields. A code that is not exactly one
        character matches no subfield. To get None instead of an
        exception, use :meth:`get`, which also avoids the cost of raising
        and catching KeyError when probing for subfields that may be
        absent.

        Example:
            ```python
            field['a']      # Value of the first $a
            field['z']      # KeyError if the field has no $z
            field.get('z')  # None if the field has no $z
            ```
        """
        self._refresh()
        value = self._inner.get(code)
        if value is None:
            raise KeyError(code)
        return value

    def __iter__(self) -> Iterator[Subfield]:
        """Iterate over the field's subfields, in field order (pymarc
        compatibility). A control field has no subfields.

        Each subfield unpacks as ``code, value``:

        Example:
            ```python
            for code, value in field:
                print(code, value)
            ```
        """
        return iter(self.subfields())

    def __setitem__(self, code: str, value: str) -> None:
        """Replace the value of the subfield with ``code``, keeping its
        position (pymarc compatibility).

        Raises KeyError if the field has no subfield with ``code``, or
        more than one. Raises ValueError if ``code`` is a string that is
        not exactly one character: mrrc stores a subfield code as one
        character, so no subfield can have that code.
        """
        if isinstance(code, str) and len(code) != 1:
            raise ValueError(
                f"Subfield code must be exactly one character, got '{code}'"
            )
        self._refresh()
        subfields = self._inner.subfields()
        positions = [i for i, sf in enumerate(subfields) if sf.code == code]
        if not positions:
            raise KeyError(f"no code '{code}'")
        if len(positions) > 1:
            raise KeyError(f"more than one code '{code}'")
        subfields[positions[0]] = Subfield(code, value)
        inner = self._inner
        object.__setattr__(
            self,
            "_inner",
            _Field(
                inner.tag,
                inner.indicator1,
                inner.indicator2,
                subfields=subfields,
            ),
        )
        self._writeback()

    def get(self, code: str, default: str | None = None) -> str | None:
        """Get the value of the first subfield with ``code``, or
        ``default`` if there is none (pymarc compatibility).

        Unlike ``field[code]``, never raises: a control field, or a code
        that is not exactly one character, gives ``default``.
        """
        self._refresh()
        return self._inner.get(code, default)

    def __contains__(self, code: str) -> bool:
        """Whether the field has a subfield with ``code`` (pymarc
        compatibility). False for a control field, or a code that is not
        exactly one character.
        """
        self._refresh()
        return self._inner.get(code) is not None

    @property
    def data(self) -> str | None:
        """Control field data value (pymarc compatibility).

        Returns the data string for control fields, None for data fields
        and for a control field built without ``data``.
        """
        self._refresh()
        data = self._data
        return None if data is _NO_DATA else data

    @data.setter
    def data(self, value: str) -> None:
        """Set control field data; live handles write through to the record."""
        if self._data is None:
            raise AttributeError("data is only settable on control fields")
        self._refresh()
        object.__setattr__(self, "_data", value)
        self._writeback()

    def value(self) -> str:
        """Return the field's value (pymarc compatibility).

        For control fields, returns the data content. For data fields,
        strips surrounding whitespace from each subfield value and joins
        the values with spaces; every subfield is included.
        """
        self._refresh()
        if self.is_control_field():
            return self._data or ""
        return self._inner.value()

    def format_field(self) -> str:
        """Return human-readable text without indicators or subfield codes
        (pymarc compatibility).

        For control fields, returns the data content. For data fields,
        joins the subfield values with spaces, skipping ``$6``; in subject
        fields (tags starting with ``6``), ``$v``, ``$x``, ``$y``, and
        ``$z`` are preceded by ``" -- "`` instead of a space. Surrounding
        whitespace is stripped from the result.
        """
        self._refresh()
        if self.is_control_field():
            return self._data or ""
        return self._inner.format_field()

    def is_control_field(self) -> bool:
        """Check if this is a control field (pymarc compatibility)."""
        return self._data is not None

    @property
    def control_field(self) -> bool:
        """True for a control field, False for a data field (pymarc
        compatibility); the same as :meth:`is_control_field`.

        Read-only: the tag decides the kind of field when the field is
        created. pymarc lets code assign this attribute, which makes its
        methods treat the field as the other kind; mrrc raises
        AttributeError instead.
        """
        return self._data is not None

    def __str__(self) -> str:
        """MARC display format (pymarc compatibility).

        Data fields: =TAG  IND1IND2$aCONTENT$bCONTENT
        Control fields: =TAG  CONTENT

        Blank indicators and spaces in control field data are written
        as backslashes.
        """
        self._refresh()
        if self.is_control_field():
            data = (self._data or "").replace(" ", "\\")
            return f"={self._inner.tag}  {data}"
        ind1 = self._inner.indicator1.replace(" ", "\\")
        ind2 = self._inner.indicator2.replace(" ", "\\")
        subfield_str = "".join(
            f"${sf.code}{sf.value}" for sf in self._inner.subfields()
        )
        return f"={self._inner.tag}  {ind1}{ind2}{subfield_str}"

    def __repr__(self) -> str:
        """Informative repr. Never raises: stale handles say so."""
        try:
            self._refresh()
        except StaleFieldError:
            return f"<Field {self._inner.tag} (stale handle)>"
        if self.is_control_field():
            return f"<Field {self._inner.tag}={self._data!r}>"
        return (
            f"<Field {self._inner.tag} {self._inner.indicator1}"
            f"{self._inner.indicator2} {len(self._inner.subfields())} subfields>"
        )

    def get_subfields(self, *codes: str) -> list[str]:
        """Get all subfield values for given codes (pymarc compatibility).

        Values are returned in the order their subfields appear in the
        field, not in the order of ``codes``.

        Example:
            ```python
            field.get_subfields('a', 'b')  # Get all 'a' and 'b' subfield values
            ```
        """
        self._refresh()
        return self._inner.get_subfields(*codes)

    def delete_subfield(self, code: str) -> str | None:
        """Delete first subfield with given code and return its value.

        Matches pymarc's ``Field.delete_subfield()`` behavior: removes the
        first subfield with the given code and returns its value, or ``None``
        if no subfield with that code exists.
        """
        self._refresh()
        removed = self._inner.delete_subfield(code)
        self._writeback()
        return removed

    def subfields_as_dict(self) -> dict:
        """Return subfields as dictionary mapping code to list of values."""
        self._refresh()
        result: dict[str, list[str]] = {}
        try:
            for sf in self._inner.subfields():
                code = sf.code
                if code not in result:
                    result[code] = []
                result[code].append(sf.value)
        except Exception:
            pass
        return result

    def add_subfield(
        self, code: str, value: str, pos: int | None = None
    ) -> None:
        """Add a subfield, optionally at a specific position (pymarc
        compatibility).

        Raises ValueError if ``code`` is not exactly one character. mrrc
        stores a subfield code as one character; pymarc stores any
        string, so ``add_subfield('ab', ...)`` and ``add_subfield('',
        ...)`` work there.
        """
        self._refresh()
        if pos is None:
            self._inner.add_subfield(code, value)
        else:
            current = list(self._inner.subfields())
            new_sf = Subfield(code, value)
            tag = self._inner.tag
            ind1 = self._inner.indicator1
            ind2 = self._inner.indicator2
            object.__setattr__(self, "_inner", _Field(tag, ind1, ind2))
            current.insert(pos, new_sf)
            for sf in current:
                self._inner.add_subfield(sf.code, sf.value)
        self._writeback()

    def subfields(self) -> list[Any]:
        """Get all subfields."""
        self._refresh()
        return self._inner.subfields()

    def subfields_by_code(self, code: str) -> list[str]:
        """Get subfield values by code."""
        self._refresh()
        return self._inner.subfields_by_code(code)

    @property
    def tag(self) -> str:
        """Field tag."""
        parent = self._parent
        if parent is not None and parent._inner.version != self._pos[1]:
            # Another handle to this field may have changed its tag.
            self._refresh()
        return self._inner.tag

    @tag.setter
    def tag(self, value: str) -> None:
        """Change the field's tag; live handles write through to the record.

        The tag is normalized and checked as ``Field()`` does: ``1`` and
        ``'1'`` become ``'001'``, and a tag that is still not three
        characters raises ValueError. As in pymarc, the field keeps its
        kind: a data field given a tag below ``010`` stays a data field,
        and a control field given another tag stays a control field.
        """
        tag = _pymarc_tag(value)
        self._refresh()
        if self._data is None:
            self._inner.tag = tag
            self._writeback()
            return
        inner = _Field(tag, " ", " ")
        parent = self._parent
        if parent is not None:
            index = self._pos[0]
            if not parent._inner.set_tag_at(index, tag):
                raise StaleFieldError(
                    f"field handle for tag {self._inner.tag!r} no longer "
                    "resolves - re-fetch the field from the record"
                )
            object.__setattr__(self, "_pos", (index, parent._inner.version))
        object.__setattr__(self, "_inner", inner)

    @property
    def indicator1(self) -> str:
        """First indicator."""
        self._refresh()
        return self._inner.indicator1

    @indicator1.setter
    def indicator1(self, value: str) -> None:
        """Set first indicator; live handles write through to the record.

        Raises ValueError if ``value`` is not exactly one character.
        """
        self._refresh()
        self._inner.indicator1 = value
        self._writeback()

    @property
    def indicator2(self) -> str:
        """Second indicator."""
        self._refresh()
        return self._inner.indicator2

    @indicator2.setter
    def indicator2(self, value: str) -> None:
        """Set second indicator; live handles write through to the record.

        Raises ValueError if ``value`` is not exactly one character.
        """
        self._refresh()
        self._inner.indicator2 = value
        self._writeback()

    @property
    def indicators(self) -> "Indicators":
        """The indicators as an :class:`Indicators` named tuple (pymarc
        compatibility).

        The tuple is a copy: assigning to an item of it raises TypeError,
        as in pymarc. Assign a new pair to ``indicators``, or set
        ``indicator1`` or ``indicator2``, to change the field.

        Example:
            ```python
            field.indicators[0]      # First indicator
            field.indicators.second  # Second indicator
            ind1, ind2 = field.indicators  # Unpacking
            field.indicators = ('1', '0')
            ```
        """
        return Indicators(self.indicator1, self.indicator2)

    @indicators.setter
    def indicators(
        self, value: Union["Indicators", tuple[str, str], list[str]]
    ) -> None:
        """Set both indicators from an Indicators, tuple, or list of two
        one-character strings (pymarc compatibility).

        Raises ValueError, changing neither indicator, if ``value`` does
        not have two items or an item is not exactly one character.
        """
        if not isinstance(value, (tuple, list)) or len(value) != 2:
            raise ValueError(
                "indicators must be an Indicators, tuple, or list of two "
                "one-character strings"
            )
        first, second = value
        _check_indicator(first)
        _check_indicator(second)
        self.indicator1 = first
        self.indicator2 = second

    def is_subject_field(self) -> bool:
        """Check if this is a subject field (6xx)."""
        tag = self.tag
        return tag.startswith("6") and len(tag) >= 2

    def linkage_occurrence_num(self) -> str | None:
        """Return the occurrence number from the field's ``$6`` linkage
        (pymarc compatibility).

        The occurrence number is the text between the first and second
        hyphens, up to any ``/``: ``"01"`` for ``$6 880-01/(N``. Returns
        None if the field has no ``$6`` or its ``$6`` is empty, and
        ``""`` for ``$6 880-``. Raises IndexError if ``$6`` has no hyphen.
        These are pymarc's results for the same values.
        """
        ocn = self.get("6", "")
        return ocn.split("-")[1].split("/")[0] if ocn else None

    def __eq__(self, other: Any) -> bool:
        """Compare fields by content."""
        if not isinstance(other, Field):
            return False
        if self.is_control_field() or other.is_control_field():
            return self.tag == other.tag and self._data == other._data
        return (
            self.tag == other.tag
            and self.indicator1 == other.indicator1
            and self.indicator2 == other.indicator2
            and self.subfields() == other.subfields()
        )

    def as_marc(self) -> bytes:
        """Serialize field to ISO 2709 binary format (pymarc compatibility)."""
        if self.is_control_field():
            return (self.data or "").encode("utf-8") + b"\x1e"
        return bytes(self._inner.to_marc21())

    def as_marc21(self) -> bytes:
        """Alias for as_marc() (pymarc compatibility)."""
        return self.as_marc()

    def __hash__(self) -> int:
        """Hash of the tag and the data (control field) or the indicators
        (data field)."""
        if self._data is not None:
            return hash((self.tag, self._data))
        return hash((self.tag, self.indicator1, self.indicator2))

    @classmethod
    def convert_legacy_subfields(cls, subfields: list) -> list:
        """Convert legacy pymarc subfield list to Subfield objects.

        Converts the old format ['code', 'value', 'code', 'value', ...]
        to a list of Subfield objects.
        """
        result = []
        for i in range(0, len(subfields), 2):
            if i + 1 < len(subfields):
                result.append(Subfield(subfields[i], subfields[i + 1]))
        return result


class ControlField(Field):
    """A control field, whatever its tag.

    ``Field`` decides the kind of field by its tag, as pymarc does: only a
    tag below ``010`` made of digits makes a control field. ``ControlField``
    makes a control field with any tag, such as the ``FMT`` field some
    systems write.
    """

    def __init__(self, tag: str, value: str):
        super().__init__(tag)
        self._data = value


def _fill_blank_leader_numbers(leader: str) -> str:
    """Replace blanks in the numeric positions of a 24-character leader.

    Those positions describe the layout of an ISO 2709 file, so leaders from
    other formats may leave them blank. A blank record length (00-04) or base
    address (12-16) becomes 0, a blank indicator or subfield code count (10,
    11) becomes 2, and a number padded with spaces is padded with zeros. The
    MARCXML and MARC-in-JSON readers do the same. Other characters are left
    for the property setters to reject.
    """
    if len(leader) != 24:
        return leader

    def number(text: str) -> str:
        if text.strip(" 0123456789"):
            return text
        digits = text.strip()
        return digits.zfill(5) if digits.isdigit() else "00000"

    return (
        number(leader[0:5])
        + leader[5:10]
        + leader[10:12].replace(" ", "2")
        + number(leader[12:17])
        + leader[17:]
    )


class Leader:
    """Enhanced Leader wrapper with pymarc-compatible API.

    Provides both property-based access and MARC 21 reference information for leader positions.

    The property setters raise :class:`mrrc.BadLeaderValue`, as pymarc's
    do, for a string that is not the width of its position. As in pymarc,
    leaders compare and hash by identity; compare ``str(leader)`` to
    compare the 24-character values.
    """

    # MARC 21 Reference: Position 5 - Record Status
    RECORD_STATUS_VALUES: ClassVar[dict[str, str]] = {
        "a": "Increase in encoding level",
        "c": "Corrected or revised",
        "d": "Deleted",
        "n": "New",
        "p": "Increase in encoding level from prepublication",
    }

    # MARC 21 Reference: Position 6 - Type of record
    RECORD_TYPE_VALUES: ClassVar[dict[str, str]] = {
        "a": "Language material",
        "b": "Notated music",
        "c": "Notated music",
        "d": "Manuscript notated music",
        "e": "Cartographic material",
        "f": "Manuscript cartographic material",
        "g": "Projected medium",
        "h": "Microform",
        "i": "Nonmusical sound recording",
        "j": "Musical sound recording",
        "k": "Two-dimensional nonprojectable graphic",
        "m": "Computer file",
        "o": "Kit",
        "p": "Mixed materials",
        "r": "Three-dimensional artifact or naturally occurring object",
        "t": "Manuscript language material",
    }

    # MARC 21 Reference: Position 7 - Bibliographic level
    BIBLIOGRAPHIC_LEVEL_VALUES: ClassVar[dict[str, str]] = {
        "a": "Monographic component part",
        "b": "Serial component part",
        "c": "Collection",
        "d": "Subunit",
        "i": "Integrating resource",
        "m": "Monograph",
        "s": "Serial",
    }

    # MARC 21 Reference: Position 17 - Encoding level
    ENCODING_LEVEL_VALUES: ClassVar[dict[str, str]] = {
        " ": "Full level",
        "1": "Full level, material not examined",
        "2": "Less-than-full level, material not examined",
        "3": "Abbreviated level",
        "4": "Core level",
        "5": "Partial (preliminary) level",
        "7": "Minimal level",
        "8": "Prepublication level",
        "u": "Unknown",
        "z": "Not applicable",
    }

    # MARC 21 Reference: Position 18 - Descriptive cataloging form (Cataloging form)
    CATALOGING_FORM_VALUES: ClassVar[dict[str, str]] = {
        " ": "Non-ISBD",
        "a": "AACR 2",
        "c": "ISBD punctuation omitted",
        "i": "ISBD punctuation included",
        "n": "Non-ISBD punctuation omitted",
        "u": "Unknown",
    }

    # pymarc's Leader property names that differ from mrrc's, mapped to the
    # mrrc attribute holding the same position.
    _PYMARC_ALIASES: ClassVar[dict[str, str]] = {
        "type_of_record": "record_type",
        "type_of_control": "control_record_type",
        "coding_scheme": "character_coding",
        "base_address": "data_base_address",
        "descriptive_cataloging_form": "cataloging_form",
        "multipart_ressource": "multipart_level",
        "multipart_resource_record_level": "multipart_level",
    }

    # pymarc's names for single positions inside mrrc's 4-character
    # ``reserved`` attribute (positions 20-23).
    _PYMARC_POSITIONS: ClassVar[dict[str, int]] = {
        "length_of_field_length": 20,
        "starting_character_position_length": 21,
        "implementation_defined_length": 22,
    }

    @classmethod
    def get_valid_values(cls, position: int) -> dict | None:
        """Get dictionary of valid values for a leader position.

        MARC 21 positions with defined valid values: 5 (record status), 6
        (type of record), 7 (bibliographic level), 8 (type of control), 9
        (character coding scheme), 17 (encoding level), 18 (descriptive
        cataloging form), and 19 (multipart resource record level). The
        class tables ``RECORD_STATUS_VALUES``, ``RECORD_TYPE_VALUES``,
        ``BIBLIOGRAPHIC_LEVEL_VALUES``, ``ENCODING_LEVEL_VALUES``, and
        ``CATALOGING_FORM_VALUES`` hold positions 5, 6, 7, 17, and 18.

        Args:
            position: Leader position (0-23)

        Returns:
            Dictionary mapping values to descriptions, or None if position has no defined values

        Example:
            ```pycon
            >>> Leader.get_valid_values(5)
            {'a': 'Increase in encoding level', 'c': 'Corrected or revised', ...}
            >>> Leader.get_valid_values(0)  # Record length has no fixed values
            None
            ```
        """
        position_map = {
            5: cls.RECORD_STATUS_VALUES,
            6: cls.RECORD_TYPE_VALUES,
            7: cls.BIBLIOGRAPHIC_LEVEL_VALUES,
            17: cls.ENCODING_LEVEL_VALUES,
            18: cls.CATALOGING_FORM_VALUES,
        }
        return position_map.get(position)

    @classmethod
    def is_valid_value(cls, position: int, value: str) -> bool:
        """Check if a value is valid for a leader position.

        Args:
            position: Leader position (0-23)
            value: Single character value to validate

        Returns:
            True if value is valid for this position, False otherwise

        Example:
            ```pycon
            >>> Leader.is_valid_value(5, 'a')  # Record status
            True
            >>> Leader.is_valid_value(5, 'x')  # Invalid
            False
            ```
        """
        valid_values = cls.get_valid_values(position)
        if valid_values is None:
            return (
                True  # Position without defined values accepts any single char
            )
        return value in valid_values

    @classmethod
    def get_value_description(cls, position: int, value: str) -> str | None:
        """Get description of a leader value.

        Args:
            position: Leader position (0-23)
            value: Single character value

        Returns:
            Description string if value is defined, None otherwise

        Example:
            ```pycon
            >>> Leader.get_value_description(5, 'a')
            'Increase in encoding level'
            >>> Leader.get_value_description(5, 'x')  # Invalid
            None
            ```
        """
        valid_values = cls.get_valid_values(position)
        if valid_values is None:
            return None
        return valid_values.get(value)

    def __init__(self, leader: str | None = None):
        """Create a new Leader, optionally from a 24-character string.

        Blank numeric positions, as in many MARCXML records, are read as 0
        (record length, base address) or 2 (indicator and subfield code
        counts).

        Example:
            ```python
            Leader()                              # default values
            Leader('00136nam a2200061   4500')    # parsed, pymarc-style
            ```
        """
        if leader is not None:
            self._update_leader_from_string(_fill_blank_leader_numbers(leader))

    def __new__(cls, leader: str | None = None):
        """Create instance - actually returns a Rust Leader with aliases."""
        instance = object.__new__(cls)
        instance._rust_leader = _Leader()
        instance._parent_record = None
        return instance

    def __getattr__(self, name: str) -> Any:
        """Delegate attribute access, resolving pymarc's property names."""
        if name in Leader._PYMARC_POSITIONS:
            return self[Leader._PYMARC_POSITIONS[name]]
        return getattr(
            self._rust_leader, Leader._PYMARC_ALIASES.get(name, name)
        )

    def __copy__(self) -> "Leader":
        """An independent copy, detached from any record, as a copy of
        pymarc's leader is."""
        return self.__deepcopy__({})

    def __reduce__(self) -> tuple:
        """Pickle the leader's 24 characters; it unpickles detached from
        any record."""
        return (Leader, (self._get_leader_as_string(),))

    def __deepcopy__(self, memo: dict) -> "Leader":
        """Return an independent copy of this leader, detached from any record."""
        new: Leader = Leader.__new__(Leader)
        new._rust_leader = self._rust_leader.__deepcopy__(memo)
        new._parent_record = None
        memo[id(self)] = new
        return new

    def __setattr__(self, name: str, value: Any) -> None:
        """Delegate attribute setting, resolving pymarc's property names."""
        if name in ("_rust_leader", "_parent_record"):
            object.__setattr__(self, name, value)
            return
        if name in Leader._PYMARC_POSITIONS:
            if not isinstance(value, str):
                raise TypeError(
                    f"{name} must be a str, got {type(value).__name__}"
                )
            if len(value) != 1:
                raise BadLeaderValue(
                    f"{name} must be 1 character, got '{value}'"
                )
            self[Leader._PYMARC_POSITIONS[name]] = value
            return
        setattr(
            self._rust_leader, Leader._PYMARC_ALIASES.get(name, name), value
        )
        self._write_through()

    def _owner(self) -> "Record | None":
        """The record whose leader this is, or None.

        A leader is bound to the last record it was given to, by weak
        reference, so the pair forms no reference cycle and the record is
        freed as soon as nothing else refers to it. It is that record's
        leader only while the record has not been given another one.
        """
        ref = self._parent_record
        record: Record | None = ref() if ref is not None else None
        if record is not None and getattr(record, "_leader", None) is self:
            return record
        return None

    def _write_through(self) -> None:
        """Copy this leader into the record whose leader it is, if any.

        The Rust record holds its own copy of the leader, so every edit made
        here is pushed to it immediately; serializers that read the Rust
        record then see the edit without any later sync step. A leader the
        record has since replaced changes nothing.
        """
        record = self._owner()
        if record is not None:
            record._inner.set_leader(self._rust_leader)

    def __getitem__(self, item: int | slice | str) -> str:
        """Get leader characters by position or slice, or a property by
        name, as pymarc does.

        Examples:
            ```python
            leader[5]                # Record status character
            leader[0:5]              # Record length, the first 5 characters
            leader["record_status"]  # Same as leader.record_status
            ```
        """
        if isinstance(item, str):
            return str(getattr(self, item))
        return self._get_leader_as_string()[item]

    def __setitem__(self, item: int | slice | str, value: str) -> None:
        """Set leader characters starting at a position, or a property by
        name, as pymarc does.

        An integer or a slice gives the starting position; the value
        replaces as many characters as it has, and the slice's end is not
        used. A value that would run past position 23 raises
        :class:`mrrc.BadLeaderValue`, and a negative position raises
        ``IndexError``.

        Examples:
            ```python
            leader[5] = "a"                # Record status
            leader[0:4] = "0000"           # Positions 0-3
            leader["record_status"] = "a"  # Same as leader.record_status = "a"
            ```
        """
        if isinstance(item, str):
            setattr(self, item, value)
            return
        if not isinstance(value, str):
            raise TypeError("Leader value must be a string")
        if isinstance(item, slice):
            position = item.start or 0
        elif isinstance(item, int):
            position = item
        else:
            raise TypeError(
                "Leader position must be an integer, slice, or name"
            )
        if position < 0:
            raise IndexError("Position must be positive")
        after = position + len(value)
        if after > 24:
            raise BadLeaderValue(
                f"{value} is too long to be inserted at {position}"
            )
        leader_str = self._get_leader_as_string()
        self._update_leader_from_string(
            leader_str[:position] + value + leader_str[after:]
        )

    def _get_leader_as_string(self) -> str:
        """Get the leader as a 24-character MARC21 leader string."""
        return str(self._rust_leader)

    def _update_leader_from_string(self, leader_str: str) -> None:
        """Update leader properties from a 24-character string.

        Raises BadLeaderValue, changing nothing, for a string that is not
        ASCII: a leader is 24 ASCII bytes, and the readers reject any
        other byte.
        """
        if len(leader_str) != 24:
            raise ValueError(
                f"Leader string must be exactly 24 characters, got {len(leader_str)}"
            )
        if not leader_str.isascii():
            raise BadLeaderValue(
                f"Leader must be ASCII characters, got '{leader_str}'"
            )

        # Parse MARC21 leader format (positions as per standard)
        self._rust_leader.record_length = leader_str[0:5]
        self._rust_leader.record_status = leader_str[5]
        self._rust_leader.record_type = leader_str[6]
        self._rust_leader.bibliographic_level = leader_str[7]
        self._rust_leader.control_record_type = leader_str[8]
        self._rust_leader.character_coding = leader_str[9]
        self._rust_leader.indicator_count = leader_str[10]
        self._rust_leader.subfield_code_count = leader_str[11]
        self._rust_leader.data_base_address = leader_str[12:17]
        self._rust_leader.encoding_level = leader_str[17]
        self._rust_leader.cataloging_form = leader_str[18]
        self._rust_leader.multipart_level = leader_str[19]
        self._rust_leader.reserved = leader_str[20:24]
        self._write_through()

    def __str__(self) -> str:
        """The 24-character MARC 21 leader string (pymarc-compatible)."""
        return self._get_leader_as_string()

    def __repr__(self) -> str:
        return f"Leader('{self._get_leader_as_string()}')"

    def __len__(self) -> int:
        """Leaders are always 24 characters (pymarc-compatible)."""
        return 24


class Record:
    """Enhanced Record wrapper with pymarc-compatible API.

    As in pymarc, records compare and hash by identity: ``a == b`` is
    true only when ``a`` and ``b`` are the same object. To compare the
    content of two records, compare ``a.as_marc() == b.as_marc()``.
    """

    # Unset until ``leader`` is first accessed on a record from a reader.
    _leader: Leader

    def __init__(
        self,
        leader: Leader | str | None = None,
        *,
        fields: list[Field] | None = None,
    ):
        """Create a new Record.

        Args:
            leader: Optional Leader, or a 24-character leader string
                (defaults to ``Leader()``). As in pymarc, the record's
                leader has positions 10-11 set to ``22`` and 20-23 set to
                ``4500``. A Leader that is not another record's leader
                becomes this record's leader and is changed in place;
                another record's leader is copied, as pymarc copies the
                leader it is given, and stays with its record.
            fields: Optional list of Field objects to add to the record.
                They become the record's fields, as :meth:`add_field`
                adds them.
        """
        given = leader is not None
        if leader is None:
            leader = Leader()
        elif isinstance(leader, str):
            leader = Leader(leader)
        elif isinstance(leader, Leader):
            if leader._owner() is not None:
                leader = leader.__deepcopy__({})
        else:
            # A bare Rust leader: wrap it so edits reach this record.
            wrapped = Leader()
            wrapped._rust_leader = leader
            leader = wrapped
        # As pymarc's Record constructor does: the indicator and subfield
        # code counts (10-11) are 22 and the entry map (20-23) is 4500.
        # Leader() already has both; otherwise rewrite the leader only when
        # they differ, in one update.
        if given:
            text = leader._get_leader_as_string()
            if text[10:12] != "22" or text[20:24] != "4500":
                leader._update_leader_from_string(
                    text[:10] + "22" + text[12:20] + "4500"
                )
        self._inner = _Record(leader._rust_leader)
        leader._parent_record = weakref.ref(self)
        self._leader = leader
        if fields:
            for field in fields:
                self.add_field(field)

    def __getattr__(self, name: str) -> Any:
        """Delegate attribute access to the inner Rust Record."""
        if name in ("_inner", "_leader"):
            raise AttributeError(name)
        return getattr(self._inner, name)

    def __copy__(self) -> "Record":
        """A shallow copy: the new wrapper shares this record's fields and
        leader."""
        # Build the leader now, so the two wrappers share one Leader.
        _ = self.leader
        new = type(self).__new__(type(self))
        new.__dict__.update(self.__dict__)
        return new

    def __reduce__(self) -> tuple:
        """Pickle the record's leader and fields, in record order.

        The record unpickles with the same leader characters and fields,
        control and data fields kept as they are whatever their tags.
        ``record.errors``, the diagnostics a lenient reader attaches, is
        not pickled.
        """
        fields: list[tuple] = []
        for tag, _, item in self._inner.field_entries():
            if isinstance(item, str):
                fields.append((tag, item))
            else:
                fields.append(
                    (
                        tag,
                        item.indicator1,
                        item.indicator2,
                        tuple((sf.code, sf.value) for sf in item.subfields()),
                    )
                )
        # A subclass's own attributes are pickled as the record's state.
        extra = {
            name: value
            for name, value in self.__dict__.items()
            if name not in ("_inner", "_leader")
        }
        return (
            _record_from_state,
            (type(self), str(self._inner.leader), tuple(fields)),
            extra or None,
        )

    def __deepcopy__(self, memo: dict) -> "Record":
        """Return a fully independent copy of this record.

        ``copy.copy`` stays shallow (the wrapper shares ``_inner``);
        ``copy.deepcopy`` clones the underlying Rust record so the two
        records share no state, matching pymarc.
        """
        new = type(self).__new__(type(self))
        new._inner = self._inner.__deepcopy__(memo)
        memo[id(self)] = new
        for name, value in self.__dict__.items():
            if name not in ("_inner", "_leader"):
                new.__dict__[name] = copy.deepcopy(value, memo)
        return new

    def __repr__(self) -> str:
        return repr(self._inner)

    def __str__(self) -> str:
        return str(self._inner)

    def __contains__(self, tag: str) -> bool:
        """Whether the record has a field with ``tag``, control or data."""
        return self._inner.first_entry(tag) is not None

    def __iter__(self):
        """Iterate over all fields (control and data) as live handles.

        Matches pymarc's ``for field in record``: yields the same wrapped
        :class:`Field` handles as :meth:`fields`, in record order.
        """
        return iter(self.fields())

    def __getitem__(self, tag: str) -> "Field":
        """Get first field with given tag (pymarc compatibility).

        Returns the first field with ``tag`` in record order, control or
        data, as a live handle. Raises KeyError if the tag is not present in
        the record.
        """
        entry = self._inner.first_entry(tag)
        if entry is None:
            raise KeyError(tag)
        index, item = entry
        if isinstance(item, str):
            return _wrap_control_field(self, tag, index, item)
        return _wrap_field(item, self, index)

    def get_fields(self, *tags: str) -> list["Field"]:
        """Get all fields with given tags, in record order, as live handles.

        If no tags provided, returns all fields (control + data).
        Supports multiple tags: record.get_fields('245', '260') returns the
        245 and 260 fields in the order they appear in the record, as
        pymarc does.
        """
        # One Rust call reads every matching field; a control field's item
        # is its value, a data field's item is the Rust field.
        version = self._inner.version
        result = []
        for tag, index, item in self._inner.field_entries(*tags):
            if isinstance(item, str):
                result.append(_wrap_control_field(self, tag, index, item))
            else:
                result.append(_wrap_field(item, self, index, version))
        return result

    def add_field(self, *fields: "Field") -> None:
        """Add one or more fields at the end of the record.

        As in pymarc, a field added to the record is the record's field:
        later edits through it change the record. A field that already
        belongs to a record (this one or another) is copied instead, and
        stays bound to the record it came from.
        """
        for field in fields:
            if field.is_control_field():
                index = self._inner.add_control_field(
                    field.tag, field.data or ""
                )
            else:
                index = self._inner.add_field(field._inner)
            self._bind_added(field, index)

    def _bind_added(self, field: "Field", index: int) -> None:
        """Make ``field``, just added at ``index``, a live handle to the
        field it became, unless it already belongs to a record."""
        if field._parent is not None:
            return
        if field._data is not None:
            field._data = field._data or ""
        field._parent = self
        field._pos = (index, self._inner.version)

    def get(self, tag: str, default=None):
        """Get first field with given tag, or default (pymarc compatibility)."""
        try:
            return self[tag]
        except KeyError:
            return default

    def get_field(self, tag: str) -> Optional["Field"]:
        """Get the first data field with given tag, in record order."""
        entry = self._inner.first_field_entry(tag)
        if entry is None:
            return None
        index, field = entry
        return _wrap_field(field, self, index)

    def get_field_or_err(self, tag: str) -> "Field":
        """Get the first data field with given tag, raising
        :class:`mrrc.FieldNotFound` (E105) when the record has no data field
        with that tag, even if it has a control field with it.

        Strict-mode counterpart to :meth:`get_field`. Use this when an
        absent field is a programming error worth the typed exception
        and its diagnostic context (``record_control_number``,
        ``field_tag``); use :meth:`get_field` when ``None`` is the
        expected sentinel.
        """
        entry = self._inner.first_field_entry(tag)
        if entry is None:
            # Raises FieldNotFound with the record's diagnostic context.
            return _wrap_field(self._inner.get_field_or_err(tag), self)
        index, field = entry
        return _wrap_field(field, self, index)

    def remove_field(self, *fields: Union["Field", str]) -> None:
        """Remove one or more fields from the record (pymarc compatibility).

        A Field argument removes exactly that field: a live handle
        obtained from this record removes its own field; a detached field
        removes the first value-equal field. Several handles from this
        record can be removed in one call, such as
        ``record.remove_field(*record.get_fields('650'))``: every Field
        argument is found in the record before any field is removed. A
        tag string removes all fields with that tag, control tags
        included.

        Handles from this record can also be removed one at a time, as
        in pymarc's ``for field in record.get_fields('650'):
        record.remove_field(field)``: each handle follows its field while
        the others are removed.

        As in pymarc, a field passed in is the caller's to keep once it is
        removed: it becomes a field detached from the record, holding the
        removed content, that can be edited and added to a record again.
        Other handles to the removed field raise StaleFieldError.

        Raises :class:`mrrc.FieldNotFound`, as pymarc does, if a Field
        argument is not in the record (including a handle whose field was
        already removed), or names the same field as an earlier argument.
        Either way, no field is removed.
        """
        positions: list[int] = []
        tags: list[str] = []
        handles: list[Field] = []
        for field in fields:
            if isinstance(field, Field):
                positions.append(self._position_of(field, positions))
                if field._parent is self:
                    handles.append(field)
            else:
                tags.append(field)
        # Removing from the end first leaves the positions still to be
        # removed unchanged.
        for position in sorted(positions, reverse=True):
            self._inner.remove_at(position)
        # _position_of refreshed each handle, so it already holds the
        # removed field's content; detach it as pymarc's removed field is.
        for field in handles:
            object.__setattr__(field, "_parent", None)
            object.__setattr__(field, "_pos", (0, 0))
        for tag in tags:
            self._remove_tag(tag)

    def remove_fields(self, *tags: str) -> None:
        """Remove all fields with the given tags (pymarc compatibility)."""
        for tag in tags:
            self._remove_tag(tag)

    def remove_field_at(
        self, tag: str, occurrence: int = 0
    ) -> Optional["Field"]:
        """Remove the data field at ``(tag, occurrence)`` and return it, or
        return None, removing nothing, if the record has no such field.

        ``occurrence`` counts from zero among the data fields with ``tag``.
        The removed field is returned as a detached :class:`Field` wrapper —
        it carries the pymarc conveniences (``__getitem__`` and the rest),
        owns its data, and no longer writes through to the record — rather
        than the bare ``_mrrc.Field`` extension type.
        """
        removed = self._inner.remove_field_at(tag, occurrence)
        return None if removed is None else _wrap_field(removed)

    def _remove_tag(self, tag: str) -> None:
        """Remove all fields with the given tag, control and data fields."""
        self._inner.remove_control_field(tag)
        self._inner.remove_field(tag)

    def _position_of(self, field: "Field", taken: list[int]) -> int:
        """The position in this record of the field ``field`` names,
        leaving out the positions in ``taken``.

        A live handle bound to this record names its own field, wherever
        it is now. A detached or foreign field names the first value-equal
        field in record order. Raises FieldNotFound when no field is left
        to match, including for a handle whose field was removed.
        """
        if field._parent is self:
            inner = self._inner
            index, seen = field._pos
            if inner.removed_at > seen:
                try:
                    resolved = inner.resolve_index(index, seen)
                except LookupError:
                    resolved = index  # _refresh raises StaleFieldError
                if resolved is None:
                    raise FieldNotFound(field_tag=field._inner.tag)
            field._refresh()
            index = field._pos[0]
            if index not in taken:
                return index
            raise FieldNotFound(field_tag=field._inner.tag)
        if field._parent is not None:
            field._refresh()
        tag = field._inner.tag
        is_control = field.is_control_field()
        wanted = field._data if is_control else _field_value_key(field._inner)
        for _, index, item in self._inner.field_entries(tag):
            if index in taken:
                continue
            if isinstance(item, str):
                if is_control and item == wanted:
                    return index
            elif not is_control and _field_value_key(item) == wanted:
                return index
        raise FieldNotFound(field_tag=field._inner.tag)

    def add_ordered_field(self, *fields: "Field") -> None:
        """Insert fields in tag order, as pymarc does.

        Each field goes before the first field whose tag is greater than
        its own as a number, or is not all digits; with no such field it
        goes at the end. A field whose own tag is not all digits goes at
        the end. Fields are bound to the record as :meth:`add_field` binds
        them, and handles to other fields follow them to their new
        positions.
        """
        for field in fields:
            if field.is_control_field():
                index = self._inner.add_ordered_control_field(
                    field.tag, field.data or ""
                )
            else:
                index = self._inner.add_ordered_field(field._inner)
            self._bind_added(field, index)

    def add_grouped_field(self, *fields: "Field") -> None:
        """Insert fields grouped by the first digit of the tag, as pymarc
        does.

        Each field goes before the first field whose tag's first digit is
        greater than its own; otherwise placement follows
        :meth:`add_ordered_field`. Fields are bound to the record as
        :meth:`add_field` binds them, and handles to other fields follow
        them to their new positions.
        """
        for field in fields:
            if field.is_control_field():
                index = self._inner.add_grouped_control_field(
                    field.tag, field.data or ""
                )
            else:
                index = self._inner.add_grouped_field(field._inner)
            self._bind_added(field, index)

    def add_control_field(self, tag: str, value: str) -> None:
        """Add a control field at the end of the record."""
        self._inner.add_control_field(tag, value)

    def control_field(self, tag: str) -> str | None:
        """Get a control field value."""
        return self._inner.control_field(tag)

    def fields(self) -> list["Field"]:
        """Get all fields (control + data), as live handles.

        Enumerates identically to no-arg :meth:`get_fields`: repeated
        control tags (e.g. multiple 007s) yield one field per value.
        """
        return self.get_fields()

    @property
    def title(self) -> str | None:
        """Title: 245 ``$a``, followed by a space and ``$b`` when both are
        non-empty (pymarc compatibility)."""
        return self._inner.title()

    @property
    def author(self) -> str | None:
        """Author: the first 100, 110, or 111 field, checked in that order,
        as ``format_field()`` text (pymarc compatibility)."""
        return self._inner.author()

    @property
    def isbn(self) -> str | None:
        """ISBN: the first run of digits, hyphens, ``x``, and ``X`` in the
        first 020 ``$a``, with the hyphens removed (pymarc compatibility)."""
        return self._inner.isbn()

    @property
    def issn(self) -> str | None:
        """ISSN: the first 022 ``$a`` (pymarc compatibility)."""
        return self._inner.issn()

    @property
    def issnl(self) -> str | None:
        """ISSN-L: the first 022 ``$l`` (pymarc compatibility)."""
        return self._inner.issnl()

    @property
    def issn_title(self) -> str | None:
        """Key title: 222 ``$a``, followed by a space and ``$b`` when both
        are non-empty (pymarc compatibility)."""
        return self._inner.issn_title()

    @property
    def sudoc(self) -> str | None:
        """SuDoc classification: the first 086 field as ``format_field()``
        text (pymarc compatibility)."""
        return self._inner.sudoc()

    @property
    def uniformtitle(self) -> str | None:
        """Uniform title: the first 130 or 240 field, checked in that
        order, as ``format_field()`` text (pymarc compatibility)."""
        return self._inner.uniform_title()

    @property
    def uniform_title(self) -> str | None:
        """Alias for ``uniformtitle``."""
        return self.uniformtitle

    @property
    def publisher(self) -> str | None:
        """Publisher: ``$b`` of the first field, in record order, that is a
        260 or a 264 with second indicator ``1`` (pymarc compatibility)."""
        return self._inner.publisher()

    @property
    def pubyear(self) -> str | None:
        """Publication date as cataloged, such as ``"c1985."``: ``$c`` of
        the field ``publisher`` reads (pymarc compatibility)."""
        return self._inner.pubyear()

    def _tag_group(self, group: str) -> list["Field"]:
        """Live handles for the fields in one of pymarc's Record property
        tag groups, in record order."""
        version = self._inner.version
        return [
            _wrap_field(field, self, i, version)
            for i, field in self._inner.tag_group_entries(group)
        ]

    @property
    def subjects(self) -> list["Field"]:
        """Subject fields: 600, 610, 611, 630, 648, 650, 651, 653-658, 662,
        690, 691, and 696-699 (pymarc compatibility)."""
        return self._tag_group("subjects")

    @property
    def addedentries(self) -> list["Field"]:
        """Added entry fields: 700, 710, 711, 720, 730, 740, 752-754,
        790-793, and 796-799 (pymarc compatibility)."""
        return self._tag_group("addedentries")

    @property
    def series(self) -> list["Field"]:
        """Series fields: 440, 490, 800, 810, 811, and 830 (pymarc
        compatibility)."""
        return self._tag_group("series")

    @property
    def notes(self) -> list["Field"]:
        """Note fields: the 5XX tags pymarc lists, which leave out 503,
        509, 512, 517, 519, and others (pymarc compatibility)."""
        return self._tag_group("notes")

    @property
    def location(self) -> list["Field"]:
        """Location fields: 852 (pymarc compatibility)."""
        return self.get_fields("852")

    @property
    def physicaldescription(self) -> list["Field"]:
        """Physical description fields: 300 (pymarc compatibility)."""
        return self.get_fields("300")

    @property
    def physical_description(self) -> list["Field"]:
        """Alias for ``physicaldescription``."""
        return self.physicaldescription

    def is_book(self) -> bool:
        """Check if this is a book."""
        return self._inner.is_book()

    def is_serial(self) -> bool:
        """Check if this is a serial."""
        return self._inner.is_serial()

    def is_music(self) -> bool:
        """Check if this is music."""
        return self._inner.is_music()

    def is_audiovisual(self) -> bool:
        """Check if this is audiovisual."""
        return self._inner.is_audiovisual()

    # =========================================================================
    # Linked field navigation (880 alternate graphic representation)
    # =========================================================================

    def get_linked_fields(self, field: "Field") -> list["Field"]:
        """Find the 880 fields linked to a field by its ``$6`` occurrence
        number (pymarc compatibility).

        Returns, in record order, every 880 field whose ``$6`` occurrence
        number equals ``field``'s :meth:`Field.linkage_occurrence_num`.
        Raises :class:`mrrc.MissingLinkedFields` if ``field`` has an
        occurrence number and no 880 field has the same one, and
        IndexError if ``field``'s ``$6`` has no hyphen, as pymarc does.

        Two results differ from pymarc's: a field with no ``$6`` (or an
        empty one) gets an empty list, where pymarc returns the 880 fields
        that also have no ``$6``; and an 880 field whose ``$6`` has no
        hyphen matches nothing, where pymarc raises IndexError for any
        field of the record.

        Args:
            field: A Field object with a $6 linkage subfield.

        Returns:
            List of linked 880 fields, as live handles.

        Raises:
            MissingLinkedFields: ``field`` has an occurrence number that
                no 880 field shares.

        Example:
            ```pycon
            >>> f245 = record.get_fields('245')[0]
            >>> linked = record.get_linked_fields(f245)
            >>> if linked:
            ...     print(f"Vernacular title: {linked[0]['a']}")
            ```
        """
        num = field.linkage_occurrence_num()
        if num is None:
            return []
        linked_fields = [
            linked_field
            for linked_field in self.get_fields("880")
            if (linkage := _linkage(linked_field)) is not None
            and linkage[1] == num
        ]
        if not linked_fields:
            raise MissingLinkedFields(field)
        return linked_fields

    def get_linked_field(self, field: "Field") -> Optional["Field"]:
        """Find the first 880 field linked to a given field via subfield $6.

        Matches occurrence numbers as :meth:`get_linked_fields` does, but
        never raises: returns None if ``field`` has no usable ``$6``
        linkage or no 880 field shares its occurrence number.

        Args:
            field: A Field object with a $6 linkage subfield.

        Returns:
            The linked 880 field, as a live handle, or None.
        """
        linkage = _linkage(field)
        if linkage is None:
            return None
        for linked_field in self.get_fields("880"):
            other = _linkage(linked_field)
            if other is not None and other[1] == linkage[1]:
                return linked_field
        return None

    def get_original_field(self, field_880: "Field") -> Optional["Field"]:
        """Find the original field linked from a given 880 field.

        The 880 field's ``$6`` names the original field's tag and
        occurrence number (``$6 245-01``); returns the first field with
        that tag whose ``$6`` has the same occurrence number.

        Args:
            field_880: An 880 Field object.

        Returns:
            The linked original field, as a live handle, or None if
            ``field_880`` is not an 880 field, has no usable ``$6``
            linkage, or no field matches.
        """
        if field_880.tag != "880":
            return None
        linkage = _linkage(field_880)
        if linkage is None:
            return None
        tag, num = linkage
        for original in self.get_fields(tag):
            other = _linkage(original)
            if other is not None and other[1] == num:
                return original
        return None

    def get_field_pairs(
        self, tag: str
    ) -> list[tuple["Field", Optional["Field"]]]:
        """Get field pairs of original fields with their linked 880 counterparts.

        Args:
            tag: The field tag to pair (e.g., '245', '100').

        Returns:
            List of (original Field, linked 880 Field or None) tuples.

        Example:
            ```pycon
            >>> for orig, linked in record.get_field_pairs('245'):
            ...     print(f"Romanized: {orig['a']}")
            ...     if linked:
            ...         print(f"Vernacular: {linked['a']}")
            ```
        """
        return [
            (original, self.get_linked_field(original))
            for original in self.get_fields(tag)
        ]

    # =========================================================================
    # Query DSL Methods - Advanced field searching beyond pymarc's get_fields()
    # =========================================================================

    def fields_by_indicator(
        self,
        tag: str,
        *,
        indicator1: str | None = None,
        indicator2: str | None = None,
    ) -> list["Field"]:
        """Get fields matching indicator values.

        This is a convenience method for filtering by indicators.
        For more complex queries, use `fields_matching()` with a `FieldQuery`.

        Args:
            tag: The 3-character field tag to search.
            indicator1: Optional first indicator value (None = match any).
            indicator2: Optional second indicator value (None = match any).

        Returns:
            List of Field objects matching the criteria.

        Example:
            ```pycon
            >>> # Find all 650 fields with indicator2='0' (Library of Congress Subject Headings)
            >>> lcsh_subjects = record.fields_by_indicator("650", indicator2="0")
            >>> for field in lcsh_subjects:
            ...     print(field.get("a"))
            ```
        """
        result = []
        for field in self._inner.fields_by_indicator(
            tag, indicator1=indicator1, indicator2=indicator2
        ):
            result.append(_wrap_field(field))
        return result

    def fields_in_range(self, start_tag: str, end_tag: str) -> list["Field"]:
        """Get fields within a tag range (inclusive).

        Useful for querying groups of related fields, such as all subject fields
        (600-699) or all added entry fields (700-799).

        Args:
            start_tag: Start of range (inclusive), e.g., "600".
            end_tag: End of range (inclusive), e.g., "699".

        Returns:
            List of Field objects within the tag range.

        Example:
            ```pycon
            >>> # Find all subject fields (600-699)
            >>> subjects = record.fields_in_range("600", "699")
            >>> for field in subjects:
            ...     print(f"{field.tag}: {field.get('a')}")
            ```
        """
        result = []
        for field in self._inner.fields_in_range(start_tag, end_tag):
            result.append(_wrap_field(field))
        return result

    def fields_matching(self, query: "FieldQuery") -> list["Field"]:
        """Get fields matching a FieldQuery.

        This method enables complex field matching using the Query DSL.
        A FieldQuery can combine tag, indicator, and subfield requirements.

        Args:
            query: A FieldQuery object with the matching criteria.

        Returns:
            List of Field objects matching all query criteria.

        Example:
            ```pycon
            >>> query = FieldQuery().tag("650").indicator2("0").has_subfield("a")
            >>> lcsh = record.fields_matching(query)
            >>> for field in lcsh:
            ...     print(field["a"])
            ```
        """
        result = []
        for field in self._inner.fields_matching(query):
            result.append(_wrap_field(field))
        return result

    def fields_matching_range(self, query: "TagRangeQuery") -> list["Field"]:
        """Get fields matching a TagRangeQuery.

        This method finds fields within a tag range that also match indicator
        and subfield requirements.

        Args:
            query: A TagRangeQuery object with range and filter criteria.

        Returns:
            List of Field objects matching all query criteria.

        Example:
            ```pycon
            >>> # Find all 6XX subjects with indicator2='0' (LCSH) that have subfield 'a'
            >>> query = TagRangeQuery("600", "699", indicator2="0", required_subfields=["a"])
            >>> subjects = record.fields_matching_range(query)
            ```
        """
        result = []
        for field in self._inner.fields_matching_range(query):
            result.append(_wrap_field(field))
        return result

    def fields_matching_pattern(
        self, query: "SubfieldPatternQuery"
    ) -> list["Field"]:
        """Get fields matching a SubfieldPatternQuery (regex matching).

        This method finds fields where a specific subfield's value matches
        a regular expression pattern.

        Args:
            query: A SubfieldPatternQuery object with tag, subfield, and regex.

        Returns:
            List of Field objects where the subfield matches the pattern.

        Example:
            ```pycon
            >>> # Find all ISBN-13s (start with 978 or 979)
            >>> query = SubfieldPatternQuery("020", "a", r"^97[89]-")
            >>> isbn13_fields = record.fields_matching_pattern(query)
            ```
        """
        result = []
        for field in self._inner.fields_matching_pattern(query):
            result.append(_wrap_field(field))
        return result

    def fields_matching_value(
        self, query: "SubfieldValueQuery"
    ) -> list["Field"]:
        """Get fields matching a SubfieldValueQuery (exact or partial string matching).

        This method finds fields where a specific subfield's value matches
        a string exactly or as a substring.

        Args:
            query: A SubfieldValueQuery object with tag, subfield, value, and match type.

        Returns:
            List of Field objects where the subfield matches the value.

        Example:
            ```pycon
            >>> # Find exact subject heading "History"
            >>> query = SubfieldValueQuery("650", "a", "History")
            >>> history_fields = record.fields_matching_value(query)

            >>> # Find subjects containing "History" anywhere
            >>> query = SubfieldValueQuery("650", "a", "History", partial=True)
            >>> related_fields = record.fields_matching_value(query)
            ```
        """
        result = []
        for field in self._inner.fields_matching_value(query):
            result.append(_wrap_field(field))
        return result

    def to_xml(self) -> str:
        """Serialize to MARCXML."""
        return self._inner.to_xml()

    def to_dublin_core(self) -> dict[str, list[str]]:
        """Return the Dublin Core elements as a dict that maps each of the
        15 element names to a list of values. The keys are in the order of
        LC's stylesheet (title, creator, type, publisher, date, language,
        format, description, subject, coverage, relation, identifier,
        rights), then contributor and source.

        The mapping follows the Library of Congress MARC to Dublin Core
        stylesheet and crosswalk; see the Dublin Core section of the
        formats reference. For Dublin Core XML, use
        :func:`mrrc.record_to_dublin_core_xml`.
        """
        return self._inner.to_dublin_core()

    @property
    def leader(self) -> Leader:
        """The record leader (attribute, matching pymarc's record.leader)."""
        leader: Leader | None = self.__dict__.get("_leader")
        if leader is None:
            # Built on first access; bypasses Leader() so no throwaway inner
            # Rust leader is allocated.
            built = object.__new__(Leader)
            built._rust_leader = self._inner.leader
            built._parent_record = weakref.ref(self)
            # setdefault stores the new Leader only if no other thread has
            # stored one, in one step, so threads reading the leader at the
            # same time all get the same Leader.
            leader = cast(Leader, self.__dict__.setdefault("_leader", built))
        elif leader._parent_record is None or leader._parent_record() is None:
            # A shallow copy shares its original's leader; when the
            # original has been freed, this record takes the leader over.
            leader._parent_record = weakref.ref(self)
        return leader

    @leader.setter
    def leader(self, value: Union["Leader", str]) -> None:
        """Replace the leader with a Leader or a 24-character string
        (matching pymarc's assignable record.leader).

        The leader replaced no longer changes this record. A Leader that is
        another record's leader is copied: a leader belongs to one record,
        where pymarc lets two records share one.
        """
        if isinstance(value, str):
            value = Leader(value)
        elif not isinstance(value, Leader):
            raise TypeError(
                f"leader must be a Leader or 24-character string, got {type(value).__name__}"
            )
        elif value._owner() not in (None, self):
            value = value.__deepcopy__({})
        value._parent_record = weakref.ref(self)
        self._leader = value
        value._write_through()

    def as_dict(self) -> dict[str, Any]:
        """The record as a MARC-in-JSON dict, as pymarc's ``as_dict``
        returns it: ``{"leader": ..., "fields": [...]}``, with each control
        field as ``{tag: value}`` and each data field as ``{tag: {"ind1":
        ..., "ind2": ..., "subfields": [{code: value}, ...]}}``, in record
        order."""
        return self._inner.as_dict()

    def as_json(self, **kwargs: Any) -> str:
        """The record as MARC-in-JSON text, as pymarc's ``as_json``
        returns it: ``json.dumps(record.as_dict(), **kwargs)``."""
        return self._inner.as_json(**kwargs)

    def as_marc(self) -> bytes:
        """Serialize record to ISO 2709 binary MARC (pymarc compatibility)."""
        return bytes(self._inner.to_marc21())

    def as_marc21(self) -> bytes:
        """Alias for as_marc() (pymarc compatibility)."""
        return self.as_marc()


class MARCReader:
    """MARC Reader wrapper.

    The positional parameters are pymarc's, in pymarc's order, with
    pymarc's defaults. The mrrc-only parameters after them are
    keyword-only.

    Args:
        marc_target: File path (str), pathlib.Path, bytes/bytearray, or
            file-like object.
        to_unicode: Accepted for pymarc compatibility. mrrc always converts
            MARC-8 to UTF-8; passing ``False`` emits a warning.
        force_utf8: pymarc's option: when ``True``, decode every record as
            UTF-8 whatever leader position 09 says. The same as
            ``character_coding="utf-8"``.
        hide_utf8_warnings: Accepted for pymarc compatibility, and has no
            effect. pymarc writes a message to stderr for each MARC-8
            character it cannot map unless this is ``True``; mrrc writes no
            such messages. It decodes an unmappable character as U+FFFD;
            under ``validation_level="strict_marc"`` the character is a
            ``Marc8Error``, handled by ``recovery_mode`` like any other
            error.
        utf8_handling: pymarc's option for invalid UTF-8 in a record decoded
            as UTF-8. ``"strict"`` (the default, as in pymarc) makes it an
            E301 ``EncodingError``, handled by ``recovery_mode`` like any other
            error: the default recovery drops the field and records the error
            on ``record.errors``, and ``permissive=True`` yields ``None`` with
            the error in ``current_exception``, as pymarc does.
            ``"replace"`` substitutes U+FFFD and ``"ignore"`` drops the bytes.
        file_encoding: pymarc's option naming the encoding of records whose
            leader does not say UTF-8. mrrc accepts only pymarc's default,
            ``"iso8859-1"``, which selects MARC-8 decoding, and raises
            ``ValueError`` for any other value. mrrc decodes control fields as
            MARC-8 too, where pymarc decodes them as ISO 8859-1; the two agree
            on ASCII.
        permissive: When ``True``, yields ``None`` for records that fail to
            parse instead of raising, matching pymarc's ``permissive`` behavior.
            Setting this flag implicitly defaults ``recovery_mode`` back to
            ``"strict"`` (pymarc-shape: inner raises, outer swallows) unless
            an explicit ``recovery_mode`` is passed.
        recovery_mode: mrrc-native error handling. ``"permissive"`` (the
            default for the Python user surface) accepts partial data and
            yields records with diagnostics attached on ``record.errors``;
            a record it cannot salvage raises its error. ``"lenient"`` salvages
            valid fields and also attaches diagnostics on ``record.errors``.
            ``"strict"`` raises on the first malformation. Cannot be combined
            with ``permissive=True`` (which implies the strict-raises + outer-
            swallows shape).
        validation_level: What counts as an error during parsing — orthogonal
            to ``recovery_mode``. ``"structural"`` (default) fires only ISO
            2709 structural errors, and MARC-8 decoding is lossy.
            ``"strict_marc"`` adds MARC 21 checks (E002 leader values, E201
            indicator, E202 subfield code, E302 strict MARC-8).
            Invalid UTF-8 is governed by ``utf8_handling`` instead.
        max_errors: Optional cap on accumulated recovered errors in
            lenient/permissive mode. ``None`` (default) disables the
            wrapper-level cap. ``0`` matches the Rust API's
            no-cap sentinel. Any positive ``N`` raises
            :class:`mrrc.FatalReaderError` (E099) once recovered errors
            across records exceed ``N``. Observationally inert in strict
            mode (the first error fires before any recovery accumulates).
        character_coding: How each record's character encoding is chosen.
            ``"leader"`` (the default when ``force_utf8`` is ``False``)
            follows leader position 09 as pymarc does: ``a`` is UTF-8 and any
            other value is MARC-8. ``"utf-8"`` decodes every record as UTF-8.
            ``"detect"`` decodes a record as UTF-8 when its field data is
            valid UTF-8 containing non-ASCII bytes and otherwise follows the
            leader, which reads files that mix MARC-8 records with UTF-8
            records whose leader still says MARC-8. Combining
            ``force_utf8=True`` with ``"leader"`` or ``"detect"`` raises
            ``ValueError``.
    """

    def __init__(
        self,
        marc_target: Any,
        to_unicode: bool = True,
        force_utf8: bool = False,
        hide_utf8_warnings: bool = False,
        utf8_handling: str = "strict",
        file_encoding: str = "iso8859-1",
        permissive: bool = False,
        *,
        recovery_mode: str | None = None,
        validation_level: str = "structural",
        max_errors: int | None = None,
        character_coding: str | None = None,
    ):
        """Create a new MARC reader."""
        if not to_unicode:
            import warnings

            warnings.warn(
                "mrrc always converts MARC-8 to UTF-8; to_unicode=False has no effect",
                stacklevel=2,
            )
        if file_encoding != "iso8859-1":
            raise ValueError(
                f"Unsupported file_encoding {file_encoding!r}: mrrc decodes "
                "records whose leader does not say UTF-8 as MARC-8, which "
                "pymarc's default file_encoding='iso8859-1' selects; it "
                "supports no other encoding"
            )
        # ``recovery_mode`` defaults are a two-level sentinel: a caller
        # who passes ``permissive=True`` (pymarc-shape) without naming a
        # recovery_mode gets the inner reader in strict so the outer
        # wrapper can swallow per pymarc semantics; everyone else gets
        # the permissive default. Explicit combinations that contradict
        # (``permissive=True`` paired with a non-strict recovery_mode)
        # still raise below.
        if recovery_mode is None:
            recovery_mode = "strict" if permissive else "permissive"
        if permissive and recovery_mode != "strict":
            raise ValueError(
                "Cannot combine permissive=True with recovery_mode other than "
                "'strict' — they represent different error-handling strategies"
            )
        self._permissive = permissive
        # A file object passed in, which close() closes as pymarc's does.
        self._source = marc_target if hasattr(marc_target, "read") else None
        self._inner = _MARCReader(
            marc_target,
            recovery_mode=recovery_mode,
            validation_level=validation_level,
            max_errors=max_errors,
            character_coding=character_coding,
            force_utf8=force_utf8,
            utf8_handling=utf8_handling,
        )
        # pymarc-compat accessors fed by __next__. `current_exception` is
        # the typed mrrc exception caught from the most recent parse attempt,
        # or None on a clean read. `current_chunk` (see the property below)
        # is read lazily from the inner reader so iterating without inspecting
        # it copies no record bytes into Python. `_chunk_live` records whether
        # __next__ has read a chunk yet; iter_with_errors deliberately leaves
        # it False so it never feeds these accessors. Both mirror
        # pymarc.MARCReader semantics so existing pymarc-shape error-diagnosis
        # code (``if reader.current_exception: ...``) works unchanged.
        self.current_exception: Exception | None = None
        self._chunk_live = False

    def __iter__(self) -> "MARCReader":
        """Iterate over records."""
        return self

    def close(self) -> None:
        """Close the reader and the file object it reads from, as pymarc's
        ``MARCReader.close()`` does. A file the reader opened from a path
        is closed too. Reading afterwards raises ValueError.
        """
        self._inner.close()
        if self._source is not None:
            self._source.close()

    def __enter__(self) -> "MARCReader":
        """Context manager support."""
        return self

    def __exit__(self, exc_type, exc_val, exc_tb) -> None:
        """Close the reader, and the file object it reads from."""
        self.close()

    def __next__(self) -> Record | None:
        """Get next record.

        When ``permissive=True``, returns ``None`` for records that fail
        to parse instead of raising, matching pymarc behavior. After
        each call, ``self.current_chunk`` holds the bytes just read
        from the source, and ``self.current_exception`` holds the
        exception caught (when a permissive-mode parse failed) or
        ``None`` on a clean read. An error reading the source is raised
        in every mode, as in pymarc, and ends the iteration: the exception
        a file object's ``read()`` raised, unchanged; ``OSError`` for a
        file path; ``TypeError`` for a file object that reads text.
        """
        try:
            record = next(self._inner)
        except StopIteration:
            raise
        except MrrcException as e:
            if self._permissive:
                self._chunk_live = True
                self.current_exception = e
                return None
            raise
        self._chunk_live = True
        self.current_exception = None
        return _wrap_record(record)

    @property
    def current_chunk(self) -> bytes | None:
        """Bytes of the most recent record read by ``__next__``.

        Fetched lazily from the inner reader on access, so iterating without
        inspecting ``current_chunk`` copies no record bytes into Python.
        Mirrors pymarc: holds the most recent read's chunk whether the parse
        succeeded or was swallowed under ``permissive=True``, and retains its
        value after the iterator is exhausted. Stays ``None`` until the first
        ``__next__``; ``iter_with_errors`` does not feed it.
        """
        if not self._chunk_live:
            return None
        return self._inner.last_chunk

    @property
    def backend_type(self) -> str:
        """The backend type: ``"rust_file"``, ``"cursor"``, or ``"python_file"``."""
        return self._inner.backend_type

    def read_record(self) -> Record | None:
        """Read next record (pymarc compatibility)."""
        try:
            return next(self)
        except StopIteration:
            return None

    def iter_with_errors(self):
        """Iterate yielding ``(record, errors)`` tuples.

        Equivalent to iterating with ``__next__`` and reading
        ``record.errors`` from each yielded record — same data, more
        ergonomic destructuring at the call site, and observable in
        ``permissive=True`` mode for records that ``__next__`` would
        otherwise swallow as ``None``.

        In ``recovery_mode="strict"`` the errors list is always empty
        (the parser raises before the record is yielded). In
        ``lenient`` / ``permissive`` it carries any diagnostics
        captured during the record's parse.

        With ``permissive=True``, records whose parse failed entirely
        yield as ``(None, [exception])`` instead of being silently
        skipped, so even unsalvageable records are observable. An error
        reading the source is raised, as from ``__next__``.

        Example::

            for rec, errs in reader.iter_with_errors():
                if rec is None:
                    log.error(f"unsalvageable: {errs[0]}")
                elif errs:
                    log.warning(f"{len(errs)} issues parsing record")
        """
        while True:
            try:
                inner_record = next(self._inner)
            except StopIteration:
                return
            except MrrcException as e:
                if self._permissive:
                    yield (None, [e])
                    continue
                raise
            wrapped = _wrap_record(inner_record)
            yield (wrapped, wrapped.errors)


class MARCWriter:
    """MARC Writer wrapper."""

    def __init__(self, file_obj: Any):
        """Create a new MARC writer.

        ``file_obj`` is a file path (str or pathlib.Path) or a file object
        opened in binary mode.
        """
        self._inner = _MARCWriter(file_obj)
        # A file object passed in, which close() closes as pymarc's does.
        self._file_obj = file_obj if hasattr(file_obj, "write") else None

    def write(self, record: Record | AuthorityRecord | HoldingsRecord) -> None:
        """Write a record as ISO 2709.

        ``record`` is a :class:`Record`, :class:`AuthorityRecord`, or
        :class:`HoldingsRecord`. Raises TypeError for any other object.
        """
        self._inner.write_record(
            record._inner if isinstance(record, Record) else record
        )

    def write_record(
        self, record: Record | AuthorityRecord | HoldingsRecord
    ) -> None:
        """Write a record (alias for write)."""
        self.write(record)

    def close(self, close_fh: bool = True) -> None:
        """Flush and close the writer.

        As in pymarc, the file object the writer was given is closed too
        unless ``close_fh`` is False: pass ``close_fh=False`` to read an
        ``io.BytesIO`` afterwards. A file the writer opened from a path is
        always closed. Writing afterwards raises RuntimeError.
        """
        self._inner.close()
        if close_fh and self._file_obj is not None:
            self._file_obj.close()
        self._file_obj = None

    def __enter__(self) -> "MARCWriter":
        """Context manager support."""
        return self

    def __exit__(self, exc_type, exc_val, exc_tb) -> None:
        """Close the writer, and the file object it writes to."""
        self.close()


class JSONReader:
    """Read MARC-in-JSON records, as pymarc's ``JSONReader`` does.

    ``marc_target`` is JSON text (``str`` or ``bytes``), the path of a JSON
    file (``str`` or ``pathlib.Path``), or a file object opened in text or
    binary mode. The JSON is an array of MARC-in-JSON record objects, such
    as :class:`JSONWriter` writes, or one record object. Bytes are decoded
    as ``json.loads`` decodes them (UTF-8, UTF-16, or UTF-32).

    The whole document is read and checked when the reader is created:
    text that is not MARC-in-JSON raises :class:`mrrc.JsonError`, and a
    leader that is not 24 characters or does not parse raises
    :class:`mrrc.RecordLeaderInvalid`. As in pymarc, each iteration over
    the reader starts again from the first record and yields new
    :class:`Record` objects, and control characters inside strings are
    accepted. ``encoding`` and ``stream`` are accepted for pymarc
    compatibility; neither changes how the records are read.

    Example:
        ```python
        for record in mrrc.JSONReader("records.json"):
            print(record.title)
        ```
    """

    def __init__(
        self,
        marc_target: Any,
        encoding: str = "utf-8",
        stream: bool = False,
    ) -> None:
        import json
        import os

        self.encoding = encoding
        if hasattr(marc_target, "read"):
            text = marc_target.read()
        elif isinstance(marc_target, os.PathLike) or (
            isinstance(marc_target, str) and os.path.exists(marc_target)
        ):
            with open(marc_target, "rb") as fh:
                text = fh.read()
        else:
            text = marc_target
        if isinstance(text, (bytes, bytearray)):
            text = bytes(text).decode(
                json.detect_encoding(text), "surrogatepass"
            )
        if not isinstance(text, str):
            raise TypeError(
                "JSONReader needs JSON text, a file path, or a file object, "
                f"got {type(marc_target).__name__}"
            )
        # The first pass yields the records read here; a later pass reads
        # the text again, so every pass gives new Record objects.
        self._text = text
        self._iter: Iterator[Any] = iter(_json_to_records(text))
        self._started = False

    def __iter__(self) -> "JSONReader":
        if self._started:
            self._iter = iter(_json_to_records(self._text))
        self._started = True
        return self

    def __next__(self) -> Record:
        self._started = True
        return _wrap_record(next(self._iter))


class JSONWriter:
    """Write records as a JSON array of MARC-in-JSON objects, as pymarc's
    ``JSONWriter`` does.

    ``file_handle`` is a file object opened in text mode, such as
    ``open("records.json", "w")`` or ``io.StringIO()``. The writer writes
    ``[`` when it is created, each record as ``record.as_json(separators=(",",
    ":"))``, separated by commas, and ``]`` when it is closed, so the
    output is the same text pymarc's ``JSONWriter`` writes. Close the
    writer, or use it in a ``with`` statement, to finish the array.

    Example:
        ```python
        with open("records.json", "w") as fh:
            writer = mrrc.JSONWriter(fh)
            for record in mrrc.MARCReader("records.mrc"):
                writer.write(record)
            writer.close(close_fh=False)
        ```
    """

    def __init__(self, file_handle: Any) -> None:
        self.file_handle = file_handle
        self.write_count = 0
        if self.file_handle:
            self.file_handle.write("[")

    def write(self, record: Record | AuthorityRecord | HoldingsRecord) -> None:
        """Write a record.

        ``record`` is a :class:`Record`, :class:`AuthorityRecord`, or
        :class:`HoldingsRecord`. Raises TypeError for any other object.
        After :meth:`close`, writing does nothing, as in pymarc.
        """
        if not isinstance(
            record, (Record, _Record, AuthorityRecord, HoldingsRecord)
        ):
            raise TypeError(
                "JSONWriter.write needs a Record, AuthorityRecord, or "
                f"HoldingsRecord, got {type(record).__name__}"
            )
        if self.file_handle:
            if self.write_count > 0:
                self.file_handle.write(",")
            self.file_handle.write(record.as_json(separators=(",", ":")))
            self.write_count += 1

    def close(self, close_fh: bool = True) -> None:
        """Finish the JSON array with ``]``.

        Closes the file handle too unless ``close_fh`` is False, as in
        pymarc.
        """
        if self.file_handle:
            self.file_handle.write("]")
            if close_fh:
                self.file_handle.close()
        self.file_handle = None

    def __enter__(self) -> "JSONWriter":
        """Context manager support."""
        return self

    def __exit__(self, exc_type, exc_val, exc_tb) -> None:
        """Close the writer, and its file handle."""
        self.close()


def _field_from_state(cls: type[Field], state: tuple) -> Field:
    """Rebuild a pickled field, detached from any record, from the state
    :meth:`Field._state` gives."""
    field = cls.__new__(cls)
    field._parent = None
    field._pos = (0, 0)
    if len(state) == 2:
        tag, data = state
        field._data = _NO_DATA if data is None else data
        field._inner = _Field(tag, " ", " ")
    else:
        tag, indicator1, indicator2, subfields = state
        field._data = None
        field._inner = _Field(
            tag,
            indicator1,
            indicator2,
            subfields=[Subfield(code, value) for code, value in subfields],
        )
    return field


def _record_from_state(
    cls: type[Record], leader: str, fields: tuple
) -> Record:
    """Rebuild a pickled record from its leader characters and the fields
    :meth:`Record.__reduce__` gives, without the leader rewrite the
    ``Record`` constructor makes."""
    record = cls.__new__(cls)
    record_leader = Leader(leader)
    record._inner = _Record(record_leader._rust_leader)
    record_leader._parent_record = weakref.ref(record)
    record._leader = record_leader
    inner = record._inner
    for state in fields:
        if len(state) == 2:
            inner.add_control_field(*state)
        else:
            tag, indicator1, indicator2, subfields = state
            inner.add_field(
                _Field(
                    tag,
                    indicator1,
                    indicator2,
                    subfields=[
                        Subfield(code, value) for code, value in subfields
                    ],
                )
            )
    return record


def _wrap_record(rust_record) -> Record:
    """Wrap a raw Rust PyRecord in the Python Record wrapper.

    Uses ``__new__`` to bypass the ``Record`` constructor, which would build
    a throwaway inner Rust ``_Record`` only to have it discarded here. The
    leader wrapper is left for ``Record.leader`` to build on first access.
    This wrapping runs once per record on the read hot path, so the saved
    allocations matter.
    """
    wrapper = Record.__new__(Record)
    wrapper._inner = rust_record
    return wrapper


class ProducerConsumerPipeline:
    """Read one MARC file on a background thread and parse it in parallel.

    Create one with ``ProducerConsumerPipeline.from_file(path)``; calling
    the class directly raises ``TypeError``. A background thread reads the
    file in chunks, cuts it into records as ``MARCReader`` does, and parses
    each chunk's records in parallel. The consumer receives them in file
    order: ``next()`` blocks until a record is ready and returns ``None`` at
    the end of the file, ``try_next()`` returns ``None`` when no record is
    ready yet, and the pipeline is an iterator. Records are ``Record``
    objects, as ``MARCReader`` returns.

    Records are parsed in strict mode: the pipeline yields the records
    ``MARCReader(path, recovery_mode="strict")`` yields. A record that fails
    to parse raises the exception that reader raises for it, with the same
    ``record_index`` and ``byte_offset``, when the consumer reaches it, and
    the next call continues with the record after it. An error reading the
    file raises ``OSError`` and ends the stream.
    """

    __slots__ = ("_inner",)

    _inner: _ProducerConsumerPipeline

    def __init__(self) -> None:
        """Raise ``TypeError``: use ``ProducerConsumerPipeline.from_file``."""
        raise TypeError(
            "ProducerConsumerPipeline cannot be created directly; use "
            "ProducerConsumerPipeline.from_file(path)"
        )

    @classmethod
    def from_file(
        cls,
        path: str | os.PathLike[str],
        buffer_size: int | None = None,
        channel_capacity: int | None = None,
        *,
        character_coding: str | None = None,
        utf8_handling: str = "strict",
    ) -> "ProducerConsumerPipeline":
        """Start a pipeline reading the MARC file at ``path``.

        Args:
            path: Path to the MARC file, a ``str`` or ``pathlib.Path``.
            buffer_size: Bytes read per chunk; the records that end in one
                chunk are parsed together. Defaults to 512 KB.
            channel_capacity: Parsed chunks held ready for the consumer
                before the reading thread waits. Defaults to 4.
            character_coding: How each record's character encoding is
                chosen, as ``MARCReader`` chooses it: ``"leader"`` (the
                default) follows leader position 09, ``"utf-8"`` decodes
                every record as UTF-8, and ``"detect"`` decodes a record as
                UTF-8 when its field data is valid UTF-8 containing
                non-ASCII bytes.
            utf8_handling: What to do with invalid UTF-8, as ``MARCReader``
                does: ``"strict"`` (the default), ``"replace"``, or
                ``"ignore"``.

        Raises:
            FileNotFoundError: The file does not exist.
            PermissionError: The file cannot be read.
            OSError: The file cannot be opened for another reason.
            ValueError: ``buffer_size`` is 0, or an encoding setting is not
                one of its values.
        """
        pipeline = cls.__new__(cls)
        pipeline._inner = _ProducerConsumerPipeline.from_file(
            path,
            buffer_size,
            channel_capacity,
            character_coding=character_coding,
            utf8_handling=utf8_handling,
        )
        return pipeline

    def __iter__(self) -> "ProducerConsumerPipeline":
        """Return the pipeline itself."""
        return self

    def __next__(self) -> Record:
        """Return the next record, blocking until one is ready."""
        return _wrap_record(next(self._inner))

    def next(self) -> Record | None:
        """Return the next record, blocking until one is ready.

        Returns ``None`` at the end of the file.
        """
        record = self._inner.next()
        return None if record is None else _wrap_record(record)

    def try_next(self) -> Record | None:
        """Return the next record if one is ready, without blocking.

        Returns ``None`` when no record is ready yet or the file is
        exhausted.
        """
        record = self._inner.try_next()
        return None if record is None else _wrap_record(record)

    def __repr__(self) -> str:
        """Representation for debugging."""
        return "ProducerConsumerPipeline()"


def parse_batch_parallel(
    boundaries: list[tuple[int, int]],
    buffer: bytes | bytearray,
    *,
    character_coding: str | None = None,
    utf8_handling: str = "strict",
) -> list[Record]:
    """Parse the records at ``boundaries`` in ``buffer`` in parallel.

    ``boundaries`` holds ``(offset, length)`` pairs, such as
    ``RecordBoundaryScanner.scan`` returns. Records are parsed in strict
    mode on Rayon's thread pool, with the GIL released, and returned in
    boundary order. With the boundaries ``RecordBoundaryScanner.scan``
    returns, the records are those ``MARCReader(buffer,
    recovery_mode="strict")`` reads.

    Args:
        boundaries: ``(offset, length)`` pairs within ``buffer``.
        buffer: The bytes the boundaries point into.
        character_coding: How each record's character encoding is chosen,
            as ``MARCReader`` chooses it: ``"leader"`` (the default) follows
            leader position 09, ``"utf-8"`` decodes every record as UTF-8,
            and ``"detect"`` decodes a record as UTF-8 when its field data
            is valid UTF-8 containing non-ASCII bytes.
        utf8_handling: What to do with invalid UTF-8, as ``MARCReader``
            does: ``"strict"`` (the default), ``"replace"``, or
            ``"ignore"``.

    Raises:
        ValueError: A boundary lies outside ``buffer``, or an encoding
            setting is not one of its values.
        MrrcException: The first record that fails to parse, in boundary
            order, raises the exception a strict ``MARCReader`` raises for
            it, with the same ``record_index`` and ``byte_offset``.
    """
    return list(
        map(
            _wrap_record,
            _parse_batch_parallel(
                boundaries,
                buffer,
                character_coding=character_coding,
                utf8_handling=utf8_handling,
            ),
        )
    )


def parse_batch_parallel_limited(
    boundaries: list[tuple[int, int]],
    buffer: bytes | bytearray,
    limit: int,
    *,
    character_coding: str | None = None,
    utf8_handling: str = "strict",
) -> list[Record]:
    """Parse the first ``limit`` records at ``boundaries`` in parallel.

    Like ``parse_batch_parallel``, for at most ``limit`` boundaries.
    """
    return list(
        map(
            _wrap_record,
            _parse_batch_parallel_limited(
                boundaries,
                buffer,
                limit,
                character_coding=character_coding,
                utf8_handling=utf8_handling,
            ),
        )
    )


def json_to_record(json_str: str) -> Record:
    """Read one MARC-in-JSON record object, such as ``Record.as_json()``
    returns, as a Record.

    Raises :class:`mrrc.JsonError` for text that is not a MARC-in-JSON
    record object, and :class:`mrrc.RecordLeaderInvalid` for a leader that
    is not 24 characters or does not parse.
    """
    return _wrap_record(_json_to_record(json_str))


def xml_to_record(xml_str: str) -> Record:
    """Convert a MARCXML string to a Record."""
    return _wrap_record(_xml_to_record(xml_str))


def xml_to_records(xml_str: str, strict: bool = False) -> list[Record]:
    """Convert a MARCXML collection string to a list of Records.

    With ``strict=True``, only elements in the MARCXML namespace
    (``http://www.loc.gov/MARC21/slim``) are read, as pymarc's
    ``parse_xml_to_array(strict=True)`` does: a document without that
    namespace holds no records.
    """
    return [_wrap_record(r) for r in _xml_to_records(xml_str, strict=strict)]


def record_to_xml(
    record: Record | AuthorityRecord | HoldingsRecord,
    quiet: bool = False,
    namespace: bool = False,
) -> bytes:
    """The record as MARCXML bytes, as pymarc's ``record_to_xml`` returns
    them.

    A ``<record>`` element with no XML declaration: the leader, then the
    control fields and then the data fields, each in record order, as the
    MARCXML schema requires (pymarc writes every field in record order),
    with characters outside ASCII written as ``&#NNN;`` references. ``namespace=True`` adds the MARCXML namespace
    and schema location to the element. ``quiet`` has no effect; pymarc
    uses it when it converts MARC-8 bytes. ``Record.to_xml()`` returns a
    MARCXML document as a string.
    """
    inner = record._inner if isinstance(record, Record) else record
    return _record_to_xml(inner, quiet, namespace)


def record_to_mods(record: Record) -> str:
    """The record as a MODS 3.8 document, following the Library of
    Congress MARC 21 to MODS mapping."""
    return _record_to_mods(record._inner)


def record_to_dublin_core(record: Record) -> dict[str, list[str]]:
    """The record's Dublin Core elements, as :meth:`Record.to_dublin_core`
    returns them."""
    return _record_to_dublin_core(record._inner)


def record_to_dublin_core_xml(record: Record) -> str:
    """The record as an OAI Dublin Core XML document, following the Library
    of Congress MARC to Dublin Core stylesheet."""
    return _record_to_dublin_core_xml(record._inner)


def mods_to_record(mods_str: str) -> Record:
    """Convert a MODS XML string to a Record."""
    return _wrap_record(_mods_to_record(mods_str))


def mods_collection_to_records(mods_str: str) -> list[Record]:
    """Convert a MODS collection XML string to a list of Records."""
    return [_wrap_record(r) for r in _mods_collection_to_records(mods_str)]


_NormalizationForm = Literal["NFC", "NFD", "NFKC", "NFKD"]


def parse_xml_to_array(
    xml_file,
    strict: bool = False,
    normalize_form: _NormalizationForm | None = None,
) -> list[Record]:
    """Read the MARCXML records in ``xml_file`` as a list (pymarc
    compatibility).

    ``xml_file`` is a file path (str or Path), an open file (text or
    binary), or MARCXML text: a string whose first character other than
    whitespace is ``<``, or bytes. A path to a file that does not exist
    raises FileNotFoundError. Bytes, and a path or binary file, are
    decoded as XML says, as pymarc does: by a byte order mark, then by
    the ``encoding`` in the XML declaration (such as ``ISO-8859-1``), and
    as UTF-8 when there is neither. With ``strict=True``, only elements in the
    MARCXML namespace (``http://www.loc.gov/MARC21/slim``) are read: a
    document without that namespace holds no records. ``normalize_form``
    (``"NFC"``, ``"NFKC"``, ``"NFD"``, or ``"NFKD"``) applies
    ``unicodedata.normalize`` to the leader, each control field value,
    and each subfield value, as pymarc does.
    """
    import os
    import unicodedata

    if normalize_form is not None:
        # Raises pymarc's error for a form unicodedata does not know.
        unicodedata.normalize(normalize_form, "")
    if isinstance(xml_file, (bytes, bytearray)):
        xml_str = _decode_xml(bytes(xml_file))
    elif isinstance(xml_file, str) and xml_file.lstrip(
        " \t\r\n\ufeff"
    ).startswith("<"):
        xml_str = xml_file
    elif isinstance(xml_file, (str, os.PathLike)):
        with open(xml_file, "rb") as f:
            xml_str = _decode_xml(f.read())
    elif hasattr(xml_file, "read"):
        content = xml_file.read()
        if isinstance(content, (bytes, bytearray)):
            xml_str = _decode_xml(bytes(content))
        else:
            xml_str = content
    else:
        xml_str = str(xml_file)
    xml_str = xml_str.lstrip(" \t\r\n\ufeff")
    records = _xml_to_records(xml_str, strict=strict)
    if normalize_form is not None:
        records = [_normalized(r, normalize_form) for r in records]
    return [_wrap_record(r) for r in records]


_XML_BOMS = (
    (b"\x00\x00\xfe\xff", "utf-32-be"),
    (b"\xff\xfe\x00\x00", "utf-32-le"),
    (b"\xef\xbb\xbf", "utf-8"),
    (b"\xfe\xff", "utf-16-be"),
    (b"\xff\xfe", "utf-16-le"),
)


def _decode_xml(data: bytes) -> str:
    """XML bytes as text, decoded as the XML specification says: by a
    byte order mark, then by the ``encoding`` in the XML declaration,
    and as UTF-8 when there is neither. An encoding Python does not know
    raises LookupError.
    """
    import re

    for bom, encoding in _XML_BOMS:
        if data.startswith(bom):
            return data[len(bom) :].decode(encoding)
    if data.startswith(b"<?xml"):
        end = data.find(b"?>", 0, 1024)
        declaration = data[: end if end >= 0 else 1024]
        match = re.search(
            rb"""\sencoding\s*=\s*["']([A-Za-z][A-Za-z0-9._-]*)["']""",
            declaration,
        )
        if match:
            return data.decode(match.group(1).decode("ascii"))
    return data.decode("utf-8")


def _normalized(record: _Record, form: _NormalizationForm) -> _Record:
    """``record`` with ``unicodedata.normalize(form, ...)`` applied to its
    leader, control field values, and subfield values."""
    import json
    import unicodedata

    def normalize(text: str) -> str:
        return unicodedata.normalize(form, text)

    data = record.as_dict()
    data["leader"] = normalize(data["leader"])
    for field in data["fields"]:
        for tag, value in field.items():
            if isinstance(value, str):
                field[tag] = normalize(value)
            else:
                value["subfields"] = [
                    {code: normalize(text) for code, text in subfield.items()}
                    for subfield in value["subfields"]
                ]
    return _json_to_record(json.dumps(data))


def get_leader_valid_values(position: int) -> dict | None:
    """Get valid values for a specific leader position (MARC 21 spec reference).

    Module-level function (also available as Leader.get_valid_values(position)
    or instance_leader.get_valid_values(position)).

    Returns a dictionary mapping valid character values to their descriptions
    for the given position. Returns None if the position has no defined valid values.

    Args:
        position: The leader position (5-19)

    Returns:
        A dictionary mapping values to descriptions, or None for positions with no defined values

    Example:
        ```pycon
        >>> valid = get_leader_valid_values(5)
        >>> valid['a']
        'Increase in encoding level'
        ```
    """
    return _Leader.get_valid_values(position)


def get_leader_value_description(position: int, value: str) -> str | None:
    """Get description for a specific value at a leader position.

    Module-level function (also available as Leader.describe_value(position, value)
    or instance_leader.describe_value(position, value)).

    Args:
        position: The leader position (5-19)
        value: The character value to look up

    Returns:
        The description if found, or None if the value is invalid for the position

    Example:
        ```pycon
        >>> desc = get_leader_value_description(5, "a")
        >>> # Returns: "Increase in encoding level"
        ```
    """
    return _Leader.describe_value(position, value)


def get_leader_is_valid_value(position: int, value: str) -> bool:
    """Check if a value is valid for a specific leader position.

    Positions without defined valid values accept any value.

    Module-level function (also available as Leader.is_valid_value(position, value)).

    Args:
        position: The leader position (5-19)
        value: The character value to validate

    Returns:
        True if the value is valid for the position, False otherwise
    """
    return _Leader.is_valid_value(position, value)


# Mirror module-level MARC leader spec helpers onto the Leader class so
# both `Leader.describe_value(...)` and `mrrc.get_leader_value_description(...)`
# resolve to the same implementation (which delegates to the Rust Leader).
# This is a deliberate override of the equivalently-named @classmethods on
# the Leader class above; the runtime behavior chooses the Rust spec as the
# single source of truth. mypy / pyright can't see through this assignment
# pattern, so the per-line ignores below are intentional.
Leader.get_valid_values = staticmethod(get_leader_valid_values)  # type: ignore[method-assign]
Leader.describe_value = staticmethod(get_leader_value_description)  # type: ignore[attr-defined]
Leader.is_valid_value = staticmethod(get_leader_is_valid_value)  # type: ignore[method-assign]
Leader.get_value_description = staticmethod(get_leader_value_description)  # type: ignore[method-assign]


# Format-agnostic reader helper
def read(path: str | Any, format: str | None = None):
    """Read ISO 2709 MARC records from a file.

    The file's extension must be ``.mrc`` or ``.marc`` unless ``format``
    is given; ISO 2709 is the only format.

    Args:
        path: File path (str or pathlib.Path) to read from.
        format: Optional format override. If not specified, format is inferred
            from the file extension. Supported values:
            - "marc" or "mrc": ISO 2709 binary MARC

    Returns:
        An iterator over Record objects from the file.

    Raises:
        ValueError: If format cannot be determined or is unsupported.
        FileNotFoundError: If the file does not exist.

    Example:
        ```pycon
        >>> for record in mrrc.read("data.mrc"):
        ...     print(record.title)
        ```
    """
    import os

    # Convert pathlib.Path to string if needed
    if hasattr(path, "__fspath__"):
        path = os.fspath(path)

    # Determine format from extension if not specified
    if format is None:
        _, ext = os.path.splitext(path)
        ext = ext.lower().lstrip(".")

        extension_map = {
            "mrc": "marc",
            "marc": "marc",
        }

        format = extension_map.get(ext)
        if format is None:
            raise ValueError(
                f"Cannot determine format from extension '.{ext}'. "
                f"Supported extensions: {', '.join(sorted(extension_map.keys()))}. "
                f"Use format= parameter to specify explicitly."
            )

    # Normalize format aliases
    format = format.lower()
    format_aliases = {
        "mrc": "marc",
    }
    format = format_aliases.get(format, format)

    # Return appropriate reader
    if format == "marc":
        return MARCReader(path)
    else:
        raise ValueError(
            f"Unsupported format '{format}'. Supported formats: marc"
        )


def write(records, path: str | Any, format: str | None = None) -> int:
    """Write MARC records to an ISO 2709 file.

    The file's extension must be ``.mrc`` or ``.marc`` unless ``format``
    is given; ISO 2709 is the only format.

    Args:
        records: An iterable of Record objects to write.
        path: File path (str or pathlib.Path) to write to.
        format: Optional format override. If not specified, format is inferred
            from the file extension. Supported values:
            - "marc" or "mrc": ISO 2709 binary MARC

    Returns:
        The number of records written.

    Raises:
        ValueError: If format cannot be determined or is unsupported.

    Example:
        ```pycon
        >>> records = list(mrrc.read("input.mrc"))
        >>> mrrc.write(records, "output.mrc")
        100
        ```
    """
    import os

    # Convert pathlib.Path to string if needed
    if hasattr(path, "__fspath__"):
        path = os.fspath(path)

    # Determine format from extension if not specified
    if format is None:
        _, ext = os.path.splitext(path)
        ext = ext.lower().lstrip(".")

        extension_map = {
            "mrc": "marc",
            "marc": "marc",
        }

        format = extension_map.get(ext)
        if format is None:
            raise ValueError(
                f"Cannot determine format from extension '.{ext}'. "
                f"Supported extensions: {', '.join(sorted(extension_map.keys()))}. "
                f"Use format= parameter to specify explicitly."
            )

    # Normalize format aliases
    format = format.lower()
    format_aliases = {
        "mrc": "marc",
    }
    format = format_aliases.get(format, format)

    # Write using appropriate writer
    count = 0
    if format == "marc":
        with open(path, "wb") as f:
            writer = MARCWriter(f)
            for record in records:
                writer.write(record)
                count += 1
            writer.close()
    else:
        raise ValueError(
            f"Unsupported format '{format}'. Supported formats: marc"
        )

    return count


def map_records(func, *files: str) -> None:
    """Apply a function to each record in one or more MARC files (pymarc compatibility)."""
    for path in files:
        reader = MARCReader(path)
        for record in reader:
            func(record)


def parse_json_to_array(json_file: Any) -> list[Record]:
    """Read MARC-in-JSON records into a list (pymarc compatibility).

    ``json_file`` is anything :class:`JSONReader` accepts: a file path, a
    file object, or JSON text, holding an array of records or one record.
    """
    return list(JSONReader(json_file))


__all__ = [
    "DIRECTORY_ENTRY_LEN",
    "END_OF_FIELD",
    "END_OF_RECORD",
    # MARC format constants
    "LEADER_LEN",
    "MARC_XML_NS",
    "MARC_XML_SCHEMA",
    "SUBFIELD_INDICATOR",
    # Core classes
    "AuthorityMARCReader",
    "AuthorityRecord",
    "BadLeaderValue",
    "BadSubfieldCode",
    "BadSubfieldCodeWarning",
    "BaseAddressInvalid",
    "BaseAddressNotFound",
    "ControlField",
    "EncodingError",
    "EndOfRecordNotFound",
    "FatalReaderError",
    "Field",
    "FieldNotFound",
    # Query DSL classes
    "FieldQuery",
    "HoldingsMARCReader",
    "HoldingsRecord",
    "Indicators",
    "InvalidField",
    "InvalidIndicator",
    "JSONReader",
    "JSONWriter",
    "JsonError",
    "Leader",
    "MARCReader",
    "MARCWriter",
    "Marc8Error",
    "MissingLinkedFields",
    # Exception hierarchy
    "MrrcException",
    "ProducerConsumerPipeline",
    "Record",
    "RecordBoundaryScanner",
    "RecordDirectoryInvalid",
    "RecordLeaderInvalid",
    "RecordLengthInvalid",
    "StaleFieldError",
    "Subfield",
    "SubfieldPatternQuery",
    "SubfieldValueQuery",
    "TagRangeQuery",
    "TruncatedRecord",
    "WriterError",
    "XmlError",
    "dublin_core_to_xml",
    "get_leader_is_valid_value",
    "get_leader_valid_values",
    "get_leader_value_description",
    "json_to_record",
    # Convenience functions
    "map_records",
    "mods_collection_to_records",
    "mods_to_record",
    # Functions
    "parse_batch_parallel",
    "parse_batch_parallel_limited",
    "parse_json_to_array",
    "parse_xml_to_array",
    # Format-agnostic helpers
    "read",
    "record_to_dublin_core",
    "record_to_dublin_core_xml",
    "record_to_mods",
    "record_to_xml",
    "write",
    "xml_to_record",
    "xml_to_records",
]
