//! Field order: records keep their fields in the order they are read or
//! added, every reader keeps the input order, and every writer writes the
//! record's order (MARCXML writes control fields first, as its schema
//! requires).

use mrrc::{
    AuthorityMarcReader, AuthorityMarcWriter, AuthorityRecord, ControlField, Field,
    HoldingsMarcReader, HoldingsMarcWriter, HoldingsRecord, Leader, MarcReader, MarcWriter, Record,
    VariableField, marcjson, marcxml,
};
use std::io::Cursor;

fn leader(record_type: char) -> Leader {
    let mut leader = Leader::from_bytes(b"00000nam a2200000 i 4500").expect("valid leader");
    leader.record_type = record_type;
    leader
}

fn field(tag: &str, subfields: &[(char, &str)]) -> Field {
    let mut field = Field::new(tag, ' ', ' ');
    for (code, value) in subfields {
        field.add_subfield_str(*code, value);
    }
    field
}

fn tags(fields: &[VariableField]) -> Vec<&str> {
    fields.iter().map(|field| field.tag().as_str()).collect()
}

/// Directory tags of an ISO 2709 record, in directory order.
fn directory_tags(bytes: &[u8]) -> Vec<&str> {
    let base: usize = std::str::from_utf8(&bytes[12..17])
        .expect("ASCII base address")
        .parse()
        .expect("numeric base address");
    bytes[24..base - 1]
        .chunks_exact(12)
        .map(|entry| std::str::from_utf8(&entry[..3]).expect("ASCII tag"))
        .collect()
}

fn write_bib(record: &Record) -> Vec<u8> {
    let mut bytes = Vec::new();
    MarcWriter::new(&mut bytes)
        .write_record(record)
        .expect("write");
    bytes
}

fn read_bib(bytes: &[u8]) -> Record {
    MarcReader::new(Cursor::new(bytes))
        .read_record()
        .expect("read")
        .expect("one record")
}

/// A UNIMARC record whose 4XX and 7XX fields alternate, paired by `$9`.
fn unimarc_pairs() -> Record {
    let mut record = Record::new(leader('a'));
    record.add_control_field("001", "FRBNF123");
    record.add_field(field("200", &[('a', "Title")]));
    record.add_field(field("423", &[('9', "1"), ('t', "First work")]));
    record.add_field(field("701", &[('9', "1"), ('a', "First author")]));
    record.add_field(field("423", &[('9', "2"), ('t', "Second work")]));
    record.add_field(field("701", &[('9', "2"), ('a', "Second author")]));
    record
}

#[test]
fn interleaved_tags_survive_iso2709_round_trip() {
    let record = unimarc_pairs();
    let expected = ["001", "200", "423", "701", "423", "701"];
    assert_eq!(tags(record.fields()), expected);

    let bytes = write_bib(&record);
    assert_eq!(directory_tags(&bytes), expected);

    let parsed = read_bib(&bytes);
    assert_eq!(tags(parsed.fields()), expected);
    let links: Vec<&str> = parsed
        .data_fields()
        .filter_map(|field| field.get_subfield('9'))
        .collect();
    assert_eq!(links, ["1", "1", "2", "2"]);

    assert_eq!(write_bib(&parsed), bytes);
}

#[test]
fn interleaved_tags_survive_marcjson_round_trip() {
    let record = unimarc_pairs();
    let json = marcjson::record_to_marcjson(&record).expect("serialize");
    let parsed = marcjson::marcjson_to_record(&json).expect("parse");
    assert_eq!(parsed.fields(), record.fields());
}

#[test]
fn interleaved_tags_survive_json_round_trip() {
    let record = unimarc_pairs();
    let json = mrrc::json::record_to_json(&record).expect("serialize");
    let parsed = mrrc::json::json_to_record(&json).expect("parse");
    assert_eq!(parsed.fields(), record.fields());
}

