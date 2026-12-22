"""Type stubs for the mrrc native extension module."""

from collections.abc import Iterator
from typing import Any, final, overload

__version__: str
__all__ = [
    "AuthorityMARCReader",
    "AuthorityRecord",
    "BibframeConfig",
    "Field",
    "FieldQuery",
    "HoldingsMARCReader",
    "HoldingsRecord",
    "Leader",
    "MARCReader",
    "MARCWriter",
    "ProducerConsumerPipeline",
    "RdfGraph",
    "Record",
    "RecordBoundaryScanner",
    "Subfield",
    "SubfieldPatternQuery",
    "SubfieldValueQuery",
    "TagRangeQuery",
    "__doc__",
    "__version__",
    "bibframe_to_marc",
    "dublin_core_to_xml",
    "json_to_record",
    "json_to_records",
    "marc_to_bibframe",
    "mods_collection_to_records",
    "mods_to_record",
    "parse_batch_parallel",
    "parse_batch_parallel_limited",
    "record_to_dublin_core",
    "record_to_dublin_core_xml",
    "record_to_mods",
    "record_to_xml",
    "xml_to_record",
    "xml_to_records",
]

# =============================================================================
# Core Data Types
# =============================================================================

@final
class Subfield:
    """A subfield within a MARC field.

    Subfields are named data elements within fields, consisting of a
    single-character code and a value.

    A subfield behaves as pymarc's ``Subfield`` named tuple does: it
    unpacks as ``code, value = subfield``, ``subfield[0]`` is the code
    and ``subfield[1]`` the value, ``len(subfield)`` is 2, it compares
    and hashes as the tuple ``(code, value)``, and it cannot be changed
    after it is created.
    """

    @property
    def code(self) -> str:
        """The subfield code, one character."""
        ...
    @property
    def value(self) -> str:
        """The subfield value."""
        ...
    def __new__(cls, code: str, value: str) -> Subfield:
        """Create a subfield.

        Raises:
            ValueError: If code is not exactly one character. pymarc
                stores any string as a code; mrrc stores one character.
        """
        ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str: ...
    def __len__(self) -> int: ...
    @overload
    def __getitem__(self, index: int, /) -> str: ...
    @overload
    def __getitem__(self, index: slice, /) -> tuple[str, ...]: ...
    def __iter__(self) -> Iterator[str]: ...
    def __hash__(self) -> int: ...
    def __eq__(self, other: object, /) -> bool: ...
    def __ne__(self, other: object, /) -> bool: ...
    def __lt__(self, other: Subfield | tuple[Any, ...], /) -> bool: ...
    def __le__(self, other: Subfield | tuple[Any, ...], /) -> bool: ...
    def __gt__(self, other: Subfield | tuple[Any, ...], /) -> bool: ...
    def __ge__(self, other: Subfield | tuple[Any, ...], /) -> bool: ...

@final
class Leader:
    """MARC Leader - 24-byte record header.

    The MARC leader contains metadata about the record structure and content.
    All MARC records must begin with exactly 24 bytes of leader information.

    Each property setter takes a string of its position's width: one
    character, five digits for ``record_length`` and ``data_base_address``,
    one digit for ``indicator_count`` and ``subfield_code_count``, and four
    characters for ``reserved``. Any other string raises
    ``mrrc.BadLeaderValue`` (a ``ValueError``), as pymarc's setters do for
    a value of the wrong length; a value that is not a string raises
    TypeError.
    """
    @property
    def record_length(self) -> str:
        """Record length (5-digit zero-padded str) - positions 0-4"""
        ...
    @record_length.setter
    def record_length(self, value: str) -> None: ...
    @property
    def record_status(self) -> str:
        """Record status (1 char) - position 5"""
        ...
    @record_status.setter
    def record_status(self, value: str) -> None: ...
    @property
    def record_type(self) -> str:
        """Type of record (1 char) - position 6 (a=language, c=music, etc)"""
        ...
    @record_type.setter
    def record_type(self, value: str) -> None: ...
    @property
    def bibliographic_level(self) -> str:
        """Bibliographic level (1 char) - position 7 (m=monograph, s=serial, etc)"""
        ...
    @bibliographic_level.setter
    def bibliographic_level(self, value: str) -> None: ...
    @property
    def control_record_type(self) -> str:
        """Type of control record (1 char) - position 8"""
        ...
    @control_record_type.setter
    def control_record_type(self, value: str) -> None: ...
    @property
    def character_coding(self) -> str:
        """Character coding scheme (1 char) - position 9 (space=MARC-8, a=UTF-8)"""
        ...
    @character_coding.setter
    def character_coding(self, value: str) -> None: ...
    @property
    def indicator_count(self) -> str:
        """Indicator count (1-digit str) - position 10 (usually "2")"""
        ...
    @indicator_count.setter
    def indicator_count(self, value: str) -> None: ...
    @property
    def subfield_code_count(self) -> str:
        """Subfield code count (1-digit str) - position 11 (usually "2")"""
        ...
    @subfield_code_count.setter
    def subfield_code_count(self, value: str) -> None: ...
    @property
    def data_base_address(self) -> str:
        """Base address of data (5-digit zero-padded str) - positions 12-16"""
        ...
    @data_base_address.setter
    def data_base_address(self, value: str) -> None: ...
    @property
    def encoding_level(self) -> str:
        """Encoding level (1 char) - position 17"""
        ...
    @encoding_level.setter
    def encoding_level(self, value: str) -> None: ...
    @property
    def cataloging_form(self) -> str:
        """Cataloging form (1 char) - position 18"""
        ...
    @cataloging_form.setter
    def cataloging_form(self, value: str) -> None: ...
    @property
    def multipart_level(self) -> str:
        """Multipart resource record level (1 char) - position 19"""
        ...
    @multipart_level.setter
    def multipart_level(self, value: str) -> None: ...
    @property
    def reserved(self) -> str:
        """Reserved (4 chars) - positions 20-23 (usually "4500")"""
        ...
    @reserved.setter
    def reserved(self, value: str) -> None: ...
    def __init__(self) -> None: ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str: ...
    def __eq__(self, other: object, /) -> bool: ...
    def __deepcopy__(self, _memo: object) -> Leader: ...
    @staticmethod
    def get_valid_values(position: int) -> dict[str, str] | None: ...
    @staticmethod
    def describe_value(position: int, value: str) -> str | None: ...
    @staticmethod
    def is_valid_value(position: int, value: str) -> bool: ...
    @staticmethod
    def get_value_description(position: int, value: str) -> str | None: ...

