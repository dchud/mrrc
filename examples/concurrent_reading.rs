//! Reading MARC files in parallel with Rayon
//!
//! This example shows two ways to read records on several threads:
//!
//! - One `MarcReader` per file, with `par_iter` over the file paths. Each
//!   thread counts the records in its file and the records with a title in
//!   field 245.
//! - One in-memory buffer split into records with `RecordBoundaryScanner`
//!   and parsed in parallel with `parse_batch_parallel`.
//!
//! Run it from the repository root, or pass `.mrc` file paths as arguments:
//!
//! ```text
//! cargo run --release --example concurrent_reading
//! cargo run --release --example concurrent_reading -- a.mrc b.mrc
//! ```

use mrrc::MarcReader;
use mrrc::boundary_scanner::RecordBoundaryScanner;
use mrrc::rayon_parser_pool::parse_batch_parallel;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Record counts for one file.
struct FileStats {
    records: usize,
    with_title: usize,
}

/// Read every record in `path` with a reader owned by the calling thread.
fn read_file(path: &Path) -> Result<FileStats, Box<dyn std::error::Error + Send + Sync>> {
    let mut reader = MarcReader::from_path(path)?;
    let mut stats = FileStats {
        records: 0,
        with_title: 0,
    };
    while let Some(record) = reader.read_record()? {
        stats.records += 1;
        if record
            .get_field("245")
            .and_then(|f| f.get_subfield('a'))
            .is_some()
        {
            stats.with_title += 1;
        }
    }
    Ok(stats)
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut paths: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        paths = ["1k_records.mrc", "5k_records.mrc", "10k_records.mrc"]
            .iter()
            .map(|name| Path::new("tests/data/fixtures").join(name))
            .collect();
    }

    println!("Threads: {}", rayon::current_num_threads());

    // One reader per file; the files are read at the same time.
    let start = Instant::now();
    let results: Vec<(&PathBuf, FileStats)> = paths
        .par_iter()
        .map(|path| read_file(path).map(|stats| (path, stats)))
        .collect::<Result<_, _>>()?;
    let elapsed = start.elapsed();

    for (path, stats) in &results {
        println!(
            "{}: {} records, {} with a 245$a title",
            path.display(),
            stats.records,
            stats.with_title
        );
    }
    let total: usize = results.iter().map(|(_, stats)| stats.records).sum();
    println!(
        "Total: {total} records from {} files in {elapsed:?}",
        paths.len()
    );

    // One buffer: find the record boundaries, then parse the records in parallel.
    let buffer = std::fs::read(&paths[0])?;
    let boundaries = RecordBoundaryScanner::new().scan(&buffer)?;
    let start = Instant::now();
    let records = parse_batch_parallel(&boundaries, &buffer)?;
    println!(
        "Parsed {} records from {} in parallel in {:?}",
        records.len(),
        paths[0].display(),
        start.elapsed()
    );
    assert_eq!(records.len(), results[0].1.records);

    Ok(())
}
