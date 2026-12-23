//! The ISO 2709 writers refuse records the format cannot represent, and
//! give every error the record's index and 001 control number.

use mrrc::record::{ControlField, VariableField};
use mrrc::{
    AuthorityMarcWriter, AuthorityRecord, Field, HoldingsMarcWriter, HoldingsRecord, Leader,
    MarcError, MarcWriter, Record, Result,
};

fn leader(record_type: char) -> Leader {
    Leader {
        record_type,
        ..Leader::default()
    }
}

fn data_field(tag: &str, ind1: char, ind2: char, code: char, value: &str) -> Field {
    let mut field = Field::new(tag, ind1, ind2);
    field.add_subfield_str(code, value);
    field
}

/// Add `fields` to a record through `add_control` and `add_data`.
fn add_all(
    fields: &[VariableField],
    mut add_control: impl FnMut(&str, &str),
    mut add_data: impl FnMut(Field),
) {
    add_control("001", "n123");
    for field in fields {
        match field {
            VariableField::Control(control) => add_control(control.tag.as_str(), &control.value),
            VariableField::Data(data) => add_data(data.clone()),
        }
    }
}

/// A record holding a 001 and `fields`, written by each of the three
/// writers as the second record of its stream.
fn write_second(fields: &[VariableField]) -> Vec<Result<Vec<u8>>> {
    let mut out = Vec::new();

    let mut buf = Vec::new();
    let mut writer = MarcWriter::new(&mut buf);
    writer
        .write_record(&Record::new(leader('a')))
        .expect("first record");
    let mut record = Record::new(leader('a'));
    let mut data = Vec::new();
    add_all(
        fields,
        |t, v| record.add_control_field(t, v),
        |f| data.push(f),
    );
    for f in data {
        record.add_field(f);
    }
    let result = writer.write_record(&record);
    drop(writer);
    out.push(result.map(|()| buf));

    let mut buf = Vec::new();
    let mut writer = AuthorityMarcWriter::new(&mut buf);
    writer
        .write_record(&AuthorityRecord::new(leader('z')))
        .expect("first record");
    let mut record = AuthorityRecord::new(leader('z'));
    let mut data = Vec::new();
    add_all(
        fields,
        |t, v| record.add_control_field(t, v),
        |f| data.push(f),
    );
    for f in data {
        record.add_field(f);
    }
    let result = writer.write_record(&record);
    drop(writer);
    out.push(result.map(|()| buf));

    let mut buf = Vec::new();
    let mut writer = HoldingsMarcWriter::new(&mut buf);
    writer
        .write_record(&HoldingsRecord::new(leader('x')))
        .expect("first record");
    let mut record = HoldingsRecord::new(leader('x'));
    let mut data = Vec::new();
    add_all(
        fields,
        |t, v| record.add_control_field(t, v),
        |f| data.push(f),
    );
    for f in data {
        record.add_field(f);
    }
    let result = writer.write_record(&record);
    drop(writer);
    out.push(result.map(|()| buf));
    out
}

#[test]
fn writers_refuse_fields_iso2709_cannot_represent() {
    let control = |tag: &str, value: &str| VariableField::Control(ControlField::new(tag, value));
    let data = |field: Field| VariableField::Data(field);
    let long_value = format!("{}\u{1f}x", "y".repeat(600));
    let mut many_subfields = Field::new("505", '0', ' ');
    for _ in 0..300 {
        many_subfields.add_subfield_str('t', "Part.");
    }
    many_subfields.add_subfield_str('t', "Last\u{1e}part.");
    let cases: Vec<(&str, VariableField)> = vec![
        ("control field tagged 245", control("245", "x")),
        ("control field tagged 010", control("010", "x")),
        ("control field tagged FMT", control("FMT", "x")),
        (
            "data field tagged 008",
            data(data_field("008", ' ', ' ', 'a', "x")),
        ),
        ("terminator in a control value", control("005", "x\u{1e}y")),
        ("delimiter in a control value", control("005", "x\u{1f}")),
        (
            "record terminator in a subfield value",
            data(data_field("245", '1', '0', 'a', "x\u{1d}")),
        ),
        (
            "delimiter in a subfield value",
            data(data_field("245", '1', '0', 'a', "x\u{1f}by")),
        ),
        (
            "delimiter late in a long value",
            data(data_field("245", '1', '0', 'a', &long_value)),
        ),
        (
            "terminator in the last of many subfields",
            data(many_subfields),
        ),
        (
            "delimiter as a subfield code",
            data(data_field("245", '1', '0', '\u{1f}', "x")),
        ),
        (
            "delimiter as an indicator",
            data(data_field("245", '\u{1f}', '0', 'a', "x")),
        ),
        (
            "non-ASCII indicator",
            data(data_field("245", 'é', '0', 'a', "x")),
        ),
        (
            "non-ASCII subfield code",
            data(data_field("245", '1', '0', 'ß', "x")),
        ),
        (
            "delimiter in a tag",
            data(data_field("2\u{1f}5", '1', '0', 'a', "x")),
        ),
    ];
    for (name, field) in cases {
        for result in write_second(std::slice::from_ref(&field)) {
            let err = result.expect_err(name);
            let MarcError::WriterError {
                record_index,
                ref record_control_number,
                ..
            } = err
            else {
                panic!("{name}: expected WriterError, got {err:?}");
            };
            assert_eq!(record_index, Some(2), "{name}: {err}");
            assert_eq!(
                record_control_number.as_deref(),
                Some("n123"),
                "{name}: {err}"
            );
        }
    }
}

