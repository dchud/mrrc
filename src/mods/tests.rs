//! Unit tests for MODS conversion.

use super::*;
use crate::Leader;
use crate::record::{Field, Record};

fn make_test_leader() -> Leader {
    Leader {
        record_length: 1000,
        record_status: 'n',
        record_type: 'a',
        bibliographic_level: 'm',
        control_record_type: ' ',
        character_coding: 'a',
        indicator_count: 2,
        subfield_code_count: 2,
        data_base_address: 100,
        encoding_level: ' ',
        cataloging_form: 'a',
        multipart_level: ' ',
        reserved: "4500".to_string(),
    }
}

#[test]
fn test_basic_mods_structure() {
    let record = Record::new(make_test_leader());
    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");

    assert!(mods.contains("<?xml"));
    assert!(mods.contains("<mods"));
    assert!(mods.contains("</mods>"));
}

#[test]
fn test_title_extraction() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("245", '1', '0');
    field.add_subfield('a', "Test Title".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:title>Test Title</mods:title>"));
}

#[test]
fn test_title_with_subtitle() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("245", '1', '0');
    field.add_subfield('a', "Main Title".to_string());
    field.add_subfield('b', "Subtitle".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:title>Main Title</mods:title>"));
    assert!(mods.contains("<mods:subTitle>Subtitle</mods:subTitle>"));
}

#[test]
fn test_personal_name() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("100", '1', ' ');
    field.add_subfield('a', "Smith, John".to_string());
    field.add_subfield('d', "1920-2000".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:name type=\"personal\" usage=\"primary\">"));
    assert!(mods.contains("Smith, John"));
    assert!(mods.contains("1920-2000"));
}

#[test]
fn test_corporate_name() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("110", '2', ' ');
    field.add_subfield('a', "Library of Congress".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:name type=\"corporate\" usage=\"primary\">"));
    assert!(mods.contains("Library of Congress"));
}

#[test]
fn test_origin_info() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("260", ' ', ' ');
    field.add_subfield('a', "New York :".to_string());
    field.add_subfield('b', "Penguin Books,".to_string());
    field.add_subfield('c', "2020.".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:originInfo>"));
    assert!(mods.contains("New York"));
    assert!(mods.contains("Penguin Books"));
    assert!(mods.contains("2020"));
}

#[test]
fn test_physical_description() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("300", ' ', ' ');
    field.add_subfield('a', "300 pages :".to_string());
    field.add_subfield('b', "illustrations ;".to_string());
    field.add_subfield('c', "24 cm".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:physicalDescription>"));
    // The mapping joins $a, $b, and $c into one extent.
    assert!(mods.contains("<mods:extent>300 pages : illustrations ; 24 cm</mods:extent>"));
}

#[test]
fn test_subject_topical() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("650", ' ', '0');
    field.add_subfield('a', "Science Fiction".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:subject authority=\"lcsh\">"));
    assert!(mods.contains("<mods:topic>Science Fiction</mods:topic>"));
}

#[test]
fn test_subject_geographic() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("651", ' ', '0');
    field.add_subfield('a', "United States".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:subject authority=\"lcsh\">"));
    assert!(mods.contains("<mods:geographic>United States</mods:geographic>"));
}

#[test]
fn test_isbn() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("020", ' ', ' ');
    field.add_subfield('a', "9780142424346".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:identifier type=\"isbn\">9780142424346</mods:identifier>"));
}

#[test]
fn test_xml_escaping() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("245", '1', '0');
    field.add_subfield('a', "Title with <brackets> & ampersand".to_string());
    record.add_field(field);

    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("&lt;"));
    assert!(mods.contains("&gt;"));
    assert!(mods.contains("&amp;"));
}

#[test]
fn test_type_of_resource() {
    let record = Record::new(make_test_leader());
    let mods = record_to_mods_xml(&record).expect("Failed to generate MODS");
    assert!(mods.contains("<mods:typeOfResource>text</mods:typeOfResource>"));
}

// -----------------------------------------------------------------------
// MODS parsing tests
// -----------------------------------------------------------------------