@final
class Field:
    """A MARC data field (tags 010 and higher).

    A field consists of a 3-character tag, two indicators, and one or more subfields.
    """

    @property
    def tag(self) -> str: ...
    @property
    def indicator1(self) -> str: ...
    @indicator1.setter
    def indicator1(self, value: str) -> None:
        """Set the first indicator. Raises ValueError if ``value`` is not
        exactly one character."""
        ...
    @property
    def indicator2(self) -> str: ...
    @indicator2.setter
    def indicator2(self, value: str) -> None:
        """Set the second indicator. Raises ValueError if ``value`` is not
        exactly one character."""
        ...
    def __new__(
        cls,
        tag: str,
        indicator1: str | None = None,
        indicator2: str | None = None,
        *,
        subfields: list[Subfield] | None = None,
        indicators: list[str] | tuple[str, str] | None = None,
    ) -> Field:
        """Create a data field.

        Raises:
            ValueError: If the tag is not three characters, an indicator is
                not exactly one character, or ``indicators`` does not have
                exactly two items.
        """
        ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str:
        """The field as pymarc's ``Field.__str__`` writes it.

        ``=245  10$aTitle``: a blank indicator is written as a backslash.
        """
        ...
    def __eq__(self, other: object, /) -> bool: ...
    def __deepcopy__(self, _memo: object) -> Field: ...
    def add_subfield(self, code: str, value: str) -> None:
        """Add a subfield to the field.

        Args:
            code: Subfield code (single character)
            value: Subfield value

        Raises:
            ValueError: If code is not exactly one character
        """
        ...
    def subfields(self) -> list[Subfield]:
        """Get all subfields in this field."""
        ...
    def __iter__(self) -> Iterator[Subfield]:
        """Iterate over the subfields, in field order (pymarc's
        ``for subfield in field``)."""
        ...
    def subfields_by_code(self, code: str) -> list[str]:
        """Get all subfield values for a given code, in field order.

        A code that is not exactly one character matches nothing.

        Args:
            code: Subfield code to search for

        Returns:
            List of subfield values matching the code
        """
        ...
    def get(self, code: str, default: str | None = None) -> str | None:
        """Get the value of the first subfield with the given code, or
        ``default`` if there is none (pymarc's ``Field.get()``).

        A code that is not exactly one character, or is not a string,
        matches nothing.
        """
        ...
    def delete_subfield(self, code: str) -> str | None:
        """Delete the first subfield with the given code, returning its value
        (pymarc's ``Field.delete_subfield()``).

        A code that is not exactly one character matches nothing.

        Args:
            code: Subfield code (single character)

        Returns:
            The deleted subfield's value, or None if no matching subfield was
            present.
        """
        ...
    def get_subfields(self, *codes: str) -> list[str]:
        """Get the values of the subfields whose code is one of ``codes``.

        Values are returned in field order (pymarc's
        ``Field.get_subfields()``). A code that is not exactly one
        character matches nothing.
        """
        ...
    def value(self) -> str:
        """Get the subfield values as one string (pymarc's ``Field.value()``).

        Strips surrounding whitespace from each subfield value and joins
        the values with spaces; every subfield is included.
        """
        ...
    def format_field(self) -> str:
        """Get the subfield values as display text (pymarc's
        ``Field.format_field()``).

        Joins the subfield values with spaces, skipping ``$6``. In subject
        fields (tags starting with ``6``), ``$v``, ``$x``, ``$y``, and
        ``$z`` are preceded by ``" -- "`` instead of a space. Surrounding
        whitespace is stripped from the result.
        """
        ...
    def to_marc21(self) -> bytes:
        """Serialize field to ISO 2709 binary format.

        Returns:
            Bytes containing the field's binary MARC 21 representation
            (indicators + subfield data + field terminator).
        """
        ...

