//! Independent check: every generated set, written to disk, passes the strict
//! contracts loader and writes back byte-identically.

use crate::common::{SEEDS, SIZES, temp_dir};
use game_content::{generate, write_dir};
use game_contracts::dataset::DataSet;
use game_contracts::spec::RECORD_SPECS;

#[test]
fn generated_sets_load_strictly_and_round_trip() {
    let dir = temp_dir("loader");
    let mut checked = 0;
    for (s, params) in SIZES.iter().enumerate() {
        for seed in SEEDS {
            let data = generate(seed, params);
            let sub = dir.join(format!("{s}-{seed}"));
            write_dir(&data, &sub).expect("write");
            let loaded = match DataSet::load_dir(&sub) {
                Ok(d) => d,
                Err(errs) => {
                    let msgs: Vec<String> = errs.iter().map(|e| format!("{e:?}")).collect();
                    panic!("seed {seed} {params:?}: {} errors:\n{}", errs.len(), msgs.join("\n"));
                }
            };
            assert_eq!(loaded, data, "seed {seed} {params:?}: loaded set differs from generated");
            for spec in RECORD_SPECS {
                let on_disk = std::fs::read(sub.join(spec.file)).expect("read back");
                let rewritten = loaded.to_texts()[spec.file].clone().into_bytes();
                assert_eq!(on_disk, rewritten, "seed {seed} {params:?}: {} not byte-identical", spec.file);
            }
            checked += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(checked, SEEDS.count() * SIZES.len());
}

#[test]
fn default_params_load() {
    let data = generate(42, &Default::default());
    let texts = data.to_texts();
    let texts = texts.iter().map(|(k, v)| (*k, v.clone())).collect();
    assert_eq!(DataSet::from_texts(&texts), Ok(data));
}