#[test]
fn test_mods_parse_unprefixed() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo><title>Test Title</title></titleInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("245").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Test Title"));
}

#[test]
fn test_mods_parse_prefixed() {
    let xml = r#"<mods:mods xmlns:mods="http://www.loc.gov/mods/v3">
        <mods:titleInfo><mods:title>Prefixed Title</mods:title></mods:titleInfo>
    </mods:mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("245").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Prefixed Title"));
}

#[test]
fn test_mods_parse_title_info() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo><title>Main Title</title></titleInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("245").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Main Title"));
}

#[test]
fn test_mods_parse_title_with_subtitle() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo>
            <title>Main Title</title>
            <subTitle>A Subtitle</subTitle>
        </titleInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("245").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Main Title"));
    assert_eq!(fields[0].get_subfield('b'), Some("A Subtitle"));
}

#[test]
fn test_mods_parse_alternative_title() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo type="alternative">
            <title>Alt Title</title>
        </titleInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("246").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Alt Title"));
}

#[test]
fn test_mods_parse_personal_name() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <name type="personal">
            <namePart>Smith, John</namePart>
            <namePart type="date">1920-2000</namePart>
            <role><roleTerm>creator</roleTerm></role>
        </name>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("100").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Smith, John"));
    assert_eq!(fields[0].get_subfield('d'), Some("1920-2000"));
    assert_eq!(fields[0].get_subfield('e'), Some("creator"));
}

#[test]
fn test_mods_parse_corporate_name() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <name type="corporate">
            <namePart>Library of Congress</namePart>
            <role><roleTerm>creator</roleTerm></role>
        </name>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("110").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Library of Congress"));
}

#[test]
fn test_mods_parse_multiple_names() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <name type="personal">
            <namePart>Smith, Jane</namePart>
            <role><roleTerm>creator</roleTerm></role>
        </name>
        <name type="personal">
            <namePart>Jones, Bob</namePart>
            <role><roleTerm>author</roleTerm></role>
        </name>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    // First creator goes to 100
    let fields_100 = record.get_fields("100").collect::<Vec<_>>();
    assert_eq!(fields_100[0].get_subfield('a'), Some("Smith, Jane"));
    // Second name goes to 700 (100 already taken)
    let fields_700 = record.get_fields("700").collect::<Vec<_>>();
    assert_eq!(fields_700[0].get_subfield('a'), Some("Jones, Bob"));
}

#[test]
fn test_mods_parse_type_of_resource() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <typeOfResource>text</typeOfResource>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    assert_eq!(record.leader.record_type, 'a');

    let xml2 = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <typeOfResource>cartographic</typeOfResource>
    </mods>"#;
    let record2 = mods_xml_to_record(xml2).unwrap();
    assert_eq!(record2.leader.record_type, 'e');

    let xml3 = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <typeOfResource>sound recording</typeOfResource>
    </mods>"#;
    let record3 = mods_xml_to_record(xml3).unwrap();
    assert_eq!(record3.leader.record_type, 'i');
}

#[test]
fn test_mods_parse_origin_info() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <originInfo>
            <place><placeTerm>New York</placeTerm></place>
            <publisher>Penguin Books</publisher>
            <dateIssued>2020</dateIssued>
        </originInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("260").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("New York"));
    assert_eq!(fields[0].get_subfield('b'), Some("Penguin Books"));
    assert_eq!(fields[0].get_subfield('c'), Some("2020"));
}

#[test]
fn test_mods_parse_physical_description() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <physicalDescription>
            <extent>300 pages : illustrations ; 24 cm</extent>
            <form authority="marcform">print</form>
            <form>Remote-sensing image</form>
            <form type="carrier" authority="rdacarrier">volume</form>
        </physicalDescription>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let extent = record.get_field("300").unwrap();
    assert_eq!(
        extent.get_subfield('a'),
        Some("300 pages : illustrations ; 24 cm")
    );
    let form = record.get_field("256").unwrap();
    assert_eq!(form.get_subfield('a'), Some("Remote-sensing image"));
    let carrier = record.get_field("338").unwrap();
    assert_eq!(carrier.get_subfield('a'), Some("volume"));
    assert_eq!(carrier.get_subfield('2'), Some("rdacarrier"));
}