@final
class Record:
    """A MARC bibliographic record.

    A MARC record consists of a leader, control fields (000-009), and data fields (010+).
    """
    def __new__(cls, leader: Leader) -> Record: ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str:
        """The record as pymarc's ``Record.__str__`` writes it.

        ``=LDR  `` and the leader, then one line per field in record order:
        ``=001  12345`` for a control field (spaces written as backslashes)
        and ``=245  10$aTitle`` for a data field (a blank indicator written
        as a backslash). Every line ends in a newline.
        """
        ...
    def __eq__(self, other: object, /) -> bool: ...
    def __deepcopy__(self, _memo: object) -> Record: ...
    @property
    def errors(self) -> list[Exception]:
        """Non-fatal errors accumulated while parsing this record.

        Always empty in ``recovery_mode="strict"``. Populated in
        ``lenient`` / ``permissive`` with one ``MrrcException`` instance
        per recovered defect, carrying the same positional context as
        if it had been raised directly.
        """
        ...
    @property
    def leader(self) -> Leader:
        """The record leader (attribute, matching pymarc's record.leader)."""
        ...
    def set_leader(self, leader: Leader) -> None: ...
    def add_field(self, field: Field) -> None:
        """Add a data field at the end of the record."""
        ...
    def add_ordered_field(self, field: Field) -> int:
        """Insert a data field before the first field whose tag sorts after
        it, as pymarc's ``add_ordered_field`` does. Returns the index the
        field was inserted at.

        An insertion before the end invalidates outstanding field handles.
        """
        ...
    def add_grouped_field(self, field: Field) -> int:
        """Insert a data field before the first field whose tag's first
        digit sorts after it, as pymarc's ``add_grouped_field`` does.
        Returns the index the field was inserted at.

        An insertion before the end invalidates outstanding field handles.
        """
        ...
    def add_ordered_control_field(self, tag: str, value: str) -> int:
        """Insert a control field where ``add_ordered_field`` places a
        field. Returns the index the field was inserted at.

        Raises:
            ValueError: If tag is not 3 characters
        """
        ...
    def add_grouped_control_field(self, tag: str, value: str) -> int:
        """Insert a control field where ``add_grouped_field`` places a
        field. Returns the index the field was inserted at.

        Raises:
            ValueError: If tag is not 3 characters
        """
        ...
    def add_control_field(self, tag: str, value: str) -> None:
        """Add a control field (000-009) at the end of the record.

        Args:
            tag: 3-character field tag
            value: Field value

        Raises:
            ValueError: If tag is not 3 characters
        """
        ...
    def control_field(self, tag: str) -> str | None:
        """Get a control field value.

        Args:
            tag: 3-character field tag

        Returns:
            The field value, or None if not found
        """
        ...
    def control_fields(self) -> list[tuple[str, str]]:
        """Get all control fields as (tag, value) tuples, in record order.

        Repeated tags (e.g., multiple 007 fields) produce multiple entries.
        """
        ...
    def control_field_values(self, tag: str) -> list[str]:
        """Get all values for a control field tag, in record order.

        Returns all values for tags that may be repeated (e.g., 006, 007).
        Returns an empty list if the tag doesn't exist.
        """
        ...
    def get_field(self, tag: str) -> Field | None:
        """Get the first data field with given tag, in record order."""
        ...
    def get_field_or_err(self, tag: str) -> Field:
        """Get the first data field with given tag, raising
        ``mrrc.FieldNotFound`` (E105) when there is none."""
        ...
    def get_fields(self, tag: str) -> list[Field]:
        """Get all data fields with given tag, in record order."""
        ...
    def first_entry(self, tag: str) -> tuple[int, str | Field] | None:
        """The first field with ``tag``, control or data, as an
        ``(index, item)`` pair, or None. ``index`` is the field's position
        in the record; ``item`` is the value for a control field and a
        ``Field`` for a data field."""
        ...
    def first_field_entry(self, tag: str) -> tuple[int, Field] | None:
        """The first data field with ``tag`` as an ``(index, field)`` pair,
        or None. ``index`` is the field's position in the record."""
        ...
    def field_entries(self, *tags: str) -> list[tuple[str, int, str | Field]]:
        """Fields with any of ``tags``, control or data, in record order, as
        ``(tag, index, item)`` tuples. ``index`` is the field's position in
        the record; ``item`` is the value for a control field and a
        ``Field`` for a data field. With no tags, every field."""
        ...
    def tag_group_entries(self, group: str) -> list[tuple[int, Field]]:
        """Data fields in one of pymarc's Record property tag groups
        (``"subjects"``, ``"addedentries"``, ``"series"``, or ``"notes"``),
        as ``(index, field)`` pairs in record order. ``index`` is the
        field's position in the record. Raises ``ValueError`` for any other
        group."""
        ...
    def fields(self) -> list[Field]:
        """Get all data fields in the record, in record order."""
        ...
    def remove_field(self, tag: str) -> list[Field]:
        """Remove all data fields with a given tag, returning them.

        Invalidates outstanding field handles when anything was removed.
        """
        ...
    def remove_field_at(self, tag: str, occurrence: int) -> Field | None:
        """Remove the single data field at (tag, occurrence), where
        occurrence is the zero-based index among data fields with that tag.

        Returns the removed field, or None if no field exists at that
        position. Invalidates outstanding field handles on removal.
        """
        ...
    def remove_control_field(self, tag: str) -> list[str]:
        """Remove all values for a control field tag, returning them.

        Invalidates outstanding field handles when anything was removed.
        """
        ...
    def remove_control_field_at(self, tag: str, occurrence: int) -> str | None:
        """Remove the control field value at (tag, occurrence).

        Returns the removed value, or None if no value exists at that
        position. Invalidates outstanding field handles on removal.
        """
        ...
    def remove_at(self, index: int) -> str | Field | None:
        """Remove the field at ``index``, the field's position in the record.

        Returns its value for a control field, a ``Field`` for a data
        field, or None if ``index`` is out of range. Invalidates
        outstanding field handles on removal.
        """
        ...
    @property
    def version(self) -> int:
        """Change counter bumped by every change to the record's fields.

        A field handle records the version at which it last read or wrote
        its field, and re-reads the field only when it has changed.
        """
        ...
    @property
    def removed_at(self) -> int:
        """The ``version`` of the most recent change that shifted field
        positions: a removal, or an insertion before the end.

        Field handles that last read or wrote their field before it raise
        ``mrrc.StaleFieldError``.
        """
        ...
    def field_at(self, index: int) -> Field | None:
        """Get a copy of the data field at ``index``, the field's position
        in the record. None if ``index`` is out of range or holds a control
        field."""
        ...
    def replace_field_at(self, index: int, field: Field) -> bool:
        """Replace the data field at ``index``. Returns False if ``index``
        is out of range or holds a control field."""
        ...
    def control_field_value_at(self, index: int) -> str | None:
        """Get the value of the control field at ``index``. None if
        ``index`` is out of range or holds a data field."""
        ...
    def set_control_field_value_at(self, index: int, value: str) -> bool:
        """Replace the value of the control field at ``index``. Returns
        False if ``index`` is out of range or holds a data field."""
        ...
    def fields_by_indicator(
        self,
        tag: str,
        *,
        indicator1: str | None = None,
        indicator2: str | None = None,
    ) -> list[Field]:
        """Get the data fields with ``tag`` and the given indicators; None
        matches any indicator. Raises ValueError for an indicator that is
        not exactly one character."""
        ...
    def fields_in_range(self, start_tag: str, end_tag: str) -> list[Field]: ...
    def get_linked_fields(self, field: Field) -> list[Field]:
        """Find all 880 fields linked to a given field via subfield $6."""
        ...
    def get_linked_field(self, field: Field) -> Field | None:
        """Find the first 880 field linked to a given field via subfield $6."""
        ...
    def get_original_field(self, field_880: Field) -> Field | None:
        """Find the original field linked from a given 880 field."""
        ...
    def get_field_pairs(self, tag: str) -> list[tuple[Field, Field | None]]:
        """Get field pairs of original fields with their linked 880 counterparts."""
        ...
    def fields_matching(self, query: FieldQuery) -> list[Field]: ...
    def fields_matching_range(self, query: TagRangeQuery) -> list[Field]: ...
    def fields_matching_pattern(
        self, query: SubfieldPatternQuery
    ) -> list[Field]: ...
    def fields_matching_value(
        self, query: SubfieldValueQuery
    ) -> list[Field]: ...
    def title(self) -> str | None:
        """Get the title: 245 ``$a``, followed by a space and ``$b`` when
        both are non-empty (pymarc's ``Record.title``)."""
        ...
    def author(self) -> str | None:
        """Get the author: the first 100, 110, or 111 field, checked in
        that order, as ``format_field()`` text (pymarc's ``Record.author``)."""
        ...
    def isbn(self) -> str | None:
        """Get the ISBN: the first run of digits, hyphens, ``x``, and ``X``
        in the first 020 ``$a``, with the hyphens removed (pymarc's
        ``Record.isbn``)."""
        ...
    def issn(self) -> str | None:
        """Get the ISSN: the first 022 ``$a`` (pymarc's ``Record.issn``)."""
        ...
    def issnl(self) -> str | None:
        """Get the ISSN-L: the first 022 ``$l`` (pymarc's ``Record.issnl``)."""
        ...
    def issn_title(self) -> str | None:
        """Get the key title: 222 ``$a``, followed by a space and ``$b``
        when both are non-empty (pymarc's ``Record.issn_title``)."""
        ...
    def sudoc(self) -> str | None:
        """Get the SuDoc classification: the first 086 field as
        ``format_field()`` text (pymarc's ``Record.sudoc``)."""
        ...
    def uniform_title(self) -> str | None:
        """Get the uniform title: the first 130 or 240 field, checked in
        that order, as ``format_field()`` text (pymarc's
        ``Record.uniformtitle``)."""
        ...
    def publisher(self) -> str | None:
        """Get the publisher: ``$b`` of the first field, in record order,
        that is a 260 or a 264 with second indicator ``1`` (pymarc's
        ``Record.publisher``)."""
        ...
    def pubyear(self) -> str | None:
        """Get the publication date as cataloged: ``$c`` of the field
        ``publisher`` reads (pymarc's ``Record.pubyear``)."""
        ...
    def is_book(self) -> bool: ...
    def is_serial(self) -> bool: ...
    def is_music(self) -> bool: ...
    def is_audiovisual(self) -> bool: ...
    def as_json(self, **kwargs: Any) -> str:
        """The record as MARC-in-JSON text: ``json.dumps(record.as_dict(),
        **kwargs)``, as pymarc's ``Record.as_json`` returns."""
        ...
    def as_dict(self) -> dict[str, Any]:
        """The record as a MARC-in-JSON dict, ``{"leader": ..., "fields":
        [...]}``, as pymarc's ``Record.as_dict`` returns."""
        ...
    def to_xml(self) -> str: ...
    def to_dublin_core(self) -> dict[str, list[str]]:
        """The Dublin Core elements as a dict that maps each of the 15
        element names to a list of values."""
        ...
    def to_mods(self) -> str: ...
    def to_marc21(self) -> bytes:
        """Serialize the record to ISO 2709 binary format."""
        ...