#[test]
fn marcxml_writes_control_fields_first_and_keeps_data_field_order() {
    let mut record = Record::new(leader('a'));
    record.add_field(field("650", &[('a', "First subject")]));
    record.add_control_field("001", "id1");
    record.add_field(field("245", &[('a', "Title")]));
    record.add_field(field("650", &[('a', "Second subject")]));
    record.add_control_field("005", "20240101000000.0");

    let xml = marcxml::record_to_marcxml(&record).expect("serialize");
    let parsed = marcxml::marcxml_to_record(&xml).expect("parse");
    assert_eq!(tags(parsed.fields()), ["001", "005", "650", "245", "650"]);
}

#[test]
fn marcxml_reader_keeps_document_order() {
    let xml = r#"<record xmlns="http://www.loc.gov/MARC21/slim">
  <leader>00000nam a2200000 i 4500</leader>
  <datafield tag="650" ind1=" " ind2="0"><subfield code="a">First</subfield></datafield>
  <controlfield tag="001">id1</controlfield>
  <datafield tag="245" ind1="1" ind2="0"><subfield code="a">Title</subfield></datafield>
  <datafield tag="650" ind1=" " ind2="0"><subfield code="a">Second</subfield></datafield>
</record>"#;
    let parsed = marcxml::marcxml_to_record(xml).expect("parse");
    assert_eq!(tags(parsed.fields()), ["650", "001", "245", "650"]);
}

#[test]
fn writer_keeps_control_fields_tagged_010_and_above() {
    let mut record = Record::new(leader('a'));
    record.add_control_field("001", "id1");
    record.add_field(field("245", &[('a', "Title")]));
    record.add_control_field("035", "(OCoLC)123");

    let bytes = write_bib(&record);
    assert_eq!(directory_tags(&bytes), ["001", "245", "035"]);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("(OCoLC)123\u{1e}"));
}

#[test]
fn authority_reader_keeps_interleaved_order() {
    let mut record = AuthorityRecord::new(leader('z'));
    record.add_control_field("001", "n79021164");
    record.add_field(field("100", &[('a', "Twain, Mark")]));
    record.add_field(field("400", &[('a', "Clemens, Samuel")]));
    record.add_field(field("500", &[('a', "Snodgrass, Quintus Curtius")]));
    record.add_field(field("400", &[('a', "Conte, Louis de")]));
    record.add_field(field("670", &[('a', "Source one")]));
    record.add_field(field("500", &[('a', "Clemens, Olivia")]));
    let expected = ["001", "100", "400", "500", "400", "670", "500"];

    let mut bytes = Vec::new();
    AuthorityMarcWriter::new(&mut bytes)
        .write_record(&record)
        .expect("write");
    assert_eq!(directory_tags(&bytes), expected);

    let parsed = AuthorityMarcReader::new(Cursor::new(&bytes))
        .read_record()
        .expect("read")
        .expect("one record");
    assert_eq!(tags(parsed.fields()), expected);
    let see_from: Vec<&str> = parsed
        .see_from_tracings()
        .filter_map(|field| field.get_subfield('a'))
        .collect();
    assert_eq!(see_from, ["Clemens, Samuel", "Conte, Louis de"]);
    assert_eq!(
        parsed.heading().and_then(|field| field.get_subfield('a')),
        Some("Twain, Mark")
    );
}

#[test]
fn holdings_reader_keeps_interleaved_order() {
    let mut record = HoldingsRecord::new(leader('y'));
    record.add_control_field("001", "h1");
    record.add_field(field("852", &[('b', "Main")]));
    record.add_field(field("863", &[('8', "1.1"), ('a', "1")]));
    record.add_field(field("866", &[('a', "v.1-10")]));
    record.add_field(field("852", &[('b', "Annex")]));
    record.add_field(field("863", &[('8', "2.1"), ('a', "2")]));
    let expected = ["001", "852", "863", "866", "852", "863"];

    let mut bytes = Vec::new();
    HoldingsMarcWriter::new(&mut bytes)
        .write_record(&record)
        .expect("write");
    assert_eq!(directory_tags(&bytes), expected);

    let parsed = HoldingsMarcReader::new(Cursor::new(&bytes))
        .read_record()
        .expect("read")
        .expect("one record");
    assert_eq!(tags(parsed.fields()), expected);
    let locations: Vec<&str> = parsed
        .locations()
        .filter_map(|field| field.get_subfield('b'))
        .collect();
    assert_eq!(locations, ["Main", "Annex"]);
}