#[test]
fn test_mods_parse_abstract() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <abstract>This is a test abstract.</abstract>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("520").collect::<Vec<_>>();
    assert_eq!(
        fields[0].get_subfield('a'),
        Some("This is a test abstract.")
    );
}

#[test]
fn test_mods_parse_note() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <note>A general note.</note>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("500").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("A general note."));
}

#[test]
fn test_mods_parse_subject_topic() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <subject><topic>Rust programming</topic></subject>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("650").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Rust programming"));
}

#[test]
fn test_mods_parse_subject_geographic() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <subject><geographic>United States</geographic></subject>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("651").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("United States"));
}

#[test]
fn test_mods_parse_identifiers() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <identifier type="isbn">9780142424346</identifier>
        <identifier type="issn">0028-0836</identifier>
        <identifier type="lccn">2020012345</identifier>
        <identifier type="local">ocm12345</identifier>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();

    let isbn = record.get_fields("020").collect::<Vec<_>>();
    assert_eq!(isbn[0].get_subfield('a'), Some("9780142424346"));

    let issn = record.get_fields("022").collect::<Vec<_>>();
    assert_eq!(issn[0].get_subfield('a'), Some("0028-0836"));

    let lccn = record.get_fields("010").collect::<Vec<_>>();
    assert_eq!(lccn[0].get_subfield('a'), Some("2020012345"));

    assert_eq!(record.get_control_field("001"), Some("ocm12345"));
}

#[test]
fn test_mods_parse_language() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <language>
            <languageTerm type="code" authority="iso639-2b">eng</languageTerm>
        </language>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("041").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("eng"));
}

#[test]
fn test_mods_parse_genre() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <genre>Handbooks and manuals</genre>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("655").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Handbooks and manuals"));
}

#[test]
fn test_mods_parse_classification() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <classification authority="lcc">QA76.73</classification>
        <classification authority="ddc">005.133</classification>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();

    let lcc = record.get_fields("050").collect::<Vec<_>>();
    assert_eq!(lcc[0].get_subfield('a'), Some("QA76.73"));

    let ddc = record.get_fields("082").collect::<Vec<_>>();
    assert_eq!(ddc[0].get_subfield('a'), Some("005.133"));
}

#[test]
fn test_mods_parse_location_url() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <location>
            <url>https://example.com/resource</url>
        </location>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("856").collect::<Vec<_>>();
    assert_eq!(
        fields[0].get_subfield('u'),
        Some("https://example.com/resource")
    );
}

#[test]
fn test_mods_parse_related_item() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <relatedItem type="host">
            <titleInfo><title>Host Journal</title></titleInfo>
        </relatedItem>
        <relatedItem type="series">
            <titleInfo><title>Book Series</title></titleInfo>
        </relatedItem>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();

    let host = record.get_fields("773").collect::<Vec<_>>();
    assert_eq!(host[0].get_subfield('t'), Some("Host Journal"));

    let series = record.get_fields("830").collect::<Vec<_>>();
    assert_eq!(series[0].get_subfield('a'), Some("Book Series"));
}

#[test]
fn test_mods_parse_record_info() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <recordInfo>
            <recordIdentifier source="OCoLC">12345678</recordIdentifier>
            <recordContentSource>DLC</recordContentSource>
        </recordInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    assert_eq!(record.get_control_field("001"), Some("12345678"));
    assert_eq!(record.get_control_field("003"), Some("OCoLC"));
    let fields_040 = record.get_fields("040").collect::<Vec<_>>();
    assert_eq!(fields_040[0].get_subfield('a'), Some("DLC"));
}

#[test]
fn test_mods_parse_access_condition() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <accessCondition type="restriction on access">Restricted</accessCondition>
        <accessCondition type="use and reproduction">Public domain</accessCondition>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();

    let f506 = record.get_fields("506").collect::<Vec<_>>();
    assert_eq!(f506[0].get_subfield('a'), Some("Restricted"));

    let f540 = record.get_fields("540").collect::<Vec<_>>();
    assert_eq!(f540[0].get_subfield('a'), Some("Public domain"));
}