@final
class AuthorityRecord:
    """A MARC authority record. Returned by ``AuthorityMARCReader``."""
    @property
    def leader(self) -> Leader:
        """The record leader. The same object is returned on every access,
        so edits made through it stay on the record."""
        ...
    @leader.setter
    def leader(self, value: Any) -> None:
        """Replace the leader with a ``Leader`` (the extension's, or
        ``mrrc.Leader``)."""
        ...
    @property
    def errors(self) -> list[Exception]:
        """Non-fatal errors accumulated while parsing this record.
        See :attr:`Record.errors`.
        """
        ...
    def record_type(self) -> str:
        """Leader byte 06 (type of record) as a single-character string."""
        ...
    def heading(self) -> Field | None:
        """The main heading field (1XX), or ``None`` if absent."""
        ...
    def heading_text(self) -> str | None:
        """Subfield ``a`` of the main heading field, or ``None``."""
        ...
    def see_from_tracings(self) -> list[Field]:
        """See-from tracings (4XX fields)."""
        ...
    def see_also_tracings(self) -> list[Field]:
        """See-also-from tracings (5XX fields)."""
        ...
    def notes(self) -> list[Field]:
        """Note fields: 6XX fields other than the subject tracings 650/651/655."""
        ...
    def linking_entries(self) -> list[Field]:
        """Heading linking entries (7XX fields)."""
        ...
    def get_fields(self, tag: str) -> list[Field] | None:
        """All data fields matching ``tag``, in record order, or ``None``
        when none match."""
        ...
    def fields(self) -> list[Field]:
        """All data fields, in record order."""
        ...
    def control_fields(self) -> list[tuple[str, str]]:
        """All control fields as (tag, value) tuples, in record order."""
        ...
    def get_field(self, tag: str) -> Field | None: ...
    def get_field_or_err(self, tag: str) -> Field:
        """Get the first data field with given tag, raising
        ``mrrc.FieldNotFound`` (E105) when there is none."""
        ...
    def get_control_field(self, tag: str) -> str | None: ...
    def as_json(self, **kwargs: Any) -> str:
        """The record as MARC-in-JSON text, as ``Record.as_json(**kwargs)``
        returns it. ``mrrc.json_to_record()`` reads it as a ``Record``."""
        ...
    def as_dict(self) -> dict[str, Any]:
        """The record as a MARC-in-JSON dict, as ``Record.as_dict()``
        returns it."""
        ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str:
        """The record as pymarc's ``Record.__str__`` writes it.

        ``=LDR  `` and the leader, then one line per field in record order:
        ``=001  12345`` for a control field (spaces written as backslashes)
        and ``=245  10$aTitle`` for a data field (a blank indicator written
        as a backslash). Every line ends in a newline.
        """
        ...