#[test]
fn lookups_return_fields_in_record_order() {
    let mut record = Record::new(leader('a'));
    record.add_field(field("700", &[('a', "Second added")]));
    record.add_field(field("650", &[('a', "Topic")]));
    record.add_field(field("600", &[('a', "Person")]));
    record.add_field(field("700", &[('a', "Third added")]));
    record.add_field(field("651", &[('a', "Place")]));

    let added: Vec<&str> = record
        .get_fields("700")
        .filter_map(|field| field.get_subfield('a'))
        .collect();
    assert_eq!(added, ["Second added", "Third added"]);
    assert_eq!(
        record
            .get_field("700")
            .and_then(|field| field.get_subfield('a')),
        Some("Second added")
    );

    let subjects: Vec<&str> = record
        .fields_in_range("600", "699")
        .map(|field| field.tag.as_str())
        .collect();
    assert_eq!(subjects, ["650", "600", "651"]);
}

#[test]
fn add_ordered_field_places_fields_as_pymarc_does() {
    let mut record = Record::new(leader('a'));
    record.add_control_field("001", "id1");
    record.add_control_field("008", "fixed");
    record.add_field(field("245", &[]));
    record.add_field(field("650", &[]));
    record.add_field(field("100", &[]));

    // Before the first field whose tag sorts after it: 650 here, since the
    // out-of-order 100 after it is never reached.
    assert_eq!(record.add_ordered_field(field("500", &[])), 3);
    // A control field takes part in the same comparison.
    assert_eq!(
        record.add_ordered_field(ControlField::new("005", "20240101")),
        1
    );
    // Equal tags go after the existing ones.
    assert_eq!(
        record.add_ordered_field(field("245", &[('a', "Second")])),
        4
    );
    // Nothing sorts after 900, so it goes at the end.
    assert_eq!(record.add_ordered_field(field("900", &[])), 8);
    // A tag that is not all digits goes at the end.
    assert_eq!(record.add_ordered_field(field("ABC", &[])), 9);
    // A numeric tag goes before the first tag that is not all digits.
    assert_eq!(record.add_ordered_field(field("950", &[])), 9);

    assert_eq!(
        tags(record.fields()),
        [
            "001", "005", "008", "245", "245", "500", "650", "100", "900", "950", "ABC"
        ]
    );
}

#[test]
fn add_grouped_field_places_fields_as_pymarc_does() {
    let mut record = Record::new(leader('a'));
    record.add_field(field("100", &[]));
    record.add_field(field("650", &[]));
    record.add_field(field("600", &[]));
    record.add_field(field("700", &[]));

    // Before the first field whose tag's first digit is greater: 700.
    assert_eq!(record.add_grouped_field(field("651", &[])), 3);
    assert_eq!(record.add_grouped_field(field("245", &[])), 1);
    assert_eq!(record.add_grouped_field(field("880", &[])), 6);

    assert_eq!(
        tags(record.fields()),
        ["100", "245", "650", "600", "651", "700", "880"]
    );
}

#[test]
fn insert_and_remove_by_position() {
    let mut record = unimarc_pairs();
    record.insert_field(2, field("300", &[('a', "1 vol.")]));
    assert_eq!(
        tags(record.fields()),
        ["001", "200", "300", "423", "701", "423", "701"]
    );

    let removed = record.remove_field(3);
    assert_eq!(removed.tag(), "423");
    assert_eq!(
        removed.as_data().and_then(|field| field.get_subfield('9')),
        Some("1")
    );
    assert_eq!(
        tags(record.fields()),
        ["001", "200", "300", "701", "423", "701"]
    );

    let removed = record.remove_fields_by_tag("701");
    assert_eq!(removed.len(), 2);
    assert_eq!(tags(record.fields()), ["001", "200", "300", "423"]);
}