#[test]
fn test_mods_parse_table_of_contents() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <tableOfContents>Chapter 1 -- Chapter 2</tableOfContents>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("505").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Chapter 1 -- Chapter 2"));
}

#[test]
fn test_mods_parse_target_audience() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <targetAudience>General</targetAudience>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("521").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("General"));
}

#[test]
fn test_mods_parse_empty_elements() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo><title></title></titleInfo>
        <abstract></abstract>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    // Empty elements should not produce fields
    assert!(record.get_field("245").is_none());
    assert!(record.get_field("520").is_none());
}

#[test]
fn test_mods_parse_xml_entities() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <titleInfo><title>Title &amp; More &lt;stuff&gt;</title></titleInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let fields = record.get_fields("245").collect::<Vec<_>>();
    assert_eq!(fields[0].get_subfield('a'), Some("Title & More <stuff>"));
}

#[test]
fn test_mods_collection_parse() {
    let xml = r#"<modsCollection xmlns="http://www.loc.gov/mods/v3">
        <mods>
            <titleInfo><title>First Record</title></titleInfo>
        </mods>
        <mods>
            <titleInfo><title>Second Record</title></titleInfo>
        </mods>
    </modsCollection>"#;
    let records = mods_xml_to_records(xml).unwrap();
    assert_eq!(records.len(), 2);

    let f1 = records[0].get_fields("245").collect::<Vec<_>>();
    assert_eq!(f1[0].get_subfield('a'), Some("First Record"));

    let f2 = records[1].get_fields("245").collect::<Vec<_>>();
    assert_eq!(f2[0].get_subfield('a'), Some("Second Record"));
}

#[test]
fn test_mods_roundtrip() {
    // Build a MARC record, write to MODS, read back
    let mut record = Record::new(make_test_leader());
    record.add_control_field("001", "test123");

    let mut f245 = Field::new("245", '1', '0');
    f245.add_subfield('a', "Test Title".to_string());
    f245.add_subfield('b', "A Subtitle".to_string());
    record.add_field(f245);

    let mut f100 = Field::new("100", '1', ' ');
    f100.add_subfield('a', "Smith, Jane".to_string());
    record.add_field(f100);

    let mut f260 = Field::new("260", ' ', ' ');
    f260.add_subfield('a', "New York :".to_string());
    f260.add_subfield('b', "Penguin,".to_string());
    f260.add_subfield('c', "2020.".to_string());
    record.add_field(f260);

    let mut f020 = Field::new("020", ' ', ' ');
    f020.add_subfield('a', "9780142424346".to_string());
    record.add_field(f020);

    let mut f650 = Field::new("650", ' ', '0');
    f650.add_subfield('a', "Rust programming".to_string());
    record.add_field(f650);

    // Write to MODS
    let mods_xml = record_to_mods_xml(&record).unwrap();

    // Parse back
    let restored = mods_xml_to_record(&mods_xml).unwrap();

    // Verify key fields roundtripped
    let title = restored.get_fields("245").collect::<Vec<_>>();
    assert_eq!(title[0].get_subfield('a'), Some("Test Title"));
    assert_eq!(title[0].get_subfield('b'), Some("A Subtitle"));

    let name = restored.get_fields("100").collect::<Vec<_>>();
    assert_eq!(name[0].get_subfield('a'), Some("Smith, Jane"));

    // The mapping strips trailing ISBD punctuation from place, publisher,
    // and date.
    let pub_info = restored.get_fields("260").collect::<Vec<_>>();
    assert_eq!(pub_info[0].get_subfield('a'), Some("New York"));
    assert_eq!(pub_info[0].get_subfield('b'), Some("Penguin"));
    assert_eq!(pub_info[0].get_subfield('c'), Some("2020"));

    let isbn = restored.get_fields("020").collect::<Vec<_>>();
    assert_eq!(isbn[0].get_subfield('a'), Some("9780142424346"));

    let subj = restored.get_fields("650").collect::<Vec<_>>();
    assert_eq!(subj[0].get_subfield('a'), Some("Rust programming"));

    // Control number roundtrips via identifier type="local"
    assert_eq!(restored.get_control_field("001"), Some("test123"));
}