/// Leaders no MARC format can hold: a character that is not ASCII, and a
/// record length too large for its five digits.
fn unwritable_leaders() -> Vec<(&'static str, Leader)> {
    vec![
        (
            "non-ASCII record status",
            Leader {
                record_status: '\u{e9}',
                ..Leader::default()
            },
        ),
        (
            "six-digit record length",
            Leader {
                record_length: 123_456,
                ..Leader::default()
            },
        ),
    ]
}

#[test]
fn json_and_marcxml_writers_refuse_unwritable_leaders() {
    for (name, leader) in unwritable_leaders() {
        let mut record = Record::new(leader);
        record.add_control_field("001", "n123");
        let results = [
            ("record_to_json", mrrc::json::record_to_json(&record).err()),
            (
                "record_to_marcxml",
                mrrc::marcxml::record_to_marcxml(&record).err(),
            ),
        ];
        for (writer, err) in results {
            let err = err.unwrap_or_else(|| panic!("{writer} wrote a {name} leader"));
            assert!(
                matches!(err, MarcError::WriterError { .. }),
                "{writer}, {name}: {err:?}"
            );
            assert!(err.to_string().contains("Leader position"), "{err}");
        }
        assert!(serde_json::to_string(&record).is_err(), "serde, {name}");
    }
}

#[test]
fn writer_names_the_subfield_holding_a_structure_byte() {
    let mut field = Field::new("245", '1', '0');
    field.add_subfield_str('a', "Title");
    field.add_subfield_str('b', "sub\u{1f}title");
    let fields = [
        VariableField::Data(data_field("100", '1', ' ', 'a', "Author")),
        VariableField::Data(field),
    ];
    for result in write_second(&fields) {
        let err = result.expect_err("structure byte in 245 $b");
        assert!(
            err.to_string()
                .contains("Field 245 subfield $b holds a delimiter or terminator byte"),
            "{err}"
        );
    }
}

#[test]
fn writers_still_write_ordinary_fields() {
    let fields = [
        VariableField::Control(ControlField::new(
            "008",
            "840117n| acannaabn          |a ana",
        )),
        VariableField::Data(data_field("245", '1', '0', 'a', "Café ŁÓDŹ")),
    ];
    for result in write_second(&fields) {
        assert!(result.is_ok(), "{result:?}");
    }
}

#[test]
fn writers_refuse_leaders_iso2709_cannot_represent() {
    let mut non_ascii = leader('a');
    non_ascii.record_status = 'é';
    let mut wide_count = leader('a');
    wide_count.indicator_count = 12;
    let mut short_reserved = leader('a');
    short_reserved.reserved = "45".to_string();
    for (name, bad) in [
        ("non-ASCII position", non_ascii),
        ("count above 9", wide_count),
        ("short reserved", short_reserved),
    ] {
        assert_eq!(bad.as_bytes().expect_err(name).code(), "E002", "{name}");
        let mut record = Record::new(bad);
        record.add_control_field("001", "n123");
        let err = MarcWriter::new(Vec::new())
            .write_record(&record)
            .expect_err(name);
        assert!(
            matches!(&err, MarcError::WriterError { record_index: Some(1), record_control_number: Some(n), .. } if n == "n123"),
            "{name}: {err:?}"
        );
    }
}

#[test]
fn authority_and_holdings_writers_count_records_and_finish()
-> std::result::Result<(), Box<MarcError>> {
    let mut authority = AuthorityMarcWriter::new(Vec::new());
    assert_eq!(authority.records_written(), 0);
    authority.write_record(&AuthorityRecord::new(leader('z')))?;
    authority.write_record(&AuthorityRecord::new(leader('z')))?;
    assert_eq!(authority.records_written(), 2);
    authority.finish()?;
    let err = authority
        .write_record(&AuthorityRecord::new(leader('z')))
        .expect_err("finished");
    assert_eq!(err.code(), "E404");
    assert_eq!(authority.records_written(), 2);

    let mut holdings = HoldingsMarcWriter::new(Vec::new());
    holdings.write_record(&HoldingsRecord::new(leader('x')))?;
    assert_eq!(holdings.records_written(), 1);
    holdings.finish()?;
    let err = holdings
        .write_record(&HoldingsRecord::new(leader('x')))
        .expect_err("finished");
    assert_eq!(err.code(), "E404");
    Ok(())
}
