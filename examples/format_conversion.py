#!/usr/bin/env python3
"""
Format conversion examples (Python/pymarc-compatible API)

This example demonstrates how to convert MARC records to various
serialization formats using the mrrc Python wrapper:
- MARC-in-JSON (the JSON format pymarc reads and writes)
- MARCXML (Library of Congress MARC 21 XML)

These conversions are useful for:
- Data interchange with other systems
- Integration with web APIs (JSON)
- Search indexing (various formats)
"""

import io
import json
import sys
from pathlib import Path

# Add parent directory to path for imports
sys.path.insert(0, str(Path(__file__).parent.parent))

try:
    from mrrc import (
        Record, Field, Leader, JSONReader, JSONWriter, json_to_record,
    )
except ImportError:
    print("Error: mrrc not installed")
    print("Install with: pip install mrrc")
    sys.exit(1)


def create_sample_record():
    """Create a sample record for format conversion demonstrations."""
    leader = Leader()
    leader.record_type = 'a'
    leader.bibliographic_level = 'm'
    leader.character_coding = 'a'  # UTF-8
    
    record = Record(leader)
    
    # Control fields
    record.add_control_field('001', 'ocm12345678')
    record.add_control_field('008', '200101s2020    xxu|||||||||||||||||eng||')
    
    # Title
    title = Field('245', '1', '0')
    title.add_subfield('a', 'Rust systems programming /')
    title.add_subfield('c', 'Jane Smith and Bob Jones.')
    record.add_field(title)
    
    # Author
    author = Field('100', '1', ' ')
    author.add_subfield('a', 'Smith, Jane,')
    author.add_subfield('d', '1975-')
    author.add_subfield('e', 'author.')
    record.add_field(author)
    
    # Additional author
    contributor = Field('700', '1', ' ')
    contributor.add_subfield('a', 'Jones, Bob,')
    contributor.add_subfield('d', '1980-')
    contributor.add_subfield('e', 'author.')
    record.add_field(contributor)
    
    # Publication
    pub = Field('260', ' ', ' ')
    pub.add_subfield('a', 'San Francisco :')
    pub.add_subfield('b', 'O\'Reilly Media,')
    pub.add_subfield('c', '2020.')
    record.add_field(pub)
    
    # Physical description
    phys = Field('300', ' ', ' ')
    phys.add_subfield('a', 'xv, 450 pages ;')
    phys.add_subfield('c', '24 cm.')
    record.add_field(phys)
    
    # ISBN
    isbn = Field('020', ' ', ' ')
    isbn.add_subfield('a', '9781491927285')
    record.add_field(isbn)
    
    # Subjects
    for subject_text in [
        'Rust (Computer program language)',
        'Systems programming (Computer science)',
        'C (Computer program language)',
    ]:
        subject = Field('650', ' ', '0')
        subject.add_subfield('a', subject_text)
        record.add_field(subject)
    
    # Genre/form
    genre = Field('655', ' ', '7')
    genre.add_subfield('a', 'Handbooks and manuals.')
    genre.add_subfield('2', 'lcgft')
    record.add_field(genre)
    
    return record


def demonstrate_record_structure(record):
    """Show basic record information."""
    print("\n" + "=" * 70)
    print("ORIGINAL RECORD")
    print("=" * 70 + "\n")
    
    print(f"Title:           {record.title}")
    print(f"Author:          {record.author}")
    print(f"All Authors:     {', '.join(f['a'] for f in record.get_fields('100', '700') if 'a' in f)}")
    print(f"ISBN:            {', '.join(f['a'] for f in record.get_fields('020') if 'a' in f)}")
    print(f"Subjects:        {', '.join(f.format_field() for f in record.subjects[:2])}... ({len(record.subjects)} total)")

    pub = record.get_field('260')
    if pub:
        print(f"Published:       {pub['c']} by {pub['b']} in {pub['a']}")
    
    print()