/// Write `record` to MODS, read it back, and return the data-field
/// tags with their subfields.
fn mods_roundtrip_fields(record: &Record) -> Vec<(String, Vec<(char, String)>)> {
    let xml = record_to_mods_xml(record).unwrap();
    let restored = mods_xml_to_record(&xml).unwrap();
    restored
        .data_fields()
        .map(|f| {
            (
                f.tag.to_string(),
                f.subfields
                    .iter()
                    .map(|sf| (sf.code, sf.value.clone()))
                    .collect(),
            )
        })
        .collect()
}

fn name_field(tag: &str, ind1: char, subfields: &[(char, &str)]) -> Field {
    let mut field = Field::new(tag, ind1, ' ');
    for (code, value) in subfields {
        field.add_subfield(*code, (*value).to_string());
    }
    field
}

fn name_tags(fields: &[(String, Vec<(char, String)>)]) -> Vec<&str> {
    fields
        .iter()
        .map(|(tag, _)| tag.as_str())
        .filter(|tag| matches!(&tag[..1], "1" | "7"))
        .collect()
}

#[test]
fn test_mods_roundtrip_main_entry_keeps_tag() {
    let cases: [(&str, char, &[(char, &str)]); 6] = [
        ("100", '1', &[('a', "Smith, Jane,"), ('d', "1950-")]),
        ("100", '1', &[('a', "Smith, Jane,"), ('e', "author")]),
        ("110", '2', &[('a', "Library of Congress.")]),
        (
            "110",
            '2',
            &[('a', "Library of Congress."), ('e', "issuing body")],
        ),
        ("111", '2', &[('a', "Symposium on Rust")]),
        ("111", '2', &[('a', "Symposium on Rust"), ('j', "author")]),
    ];
    for (tag, ind1, subfields) in cases {
        let mut record = Record::new(make_test_leader());
        record.add_field(name_field(tag, ind1, subfields));
        let mut f245 = Field::new("245", '1', '0');
        f245.add_subfield('a', "Title".to_string());
        record.add_field(f245);

        let fields = mods_roundtrip_fields(&record);
        let expected: Vec<(char, String)> = subfields
            .iter()
            .map(|(code, value)| (*code, (*value).to_string()))
            .collect();
        assert!(
            fields.contains(&(tag.to_string(), expected)),
            "{tag} {subfields:?} did not round-trip: {fields:?}",
        );
        assert_eq!(name_tags(&fields), vec![tag]);
    }
}

#[test]
fn test_mods_conference_name_parts_join_in_one_name_part() {
    // The mapping writes 111 $a $c $d $e $n $q as one namePart, so they
    // come back as one $a.
    let mut record = Record::new(make_test_leader());
    record.add_field(name_field(
        "111",
        '2',
        &[
            ('a', "Symposium on Rust"),
            ('d', "(2024 :"),
            ('c', "Boston)"),
        ],
    ));
    let fields = mods_roundtrip_fields(&record);
    assert!(fields.contains(&(
        "111".to_string(),
        vec![('a', "Symposium on Rust (2024 : Boston)".to_string())]
    )));
}

#[test]
fn test_mods_roundtrip_main_and_added_entries_keep_tags() {
    let mut record = Record::new(make_test_leader());
    record.add_field(name_field(
        "100",
        '1',
        &[('a', "Smith, Jane,"), ('e', "author")],
    ));
    record.add_field(name_field(
        "700",
        '1',
        &[('a', "Jones, Bob,"), ('e', "creator")],
    ));
    record.add_field(name_field("710", '2', &[('a', "University Press")]));
    record.add_field(name_field(
        "711",
        '2',
        &[('a', "Rust Conference"), ('j', "host")],
    ));

    let fields = mods_roundtrip_fields(&record);
    assert_eq!(name_tags(&fields), vec!["100", "700", "710", "711"]);
    assert!(fields.contains(&(
        "711".to_string(),
        vec![
            ('a', "Rust Conference".to_string()),
            ('j', "host".to_string())
        ]
    )));
}