@final
class HoldingsRecord:
    """A MARC holdings record. Returned by ``HoldingsMARCReader``."""
    @property
    def leader(self) -> Leader:
        """The record leader. The same object is returned on every access,
        so edits made through it stay on the record."""
        ...
    @leader.setter
    def leader(self, value: Any) -> None:
        """Replace the leader with a ``Leader`` (the extension's, or
        ``mrrc.Leader``)."""
        ...
    @property
    def errors(self) -> list[Exception]:
        """Non-fatal errors accumulated while parsing this record.
        See :attr:`Record.errors`.
        """
        ...
    def record_type(self) -> str:
        """Leader byte 06 (type of record) as a single-character string."""
        ...
    def locations(self) -> list[Field]:
        """Location fields (852)."""
        ...
    def captions_basic(self) -> list[Field]:
        """Basic caption and pattern fields (853)."""
        ...
    def captions_supplements(self) -> list[Field]:
        """Supplementary-material caption and pattern fields (854)."""
        ...
    def captions_indexes(self) -> list[Field]:
        """Index caption and pattern fields (855)."""
        ...
    def enumeration_basic(self) -> list[Field]:
        """Basic enumeration and chronology fields (863)."""
        ...
    def enumeration_supplements(self) -> list[Field]:
        """Supplementary-material enumeration and chronology fields (864)."""
        ...
    def enumeration_indexes(self) -> list[Field]:
        """Index enumeration and chronology fields (865)."""
        ...
    def textual_holdings_basic(self) -> list[Field]:
        """Basic textual holdings fields (866)."""
        ...
    def textual_holdings_supplements(self) -> list[Field]:
        """Supplementary-material textual holdings fields (867)."""
        ...
    def textual_holdings_indexes(self) -> list[Field]:
        """Index textual holdings fields (868)."""
        ...
    def get_fields(self, tag: str) -> list[Field] | None:
        """All data fields matching ``tag``, in record order, or ``None``
        when none match."""
        ...
    def fields(self) -> list[Field]:
        """All data fields, in record order."""
        ...
    def control_fields(self) -> list[tuple[str, str]]:
        """All control fields as (tag, value) tuples, in record order."""
        ...
    def get_field(self, tag: str) -> Field | None: ...
    def get_field_or_err(self, tag: str) -> Field:
        """Get the first data field with given tag, raising
        ``mrrc.FieldNotFound`` (E105) when there is none."""
        ...
    def get_control_field(self, tag: str) -> str | None: ...
    def as_json(self, **kwargs: Any) -> str:
        """The record as MARC-in-JSON text, as ``Record.as_json(**kwargs)``
        returns it. ``mrrc.json_to_record()`` reads it as a ``Record``."""
        ...
    def as_dict(self) -> dict[str, Any]:
        """The record as a MARC-in-JSON dict, as ``Record.as_dict()``
        returns it."""
        ...
    def __repr__(self) -> str: ...
    def __str__(self) -> str:
        """The record as pymarc's ``Record.__str__`` writes it.

        ``=LDR  `` and the leader, then one line per field in record order:
        ``=001  12345`` for a control field (spaces written as backslashes)
        and ``=245  10$aTitle`` for a data field (a blank indicator written
        as a backslash). Every line ends in a newline.
        """
        ...

# =============================================================================
# Query DSL Classes
# =============================================================================