def convert_to_json(record):
    """
    Convert record to MARC-in-JSON, the JSON format pymarc reads and writes.

    A record is an object with the leader and a list of fields. A control
    field maps its tag to its value; a data field maps its tag to its
    indicators and a list of one-key subfield objects, so subfield order
    and repeated subfield codes are kept.
    Useful for:
    - Data interchange with pymarc, ruby-marc, marc4j, and MARC::File::MiJ
    - API responses
    - Document storage (MongoDB, etc.)
    """
    print("=" * 70)
    print("1. MARC-IN-JSON FORMAT")
    print("=" * 70 + "\n")

    try:
        # as_json() returns json.dumps(record.as_dict()), as in pymarc;
        # keyword arguments go to json.dumps
        json_str = record.as_json()
        record_dict = record.as_dict()

        leader_str = record_dict['leader']
        print("Structure:")
        print(f"  Leader: record_type={leader_str[6]}, "
              f"bibliographic_level={leader_str[7]}")
        print(f"  Fields: {len(record_dict['fields'])} fields")
        print()

        print("Sample JSON output (first 300 chars):")
        print(f"  {json_str[:300]}...")
        print()

        print("One data field, indented:")
        title = next(f for f in record_dict['fields'] if '245' in f)
        for line in json.dumps(title, indent=2).splitlines():
            print(f"  {line}")
        print()

        # Count field types: a control field maps its tag to a string
        field_types = {}
        for field in record_dict['fields']:
            value = next(iter(field.values()))
            field_type = 'control' if isinstance(value, str) else 'data'
            field_types[field_type] = field_types.get(field_type, 0) + 1

        print("Field breakdown:")
        for field_type, count in field_types.items():
            print(f"  {field_type}: {count} field(s)")

    except Exception as e:
        print(f"Error: {e}")

    print()


def write_and_read_json_file(record):
    """
    Write records to a JSON file and read them back.

    JSONWriter writes a JSON array of MARC-in-JSON records, the same text
    pymarc's JSONWriter writes; JSONReader reads such an array, or a single
    record object, as pymarc's JSONReader does.
    """
    print("=" * 70)
    print("2. MARC-IN-JSON FILES (JSONWriter and JSONReader)")
    print("=" * 70 + "\n")

    try:
        second = Record(record.leader)
        second.add_control_field('001', 'test002')
        title2 = Field('245', '1', '0')
        title2.add_subfield('a', 'Python systems programming /')
        title2.add_subfield('c', 'Alice Brown.')
        second.add_field(title2)

        # A file opened in text mode; io.StringIO stands in for one here
        buffer = io.StringIO()
        writer = JSONWriter(buffer)
        writer.write(record)
        writer.write(second)
        writer.close(close_fh=False)  # writes the closing ]
        text = buffer.getvalue()

        print(f"Wrote {len(text)} chars: {text[:60]}...")
        print()

        print("Read back with JSONReader:")
        for index, restored in enumerate(JSONReader(text), start=1):
            print(f"  {index}. {restored['001'].data}: {restored.title}")

    except Exception as e:
        print(f"Error: {e}")

    print()


def convert_to_xml(record):
    """
    Convert record to MARCXML format.

    MARCXML is the standard XML representation for MARC records.
    Useful for:
    - XML-based processing pipelines
    - XSLT transformations
    - Document management systems
    - Web service integration
    """
    print("=" * 70)
    print("3. MARCXML FORMAT")
    print("=" * 70 + "\n")
    
    try:
        xml_str = record.to_xml()
        
        print("Structure (first 500 chars):")
        print(f"  {xml_str[:500]}...")
        print()
        
        # Count elements
        import xml.etree.ElementTree as ET
        root = ET.fromstring(xml_str)
        
        # Count different element types
        element_counts = {}
        for elem in root.iter():
            tag = elem.tag.split('}')[-1]  # Remove namespace
            element_counts[tag] = element_counts.get(tag, 0) + 1
        
        print("MARCXML structure breakdown:")
        for tag in sorted(element_counts.keys()):
            print(f"  <{tag}>: {element_counts[tag]} element(s)")
        
        print()
        print("Use cases:")
        print("  - XML processing pipelines (XSLT, XPath)")
        print("  - Document management systems")
        print("  - Data warehousing")
        print("  - LOC tools and services")
        
    except Exception as e:
        print(f"Error: {e}")
    
    print()