#[test]
fn test_mods_roundtrip_added_entries_without_main_entry() {
    let mut record = Record::new(make_test_leader());
    record.add_field(name_field("700", '1', &[('a', "Jones, Bob")]));
    record.add_field(name_field("710", '2', &[('a', "University Press")]));
    record.add_field(name_field("711", '2', &[('a', "Rust Conference")]));

    let fields = mods_roundtrip_fields(&record);
    assert_eq!(name_tags(&fields), vec!["700", "710", "711"]);
}

#[test]
fn test_mods_writes_usage_primary_only_on_main_entry() {
    let mut record = Record::new(make_test_leader());
    record.add_field(name_field("111", '2', &[('a', "Meeting")]));
    record.add_field(name_field("711", '2', &[('a', "Other meeting")]));
    let mods = record_to_mods_xml(&record).unwrap();
    assert!(mods.contains("<mods:name type=\"conference\" usage=\"primary\">"));
    assert!(mods.contains("<mods:name type=\"conference\">"));
    assert_eq!(mods.matches("usage=\"primary\"").count(), 1);
    // No role is written for a name without a relator term.
    assert!(!mods.contains("roleTerm"));
}

#[test]
fn test_mods_parse_usage_primary_is_main_entry() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <name type="personal">
            <namePart>Jones, Bob</namePart>
            <role><roleTerm>creator</roleTerm></role>
        </name>
        <name type="corporate" usage="primary">
            <namePart>Library of Congress</namePart>
        </name>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let tags: Vec<&str> = record.data_fields().map(|f| f.tag.as_str()).collect();
    // usage="primary" takes the main entry over an earlier creator role.
    assert_eq!(tags, vec!["110", "700"]);
}

#[test]
fn test_mods_parse_one_main_entry_per_record() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <name type="personal" usage="primary"><namePart>A</namePart></name>
        <name type="corporate" usage="primary"><namePart>B</namePart></name>
        <name type="conference">
            <namePart>C</namePart>
            <role><roleTerm>creator</roleTerm></role>
        </name>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let tags: Vec<&str> = record.data_fields().map(|f| f.tag.as_str()).collect();
    assert_eq!(tags, vec!["100", "710", "711"]);
    let meeting = record.get_field("711").unwrap();
    assert_eq!(meeting.get_subfield('j'), Some("creator"));
}

fn data_field(tag: &str, ind1: char, ind2: char, subfields: &[(char, &str)]) -> Field {
    let mut field = Field::new(tag, ind1, ind2);
    for (code, value) in subfields {
        field.add_subfield(*code, (*value).to_string());
    }
    field
}

fn subfield_values(record: &Record, tag: &str) -> Vec<(char, String)> {
    record
        .get_fields(tag)
        .flat_map(|f| f.subfields.iter().map(|s| (s.code, s.value.clone())))
        .collect()
}