@final
class FieldQuery:
    """Query builder for matching fields by tag, indicators, and subfields.

    Each method returns a new query and leaves the one it is called on
    unchanged, so chain the calls or assign the result:
    ``FieldQuery().tag("650").indicator2("0")``. A subfield code or an
    indicator that is not exactly one character raises ValueError; an
    indicator of None matches any indicator.
    """
    def __init__(self) -> None: ...
    def tag(self, tag: str) -> FieldQuery: ...
    def indicator1(self, indicator: str | None = None) -> FieldQuery: ...
    def indicator2(self, indicator: str | None = None) -> FieldQuery: ...
    def has_subfield(self, code: str) -> FieldQuery: ...
    def has_subfields(self, codes: list[str]) -> FieldQuery: ...
    def tag_range(self, start_tag: str, end_tag: str) -> TagRangeQuery: ...

@final
class TagRangeQuery:
    """Query for fields within a tag range.

    An indicator or a required subfield code that is not exactly one
    character raises ValueError; an indicator of None matches any
    indicator.
    """
    def __new__(
        cls,
        start_tag: str,
        end_tag: str,
        *,
        indicator1: str | None = None,
        indicator2: str | None = None,
        required_subfields: list[str] | None = None,
    ) -> TagRangeQuery: ...
    @property
    def start_tag(self) -> str: ...
    @property
    def end_tag(self) -> str: ...
    @property
    def indicator1(self) -> str | None: ...
    @property
    def indicator2(self) -> str | None: ...
    def tag_in_range(self, tag: str) -> bool: ...

@final
class SubfieldPatternQuery:
    """Query for fields where a subfield matches a regex pattern.

    Raises ValueError for a subfield code that is not exactly one
    character, or a pattern that is not a valid regular expression.
    """
    def __new__(
        cls,
        tag: str,
        subfield_code: str,
        pattern: str,
        *,
        negate: bool = False,
    ) -> SubfieldPatternQuery: ...
    @property
    def tag(self) -> str: ...
    @property
    def subfield_code(self) -> str: ...
    @property
    def pattern(self) -> str:
        """The regex pattern string this query matches against."""
        ...
    @property
    def negate(self) -> bool: ...

@final
class SubfieldValueQuery:
    """Query for fields where a subfield matches a value.

    With ``partial=True`` the value matches as a substring. A subfield
    code that is not exactly one character raises ValueError.
    """
    def __new__(
        cls,
        tag: str,
        subfield_code: str,
        value: str,
        *,
        partial: bool = False,
        negate: bool = False,
    ) -> SubfieldValueQuery: ...
    @property
    def tag(self) -> str: ...
    @property
    def subfield_code(self) -> str: ...
    @property
    def value(self) -> str: ...
    @property
    def partial(self) -> bool: ...
    @property
    def negate(self) -> bool: ...

# =============================================================================
# ISO 2709 MARC Readers and Writers
# =============================================================================

@final
class MARCReader:
    """Reader for ISO 2709 binary MARC format with GIL-released I/O operations.

    Reads MARC records from file paths, bytes, or file-like objects. Supports iteration
    protocol for easy use in for-loops. GIL is released during record parsing, enabling
    true multi-thread parallelism.

    Accepts multiple input types:
    - str or pathlib.Path: File path (pure Rust I/O, zero GIL overhead)
    - bytes or bytearray: In-memory data
    - file object: Python file-like object (GIL managed)

    Thread Safety:
        NOT thread-safe. Each thread must create its own reader instance.

    Concurrency:
        Use ThreadPoolExecutor with separate readers per thread for 2-3x speedup.
        GIL is released during record parsing (Phase 2).

    Examples:
        Simple sequential reading (path string uses Rust I/O, releases GIL)::

            reader = mrrc.MARCReader('records.mrc')
            for record in reader:
                print(record.title)

        Parallel processing with ThreadPoolExecutor::

            from concurrent.futures import ThreadPoolExecutor

            def process_file(filename):
                reader = mrrc.MARCReader(filename)  # New reader per thread
                return sum(1 for _ in reader)

            with ThreadPoolExecutor(max_workers=4) as executor:
                futures = [executor.submit(process_file, f) for f in file_list]
                results = [f.result() for f in futures]
    """
    def __new__(
        cls,
        source: Any,
        *,
        recovery_mode: str = "permissive",
        validation_level: str = "structural",
        max_errors: int | None = None,
        character_coding: str | None = None,
        force_utf8: bool = False,
        utf8_handling: str = "strict",
    ) -> MARCReader: ...
    def __repr__(self) -> str: ...
    def __iter__(self) -> Iterator[Record]: ...
    def __next__(self) -> Record:
        """Get next record from the file.

        Returns:
            A Record instance

        Raises:
            StopIteration: When end of file is reached
            mrrc.MrrcException: If the record is malformed (the subclass
                for its error code, such as ``RecordLeaderInvalid``)
        """
        ...
    def read_record(self) -> Record | None:
        """Read the next record from the file.

        Returns:
            A Record instance, or None if EOF reached

        Raises:
            mrrc.MrrcException: If the record is malformed (the subclass
                for its error code, such as ``RecordLeaderInvalid``)
            IOError: If an I/O error occurs
        """
        ...
    @property
    def backend_type(self) -> str:
        """The backend type: ``"rust_file"``, ``"cursor"``, or ``"python_file"``.

        Raises:
            RuntimeError: If the reader has been consumed.
        """
        ...
    @property
    def last_chunk(self) -> bytes | None:
        """Bytes of the most recent record chunk read from the source.

        Populated on every successful chunk read, regardless of whether
        the parse step then succeeds or fails. The ``mrrc.MARCReader``
        Python wrapper exposes this as the pymarc-compatible
        ``current_chunk`` accessor used to diagnose records swallowed
        by ``permissive=True``.
        """
        ...