def round_trip_conversion(record):
    """
    Demonstrate round-trip conversion (JSON → Record → JSON).
    
    Shows that conversions preserve data fidelity.
    """
    print("=" * 70)
    print("4. ROUND-TRIP CONVERSION (Fidelity Check)")
    print("=" * 70 + "\n")
    
    try:
        # Convert to JSON
        json1 = record.as_json()
        
        # Convert back to a Record
        record2 = json_to_record(json1)
        
        # Convert again to compare
        json2 = record2.as_json()
        
        # Compare
        match = json1 == json2
        print(f"Original JSON → Record → JSON: {'✓ Match' if match else '✗ Differs'}")
        print(f"  Original size: {len(json1)} chars")
        print(f"  Round-trip size: {len(json2)} chars")
        print(f"  ISO 2709 bytes match: {record.as_marc() == record2.as_marc()}")
        print()
        
        # Verify field counts
        original_title = record.title
        restored_title = record2.title
        
        print(f"Fidelity verification:")
        print(f"  Title match: {original_title == restored_title}")
        print(f"  Author match: {record.author == record2.author}")
        print(f"  Subject count: {len(record.subjects)} → {len(record2.subjects)}")
        
    except Exception as e:
        print(f"Round-trip conversion failed: {e}")
    
    print()


def comparison_table():
    """Show a comparison of different formats."""
    print("=" * 70)
    print("FORMAT COMPARISON")
    print("=" * 70 + "\n")
    
    print("""
FORMAT       | NATIVE | SIZE    | USE CASE
─────────────┼────────┼─────────┼──────────────────────────────────
MARC-in-JSON | Common | Medium  | API responses, document stores
MARCXML      | Std    | Large   | XML pipelines, XSLT transforms
ISO 2709     | Binary | Small   | Archive storage, interchange
─────────────┼────────┼─────────┼──────────────────────────────────

MARC-in-JSON:
  Pros: Language-neutral, easy to parse, keeps subfield order and
        repeated subfield codes; read and written by pymarc, ruby-marc,
        marc4j, and MARC::File::MiJ
  Cons: Larger than binary
  
MARCXML:
  Pros: Standard format, XSLT support, widely supported
  Cons: Larger file size, slower parsing

ISO 2709:
  Pros: Compact binary, original MARC format
  Cons: Binary (not human-readable), requires MARC parser
    """)
    print()


def main():
    """Main example runner."""
    
    print("\n" + "=" * 70)
    print("MRRC: Format Conversion Examples (Python/pymarc-compatible)")
    print("=" * 70)
    
    # Create sample record
    record = create_sample_record()
    
    # Show original
    demonstrate_record_structure(record)
    
    # Show all conversions
    convert_to_json(record)
    write_and_read_json_file(record)
    convert_to_xml(record)
    round_trip_conversion(record)
    comparison_table()
    
    print("=" * 70)
    print("RECOMMENDATIONS")
    print("=" * 70)
    print("""
CHOOSE YOUR FORMAT BASED ON YOUR USE CASE:

1. Archival/Storage:
   → ISO 2709 binary (most compact, original format)

2. Web APIs / JSON Services:
   → MARC-in-JSON (record.as_json(), JSONWriter)

3. XML Processing / XSLT:
   → MARCXML (standard, tool support)

4. Linked Data / RDF:
   → BIBFRAME (mrrc.marc_to_bibframe)

MIGRATION FROM PYMARC:
pymarc's record.as_json(), record.as_dict(), record.as_marc(),
JSONReader, and JSONWriter work the same way in mrrc. record.to_xml()
is an mrrc method.
    """)
    print()


if __name__ == '__main__':
    main()