#[test]
fn test_mods_keeps_uniform_title_parts_subjects_and_genre() {
    let mut record = Record::new(make_test_leader());
    record.add_field(data_field(
        "100",
        '1',
        ' ',
        &[('a', "Smith, John,"), ('d', "1900-1980.")],
    ));
    record.add_field(data_field("240", '1', '0', &[('a', "Works.")]));
    record.add_field(data_field(
        "245",
        '1',
        '0',
        &[
            ('a', "Title."),
            ('n', "Part 2,"),
            ('p', "The sequel /"),
            ('c', "John Smith."),
        ],
    ));
    record.add_field(data_field(
        "600",
        '1',
        '0',
        &[('a', "Lincoln, Abraham,"), ('d', "1809-1865.")],
    ));
    record.add_field(data_field(
        "650",
        ' ',
        '0',
        &[('a', "Cats"), ('x', "History.")],
    ));
    record.add_field(data_field(
        "655",
        ' ',
        '7',
        &[('a', "Novels."), ('2', "lcgft")],
    ));

    let mods = record_to_mods_xml(&record).unwrap();
    for text in [
        "<mods:namePart type=\"date\">1900-1980</mods:namePart>",
        "<mods:titleInfo type=\"uniform\" nameTitleGroup=\"1\">\n    <mods:title>Works</mods:title>",
        "<mods:partNumber>Part 2</mods:partNumber>",
        "<mods:partName>The sequel</mods:partName>",
        "<mods:note type=\"statement of responsibility\">John Smith.</mods:note>",
        "<mods:namePart>Lincoln, Abraham,</mods:namePart>",
        "<mods:topic>History</mods:topic>",
        "<mods:genre authority=\"lcgft\">Novels.</mods:genre>",
    ] {
        assert!(mods.contains(text), "{text} missing from\n{mods}");
    }

    let back = mods_xml_to_record(&mods).unwrap();
    assert_eq!(subfield_values(&back, "240"), [('a', "Works".to_string())]);
    assert_eq!(
        subfield_values(&back, "245"),
        [
            ('a', "Title".to_string()),
            ('n', "Part 2".to_string()),
            ('p', "The sequel".to_string()),
            ('c', "John Smith.".to_string()),
        ]
    );
    assert_eq!(
        subfield_values(&back, "600"),
        [
            ('a', "Lincoln, Abraham,".to_string()),
            ('d', "1809-1865".to_string())
        ]
    );
    assert_eq!(
        subfield_values(&back, "650"),
        [('a', "Cats".to_string()), ('x', "History".to_string())]
    );
    assert_eq!(
        subfield_values(&back, "655"),
        [('a', "Novels.".to_string()), ('2', "lcgft".to_string())]
    );
    let lincoln = back.get_field("600").unwrap();
    assert_eq!((lincoln.indicator1, lincoln.indicator2), ('1', '0'));
}

#[test]
fn test_mods_writes_and_reads_musical_composition_genre() {
    let mut record = Record::new(make_test_leader());
    record.add_field(data_field("047", ' ', ' ', &[('a', "or"), ('a', "ct")]));
    record.add_field(data_field(
        "047",
        ' ',
        '7',
        &[('a', "rgg"), ('2', "iamlmf")],
    ));
    let mods = record_to_mods_xml(&record).unwrap();
    assert!(mods.contains(
        "<mods:genre authority=\"marcmuscomp\" type=\"musical composition\">or-ct</mods:genre>"
    ));
    assert!(mods.contains(
        "<mods:genre authority=\"iamlmf\" type=\"musical composition\">rgg</mods:genre>"
    ));
    let back = mods_xml_to_record(&mods).unwrap();
    let fields: Vec<&Field> = back.get_fields("047").collect();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].indicator2, ' ');
    assert_eq!(
        subfield_values(&back, "047")[..2],
        [('a', "or".to_string()), ('a', "ct".to_string())]
    );
    assert_eq!(fields[1].indicator2, '7');
    assert_eq!(fields[1].get_subfield('2'), Some("iamlmf"));
}

#[test]
fn test_mods_record_creation_date_needs_a_value() {
    let mut record = Record::new(make_test_leader());
    record.add_control_field("008".to_string(), format!("{:40}", "      s2020"));
    let mods = record_to_mods_xml(&record).unwrap();
    assert!(!mods.contains("recordCreationDate"), "{mods}");
}

#[test]
fn test_mods_reader_rejects_deep_nesting_without_overflowing() {
    // Each level is an open element inside <mods>; without a depth limit the
    // element tree this builds overflows the stack when it is dropped.
    let xml = format!(
        "<mods xmlns=\"http://www.loc.gov/mods/v3\">{}",
        "<note>".repeat(500_000)
    );
    let err = mods_xml_to_record(&xml).unwrap_err();
    assert!(err.to_string().contains("nested"), "{err}");
}

#[test]
fn test_mods_reader_rejects_truncated_document() {
    let xml = "<mods xmlns=\"http://www.loc.gov/mods/v3\"><titleInfo><title>Foo";
    let err = mods_xml_to_record(xml).unwrap_err();
    assert!(err.to_string().contains("ends inside"), "{err}");
    assert!(mods_xml_to_records(xml).is_err());
}