@final
class MARCWriter:
    """Writer for ISO 2709 binary MARC format.

    Writes MARC records one at a time to a Python file-like object.
    Supports context manager protocol for proper resource cleanup.

    Examples:
        Writing records to a file::

            with open('output.mrc', 'wb') as f:
                with mrrc.MARCWriter(f) as writer:
                    writer.write_record(record)
    """
    def __new__(cls, source: Any) -> MARCWriter: ...
    def __repr__(self) -> str: ...
    def __enter__(self) -> MARCWriter: ...
    def __exit__(
        self, _exc_type: Any = None, _exc_val: Any = None, _exc_tb: Any = None
    ) -> bool: ...
    def write_record(
        self, record: Record | AuthorityRecord | HoldingsRecord
    ) -> None:
        """Write a record to the file as ISO 2709.

        Args:
            record: Record, AuthorityRecord, or HoldingsRecord to write

        Raises:
            TypeError: If ``record`` is not one of those types
            mrrc.WriterError: If the record cannot be written as ISO 2709,
                such as a field too long for a directory entry
            RuntimeError: If the writer is closed or writing fails
        """
        ...
    def write(
        self, record: Record | AuthorityRecord | HoldingsRecord
    ) -> None: ...
    def close(self) -> None:
        """Close the writer and flush the buffer.

        This is automatically called when using the context manager.
        """
        ...

@final
class AuthorityMARCReader:
    """Reader for MARC authority records."""
    def __new__(
        cls,
        source: Any,
        *,
        recovery_mode: str = "permissive",
        validation_level: str = "structural",
        character_coding: str | None = None,
        force_utf8: bool = False,
        utf8_handling: str = "strict",
    ) -> AuthorityMARCReader: ...
    def __iter__(self) -> Iterator[AuthorityRecord]: ...
    def __next__(self) -> AuthorityRecord: ...
    def __enter__(self) -> AuthorityMARCReader: ...
    def __exit__(
        self, _exc_type: Any, _exc_val: Any, _exc_tb: Any
    ) -> bool: ...
    def read_record(self) -> AuthorityRecord | None: ...

@final
class HoldingsMARCReader:
    """Reader for MARC holdings records."""
    def __new__(
        cls,
        source: Any,
        *,
        recovery_mode: str = "permissive",
        validation_level: str = "structural",
        character_coding: str | None = None,
        force_utf8: bool = False,
        utf8_handling: str = "strict",
    ) -> HoldingsMARCReader: ...
    def __iter__(self) -> Iterator[HoldingsRecord]: ...
    def __next__(self) -> HoldingsRecord: ...
    def __enter__(self) -> HoldingsMARCReader: ...
    def __exit__(
        self, _exc_type: Any, _exc_val: Any, _exc_tb: Any
    ) -> bool: ...
    def read_record(self) -> HoldingsRecord | None: ...

# =============================================================================
# Format Conversion Functions
# =============================================================================

def json_to_record(json_str: str) -> Record:
    """Read one MARC-in-JSON record object.

    Raises:
        mrrc.JsonError: If the text is not a MARC-in-JSON record object
        mrrc.RecordLeaderInvalid: If the leader is not 24 characters or
            does not parse
    """
    ...

def json_to_records(json_str: str) -> list[Record]:
    """Read a JSON array of MARC-in-JSON record objects, or one record
    object, as a list of records."""
    ...

def record_to_xml(
    record: Record | AuthorityRecord | HoldingsRecord,
    quiet: bool = False,
    namespace: bool = False,
) -> bytes:
    """The record as MARCXML bytes, as pymarc's ``record_to_xml`` returns
    them.

    A ``<record>`` element with no XML declaration: the leader, then the
    fields in record order, with characters outside ASCII written as
    ``&#NNN;`` references. ``namespace=True`` adds the MARCXML namespace
    and schema location to the element. ``quiet`` has no effect; pymarc
    uses it when it converts MARC-8 bytes. ``Record.to_xml()`` returns a
    MARCXML document as a string.
    """
    ...

def xml_to_record(xml_str: str) -> Record: ...
def xml_to_records(xml_str: str, strict: bool = False) -> list[Record]:
    """Read the records of a MARCXML collection, or one record.

    With ``strict=True``, only elements in the MARCXML namespace
    (``http://www.loc.gov/MARC21/slim``) are read, as pymarc's
    ``parse_xml_to_array(strict=True)`` does: a document without that
    namespace holds no records.
    """
    ...

def record_to_dublin_core(record: Record) -> dict[str, list[str]]: ...
def record_to_dublin_core_xml(record: Record) -> str: ...
def record_to_mods(record: Record) -> str: ...
def mods_to_record(xml_str: str) -> Record: ...
def mods_collection_to_records(xml_str: str) -> list[Record]: ...
def dublin_core_to_xml(dublin_core: dict[str, list[str]]) -> str: ...

# =============================================================================
# BIBFRAME Conversion (LOC Linked Data Format)
# =============================================================================

