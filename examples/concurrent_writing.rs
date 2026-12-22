//! Writing MARC files in parallel with Rayon
//!
//! This example reads one file, splits its records into parts, and gives each
//! part to a Rayon task. Each task adds a local note (field 590) to its
//! records and writes them with its own `MarcWriter` to its own output file.
//! The output files are then read back to check that the record counts
//! match.
//!
//! The output files go in a temporary directory created under `./tmp/`,
//! which is removed when the example exits.
//!
//! Run it from the repository root, or pass an input file and a part count:
//!
//! ```text
//! cargo run --release --example concurrent_writing
//! cargo run --release --example concurrent_writing -- input.mrc 8
//! ```

use mrrc::{Field, MarcReader, MarcWriter, Record};
use rayon::prelude::*;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Instant;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Add a local note to each record and write the records to `path`.
fn write_part(path: &Path, records: &[Record], part: usize) -> Result<(), BoxError> {
    let mut writer = MarcWriter::new(File::create(path)?);
    for record in records {
        let mut record = record.clone();
        record.add_field(
            Field::builder("590", ' ', ' ')
                .subfield_str('a', &format!("Written by part {part}"))
                .build(),
        );
        writer.write_record(&record)?;
    }
    writer.finish()?;
    Ok(())
}

/// Count the records in `path`.
fn count_records(path: &Path) -> Result<usize, BoxError> {
    let mut reader = MarcReader::from_path(path)?;
    let mut count = 0;
    while reader.read_record()?.is_some() {
        count += 1;
    }
    Ok(count)
}

fn main() -> Result<(), BoxError> {
    let mut args = std::env::args().skip(1);
    let input = args
        .next()
        .unwrap_or_else(|| "tests/data/fixtures/1k_records.mrc".to_string());
    let parts: usize = args.next().map_or(Ok(4), |n| n.parse())?;

    let mut reader = MarcReader::from_path(&input)?;
    let mut records = Vec::new();
    while let Some(record) = reader.read_record()? {
        records.push(record);
    }
    println!("Read {} records from {input}", records.len());

    std::fs::create_dir_all("tmp")?;
    let dir = tempfile::tempdir_in("tmp")?;

    // Split the records into `parts` chunks; each chunk gets its own writer.
    let chunk_size = records.len().div_ceil(parts).max(1);
    let start = Instant::now();
    let outputs: Vec<(PathBuf, usize)> = records
        .par_chunks(chunk_size)
        .enumerate()
        .map(|(part, chunk)| {
            let path = dir.path().join(format!("part_{part}.mrc"));
            write_part(&path, chunk, part)?;
            Ok((path, chunk.len()))
        })
        .collect::<Result<_, BoxError>>()?;
    println!("Wrote {} files in {:?}", outputs.len(), start.elapsed());

    // Read the outputs back and compare the counts.
    let mut total = 0;
    for (path, expected) in &outputs {
        let found = count_records(path)?;
        println!(
            "{}: wrote {expected}, read back {found}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        assert_eq!(found, *expected);
        total += found;
    }
    assert_eq!(total, records.len());
    println!("Total: {total} records, all counts match");

    Ok(())
}
