//! Shared helpers: the sample data set and its event log.

use game_contracts::dataset::DataSet;
use game_contracts::events::{EventLog, parse_events};
use std::path::PathBuf;

/// `data/sample` in the workspace.
pub fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/sample")
}

pub fn sample_data() -> DataSet {
    DataSet::load_dir(&sample_dir()).expect("sample data loads")
}

pub fn sample_events(data: &DataSet) -> EventLog {
    let text = std::fs::read_to_string(sample_dir().join("events.txt")).expect("read events.txt");
    parse_events("events.txt", &text, data).expect("sample events parse")
}