@final
class BibframeConfig:
    """Configuration for BIBFRAME conversion.

    Controls how MARC records are converted to BIBFRAME entities and how
    the resulting RDF graph is serialized.

    Examples:
        Default configuration::

            config = mrrc.BibframeConfig()

        Custom configuration::

            config = mrrc.BibframeConfig()
            config.set_base_uri("http://example.org/")
            config.set_output_format("turtle")
            config.set_authority_linking(True)
    """
    def __init__(self) -> None: ...
    def __repr__(self) -> str: ...
    def set_base_uri(self, uri: str) -> None:
        """Set the base URI for generated resources.

        When set, entities are given minted URIs like ``{base}/work/{id}``.
        When not set, blank nodes are used.
        """
        ...
    @property
    def base_uri(self) -> str | None:
        """Get the current base URI."""
        ...
    def set_output_format(self, format: str) -> None:
        """Set the output format stored on the config (default
        ``"jsonld"``). ``RdfGraph.serialize()`` takes its format as an
        argument and does not read this setting.

        Args:
            format: One of: "rdf-xml", "jsonld", "turtle", "ntriples"

        Raises:
            ValueError: If format is not recognized
        """
        ...
    @property
    def output_format(self) -> str:
        """Get the current output format."""
        ...
    def set_authority_linking(self, enabled: bool) -> None:
        """Set the authority linking flag (default False). The conversion
        does not read it."""
        ...
    @property
    def authority_linking(self) -> bool:
        """Get the current authority linking setting."""
        ...
    def set_include_bflc(self, enabled: bool) -> None:
        """Enable or disable BFLC extensions (default True)."""
        ...
    @property
    def include_bflc(self) -> bool:
        """Get the current BFLC extension setting."""
        ...
    def set_strict(self, enabled: bool) -> None:
        """Set the strict flag (default False). The conversion does not
        read it."""
        ...
    @property
    def strict(self) -> bool:
        """Get the current strict mode setting."""
        ...
    def set_fail_fast(self, enabled: bool) -> None:
        """Set the fail-fast flag (default False). The conversion does not
        read it."""
        ...
    @property
    def fail_fast(self) -> bool:
        """Get the current fail-fast setting."""
        ...

@final
class RdfGraph:
    """An RDF graph containing BIBFRAME triples.

    Wraps the RDF graph produced by MARC-to-BIBFRAME conversion
    and provides serialization to various RDF formats.

    Examples:
        ::

            record = mrrc.Record(leader=mrrc.Leader())
            config = mrrc.BibframeConfig()
            graph = mrrc.marc_to_bibframe(record, config)

            print(f"Graph has {len(graph)} triples")
            turtle = graph.serialize("turtle")
    """
    def __init__(self) -> None: ...
    def __repr__(self) -> str: ...
    def __len__(self) -> int:
        """Get the number of triples in the graph."""
        ...
    def is_empty(self) -> bool:
        """Check if the graph is empty."""
        ...
    def serialize(self, format: str) -> str:
        """Serialize the graph to a string in the specified format.

        Args:
            format: One of: "rdf-xml", "jsonld", "turtle", "ntriples"

        Returns:
            The serialized RDF as a string

        Raises:
            ValueError: If format is not recognized or serialization fails
        """
        ...
    @staticmethod
    def parse(data: str, format: str) -> RdfGraph:
        """Parse an RDF graph from a string.

        Args:
            data: The RDF data as a string
            format: One of: "rdf-xml", "jsonld", "turtle", "ntriples"

        Returns:
            A new RdfGraph instance

        Raises:
            ValueError: If format is not recognized or parsing fails
        """
        ...
    def triples(self) -> list[tuple[str, str, str]]:
        """Get all triples as a list of (subject, predicate, object) tuples."""
        ...

def marc_to_bibframe(record: Record, config: BibframeConfig) -> RdfGraph:
    """Convert a MARC record to a BIBFRAME RDF graph.

    Args:
        record: The MARC record to convert
        config: Configuration options for the conversion

    Returns:
        An RdfGraph containing the BIBFRAME representation
    """
    ...

def bibframe_to_marc(graph: RdfGraph) -> Record:
    """Convert a BIBFRAME RDF graph to a MARC record.

    Args:
        graph: The BIBFRAME RDF graph to convert

    Returns:
        A MARC Record representing the BIBFRAME data

    Raises:
        ValueError: If the graph cannot be converted
    """
    ...

# =============================================================================
# Parallel Processing Utilities
# =============================================================================

@final
class RecordBoundaryScanner:
    """Scanner for finding record boundaries in MARC data."""
    def __init__(self) -> None: ...
    def scan(self, data: bytes) -> list[tuple[int, int]]: ...
    def scan_limited(
        self, data: bytes, limit: int
    ) -> list[tuple[int, int]]: ...
    def count_records(self, data: bytes) -> int: ...
    def clear(self) -> None: ...
    def capacity(self) -> int: ...

@final
class ProducerConsumerPipeline:
    """Pipeline for parallel record processing.

    Create one with ``ProducerConsumerPipeline.from_file(path)``; the class
    has no constructor. A background thread reads and parses the file.
    ``next()`` blocks until a record is ready and returns None at the end of
    the file; ``try_next()`` returns None when no record is ready yet. The
    pipeline is also an iterator. Records are the extension's ``Record``;
    ``mrrc.ProducerConsumerPipeline`` wraps each one as an ``mrrc.Record``.

    Records are cut from the file as ``MARCReader`` cuts them and parsed in
    strict mode. A record that fails to parse raises the typed exception
    ``MARCReader`` raises for it in strict mode, with the same position,
    when the consumer reaches it, in file order, and the next call continues
    with the record after it. An error reading the file raises ``OSError``
    and ends the stream.
    """
    @staticmethod
    def from_file(
        path: str,
        buffer_size: int | None = None,
        channel_capacity: int | None = None,
    ) -> ProducerConsumerPipeline: ...
    def next(self) -> Record | None: ...
    def try_next(self) -> Record | None: ...
    def __iter__(self) -> ProducerConsumerPipeline: ...
    def __next__(self) -> Record: ...

def parse_batch_parallel(
    boundaries: list[tuple[int, int]],
    buffer: bytes | bytearray,
) -> list[Record]: ...
def parse_batch_parallel_limited(
    boundaries: list[tuple[int, int]],
    buffer: bytes | bytearray,
    limit: int,
) -> list[Record]: ...