#[test]
fn test_mods_reader_keeps_008_positions_to_their_width() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
        <originInfo>
            <place><placeTerm type="code" authority="marccountry">pprox)KLMNOPQRSTUVWXYZ</placeTerm></place>
            <dateIssued encoding="marc">2020-01-01T00:00:00</dateIssued>
        </originInfo>
        <language><languageTerm type="code" authority="iso639-2b">engfrager</languageTerm></language>
        <recordInfo><recordCreationDate encoding="marc">20200101123456</recordCreationDate></recordInfo>
    </mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let f008 = record.get_control_field("008").unwrap();
    assert_eq!(f008.chars().count(), 40, "{f008:?}");
    assert_eq!(&f008[0..6], "202001", "{f008:?}");
    assert_eq!(&f008[7..11], "2020", "{f008:?}");
    assert_eq!(&f008[11..15], "    ", "{f008:?}");
    assert_eq!(&f008[15..18], "ppr", "{f008:?}");
    assert_eq!(&f008[35..38], "eng", "{f008:?}");
}

#[test]
fn test_mods_writer_refuses_characters_xml_does_not_allow() {
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("245", '1', '0');
    field.add_subfield('a', "Title\u{1b}".to_string());
    record.add_field(field);
    let err = record_to_mods_xml(&record).unwrap_err();
    assert!(
        matches!(err, crate::MarcError::WriterError { .. }),
        "{err:?}"
    );
    assert!(err.to_string().contains("U+001B"), "{err}");
}

#[test]
fn test_mods_writer_keeps_whitespace_in_attributes() {
    // An attribute value's tab, newline, and carriage return are written as
    // character references, which a parser does not turn into spaces.
    let mut record = Record::new(make_test_leader());
    let mut field = Field::new("336", ' ', ' ');
    field.add_subfield('a', "text".to_string());
    field.add_subfield('2', "rda\tcontent\nterm\r".to_string());
    record.add_field(field);
    let xml = record_to_mods_xml(&record).unwrap();
    assert!(
        xml.contains(r#"authority="rda&#9;content&#10;term&#13;""#),
        "{xml}"
    );
}

#[test]
fn test_mods_writer_writes_no_empty_elements() {
    let mut record = Record::new(make_test_leader());
    let mut add = |tag: &str, ind1: char, subfields: &[(char, &str)]| {
        let mut field = Field::new(tag, ind1, ' ');
        for (code, value) in subfields {
            field.add_subfield(*code, (*value).to_string());
        }
        record.add_field(field);
    };
    add("245", '1', &[('a', "Title")]);
    add("300", ' ', &[('f', "pages")]);
    add("520", ' ', &[('a', "")]);
    add("500", ' ', &[('a', "")]);
    add("020", ' ', &[('a', "")]);
    add("856", '4', &[('3', "")]);
    let xml = record_to_mods_xml(&record).unwrap();
    assert!(!xml.contains("></mods:"), "an empty element in\n{xml}");
    assert!(!xml.contains("<mods:extent"), "{xml}");

    // An abstract given by reference holds its content in xlink:href.
    let mut field = Field::new("520", ' ', ' ');
    field.add_subfield('u', "http://example.org/abstract".to_string());
    record.add_field(field);
    let xml = record_to_mods_xml(&record).unwrap();
    assert!(
        xml.contains(r#"xlink:href="http://example.org/abstract"></mods:abstract>"#),
        "{xml}"
    );
}

#[test]
fn test_mods_reader_drops_indentation_from_leaf_text() {
    let xml = r#"<mods xmlns="http://www.loc.gov/mods/v3">
  <titleInfo>
    <nonSort xml:space="preserve">The  </nonSort>
    <title>
      Indented title
    </title>
  </titleInfo>
  <note>
    A note with  two spaces</note>
  <note>Kept  as written</note>
</mods>"#;
    let record = mods_xml_to_record(xml).unwrap();
    let title = record.get_field("245").unwrap();
    assert_eq!(title.get_subfield('a'), Some("The Indented title"));
    assert_eq!(title.indicator2, '4');
    let notes: Vec<_> = record
        .get_fields("500")
        .filter_map(|f| f.get_subfield('a'))
        .collect();
    assert_eq!(notes, ["A note with  two spaces", "Kept  as written"]);
}
