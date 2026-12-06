//! A complete, cross-validated set of contract files.

use crate::error::ContractError;
use crate::format::{Document, Known, parse_blocks, write_blocks};
use crate::records::Contract;
use crate::spec::{self, RECORD_SPECS};
use crate::types::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// All records of one file, keyed (and therefore written) in id order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Table<T: Contract> {
    /// Comment lines at the top of the file, kept for byte-identical write-back.
    pub comments: Vec<String>,
    pub records: BTreeMap<T::Id, T>,
}

impl<T: Contract> Default for Table<T> {
    fn default() -> Self {
        Table { comments: Vec::new(), records: BTreeMap::new() }
    }
}

impl<T: Contract> Table<T> {
    pub fn to_text(&self) -> String {
        let recs: Vec<(String, Vec<(&'static str, String)>)> =
            self.records.values().map(|r| (r.id().to_string(), r.to_fields())).collect();
        write_blocks(T::SPEC, &self.comments, &recs)
    }

    fn from_document(file: &str, doc: &Document, known: &Known, errors: &mut Vec<ContractError>) -> Self {
        let mut t = Table { comments: doc.comments.clone(), records: BTreeMap::new() };
        for rec in &doc.records {
            match T::from_record(file, rec, known) {
                Ok(v) => {
                    t.records.insert(v.id().clone(), v);
                }
                Err(e) => errors.push(e),
            }
        }
        t
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DataSet {
    pub items: Table<Item>,
    pub drops: Table<DropTable>,
    pub enemies: Table<Enemy>,
    pub characters: Table<Character>,
    pub recipes: Table<Recipe>,
    pub regions: Table<Region>,
    pub prices: Table<RegionPrices>,
}

fn ids<T: Contract>(t: &Table<T>) -> BTreeSet<String> {
    t.records.keys().map(|k| k.to_string()).collect()
}

impl DataSet {
    /// Every id defined in the set.
    pub fn known(&self) -> Known {
        Known {
            characters: ids(&self.characters),
            items: ids(&self.items),
            enemies: ids(&self.enemies),
            drops: ids(&self.drops),
            recipes: ids(&self.recipes),
            regions: ids(&self.regions),
        }
    }

    /// Load the seven block files from a directory (see [`RECORD_SPECS`] for names).
    pub fn load_dir(dir: &Path) -> Result<DataSet, Vec<ContractError>> {
        let mut texts = BTreeMap::new();
        let mut errors = Vec::new();
        for spec in RECORD_SPECS {
            match std::fs::read(dir.join(spec.file)) {
                Ok(bytes) => match String::from_utf8(bytes) {
                    Ok(s) => {
                        texts.insert(spec.file, s);
                    }
                    Err(_) => errors.push(ContractError::new(spec.file, 1, "file is not UTF-8")),
                },
                Err(e) => errors.push(ContractError::new(spec.file, 0, format!("cannot read: {e}"))),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        DataSet::from_texts(&texts)
    }

    /// Parse and validate from file name -> contents. Returns every error found
    /// (structure errors stop that file; reference errors are collected per record).
    pub fn from_texts(texts: &BTreeMap<&str, String>) -> Result<DataSet, Vec<ContractError>> {
        let mut errors = Vec::new();
        let mut docs: BTreeMap<&str, Document> = BTreeMap::new();
        for spec in RECORD_SPECS {
            let Some(text) = texts.get(spec.file) else {
                errors.push(ContractError::new(spec.file, 0, "file missing"));
                continue;
            };
            match parse_blocks(spec.file, text, spec) {
                Ok(d) => {
                    docs.insert(spec.kind, d);
                }
                Err(e) => errors.push(e),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let doc_ids = |kind: &str| -> BTreeSet<String> { docs[kind].records.iter().map(|r| r.id.clone()).collect() };
        let known = Known {
            characters: doc_ids(spec::CHARACTERS.kind),
            items: doc_ids(spec::ITEMS.kind),
            enemies: doc_ids(spec::ENEMIES.kind),
            drops: doc_ids(spec::DROPS.kind),
            recipes: doc_ids(spec::RECIPES.kind),
            regions: doc_ids(spec::REGIONS.kind),
        };
        fn table<T: Contract>(docs: &BTreeMap<&str, Document>, known: &Known, errors: &mut Vec<ContractError>) -> Table<T> {
            Table::from_document(T::SPEC.file, &docs[T::SPEC.kind], known, errors)
        }
        let data = DataSet {
            items: table(&docs, &known, &mut errors),
            drops: table(&docs, &known, &mut errors),
            enemies: table(&docs, &known, &mut errors),
            characters: table(&docs, &known, &mut errors),
            recipes: table(&docs, &known, &mut errors),
            regions: table(&docs, &known, &mut errors),
            prices: table(&docs, &known, &mut errors),
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        // Links are two-way with equal travel time. (Runs only on a fully valid set,
        // so documents and parsed regions line up one to one.)
        for (rec, region) in docs[spec::REGIONS.kind].records.iter().zip(data.regions.records.values()) {
            for link in &region.links {
                let back = data.regions.records.get(&link.to).and_then(|o| o.links.iter().find(|l| l.to == region.id));
                let line = rec.many("link").find(|f| f.value.split(' ').next() == Some(link.to.as_str())).map_or(rec.line, |f| f.line);
                match back {
                    None => errors.push(ContractError::new(
                        spec::REGIONS.file,
                        line,
                        format!("link: `{}` links to `{}` but `{}` has no link back", region.id, link.to, link.to),
                    )),
                    Some(b) if b.travel_ticks != link.travel_ticks => errors.push(ContractError::new(
                        spec::REGIONS.file,
                        line,
                        format!(
                            "link: travel time {} differs from the {} ticks `{}` gives for the way back",
                            link.travel_ticks, b.travel_ticks, link.to
                        ),
                    )),
                    Some(_) => {}
                }
            }
        }
        if errors.is_empty() { Ok(data) } else { Err(errors) }
    }

    /// Canonical text of every file, by file name.
    pub fn to_texts(&self) -> BTreeMap<&'static str, String> {
        let mut m = BTreeMap::new();
        m.insert(spec::ITEMS.file, self.items.to_text());
        m.insert(spec::DROPS.file, self.drops.to_text());
        m.insert(spec::ENEMIES.file, self.enemies.to_text());
        m.insert(spec::CHARACTERS.file, self.characters.to_text());
        m.insert(spec::RECIPES.file, self.recipes.to_text());
        m.insert(spec::REGIONS.file, self.regions.to_text());
        m.insert(spec::PRICES.file, self.prices.to_text());
        m
    }
}
