use game_contracts::dataset::DataSet;
use game_contracts::events::{EventLog, parse_events, write_events};
use game_contracts::format::fields_markdown;
use game_contracts::spec::{self, EVENT_SPECS, EVENTS_FILE, RECORD_SPECS};
use game_contracts::*;
use game_core::{Fixed, Money, Rng};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sample_dir() -> PathBuf {
    root().join("data/sample")
}

fn read(name: &str) -> String {
    std::fs::read_to_string(sample_dir().join(name)).unwrap()
}

fn sample_texts() -> BTreeMap<&'static str, String> {
    RECORD_SPECS.iter().map(|s| (s.file, read(s.file))).collect()
}

fn load(texts: &BTreeMap<&'static str, String>) -> Result<DataSet, Vec<ContractError>> {
    DataSet::from_texts(&texts.iter().map(|(k, v)| (*k, v.clone())).collect())
}

// --- Done-when: every sample file loads, validates, and writes back identically. ---

#[test]
fn every_sample_file_loads_validates_and_writes_back_identically() {
    let data = DataSet::load_dir(&sample_dir()).unwrap_or_else(|e| panic!("{e:#?}"));
    let written = data.to_texts();
    let mut files = 0;
    for spec in RECORD_SPECS {
        assert_eq!(written[spec.file], read(spec.file), "{} differs after write-back", spec.file);
        files += 1;
    }
    let ev = read(EVENTS_FILE);
    let log = parse_events(EVENTS_FILE, &ev, &data).unwrap();
    assert_eq!(write_events(&log), ev, "events.txt differs after write-back");
    files += 1;
    assert_eq!(files, 8);
    let counts = [
        data.items.records.len(),
        data.drops.records.len(),
        data.enemies.records.len(),
        data.characters.records.len(),
        data.recipes.records.len(),
        data.regions.records.len(),
        data.prices.records.len(),
        log.events.len(),
    ];
    assert_eq!(counts, [8, 2, 2, 2, 3, 3, 2, 9]);
}

#[test]
fn sample_values_have_the_documented_units() {
    let data = DataSet::load_dir(&sample_dir()).unwrap();
    let sword = &data.items.records[&ItemId::new("iron_sword").unwrap()];
    assert_eq!(sword.value_cents, Money::from_cents(750));
    assert_eq!(sword.weight_g, 3200);
    let mb = &data.regions.records[&RegionId::new("millbrook").unwrap()];
    assert_eq!(mb.tax_rate, Fixed::from_raw(500), "0.05 at scale 10 000");
    let w = &data.characters.records[&CharacterId::new("warrior").unwrap()];
    assert_eq!(w.stats.crit_chance, Fixed::from_raw(750));
}

// --- Brute force: a garbage line inserted anywhere is reported at exactly that line. ---

fn insert_line(text: &str, at: usize, line: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    lines.insert(at, line);
    lines.join("\n") + "\n"
}

#[test]
fn garbage_line_at_every_position_is_reported_at_that_line() {
    let base = sample_texts();
    let data = load(&base).unwrap();
    let mut checked = 0;
    for spec in RECORD_SPECS {
        let n = base[spec.file].lines().count();
        for at in 0..=n {
            let mut texts = base.clone();
            texts.insert(spec.file, insert_line(&base[spec.file], at, "%%% garbage"));
            let errs = load(&texts).expect_err("garbage accepted");
            assert_eq!(errs.len(), 1, "{errs:?}");
            assert_eq!((errs[0].file.as_str(), errs[0].line), (spec.file, at + 1), "{}", errs[0]);
            checked += 1;
        }
    }
    let ev = read(EVENTS_FILE);
    for at in 0..=ev.lines().count() {
        let e = parse_events(EVENTS_FILE, &insert_line(&ev, at, "%%% garbage"), &data).expect_err("accepted");
        assert_eq!(e.line, at + 1, "{e}");
        checked += 1;
    }
    assert!(checked > 200, "{checked}");
}

// --- Specific validation errors. The expected line is not hand-counted: it is the
//     line of `anchor` (nth line containing it, plus offset) in the edited file,
//     found independently of the parser. ---

/// 1-based line of the `nth` line containing `anchor`, plus `offset`.
fn anchor_line(text: &str, anchor: &str, nth: usize, offset: i64) -> usize {
    let idx = text
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(anchor))
        .nth(nth - 1)
        .unwrap_or_else(|| panic!("anchor `{anchor}` #{nth} not found"))
        .0;
    (idx as i64 + 1 + offset) as usize
}

/// (file, find, replace, anchor, nth, offset, message part)
type Case = (&'static str, &'static str, &'static str, &'static str, usize, i64, &'static str);

#[test]
fn validation_errors_name_the_line() {
    let cases: &[Case] = &[
        ("items.txt", "stack_max = 20\nweight_g = 250", "stack_max = 0\nweight_g = 250", "stack_max = 0", 1, 0, "out of range"),
        ("items.txt", "kind = tool", "kind = gadget", "kind = gadget", 1, 0, "not one of"),
        ("items.txt", "value_cents = 750", "value_cents = 0750", "value_cents = 0750", 1, 0, "leading zeros"),
        ("items.txt", "value_cents = 750", "value_cents = -750", "value_cents = -750", 1, 0, "negative"),
        ("items.txt", "heal_hp = 30", "heal_hp = 30\nheal_hp = 31", "heal_hp = 31", 1, 0, "duplicate key"),
        ("items.txt", "name = Iron Sword\nkind = weapon", "kind = weapon\nname = Iron Sword", "kind = weapon", 1, 0, "must come before"),
        ("items.txt", "weight_g = 3200\n", "", "value_cents = 750", 1, 0, "missing key `weight_g`"),
        ("items.txt", "[iron_sword]", "[iron_ore]", "[iron_ore]", 2, 0, "duplicate record"),
        ("items.txt", "[pickaxe]", "[aaa_pickaxe]", "[aaa_pickaxe]", 1, 0, "out of order"),
        ("items.txt", "[pickaxe]", "[Pickaxe]", "[Pickaxe]", 1, 0, "lowercase"),
        ("items.txt", "contracts 0 items", "contracts 1 items", "contracts 1 items", 1, 0, "version"),
        ("items.txt", "contracts 0 items", "contracts 0 drops", "contracts 0 drops", 1, 0, "kind"),
        ("items.txt", "name = Pickaxe", "name = Pickaxe ", "name = Pickaxe", 1, 0, "trailing whitespace"),
        ("items.txt", "name = Pickaxe", "name  = Pickaxe", "name  = Pickaxe", 1, 0, "extra space before `=`"),
        ("items.txt", "name = Pickaxe", "colour = red\nname = Pickaxe", "colour = red", 1, 0, "unknown key"),
        ("items.txt", "\n[pickaxe]", "\n\n[pickaxe]", "[pickaxe]", 1, -1, "more than one blank line"),
        ("items.txt", "name = Pickaxe", "# note\nname = Pickaxe", "# note", 1, 0, "comments are only allowed"),
        ("items.txt", "name = Pickaxe", "name = Pickaxe\nkind = tool", "kind = tool", 2, 0, "duplicate key"),
        ("enemies.txt", "drops = wolf_loot", "drops = rabbit_loot", "rabbit_loot", 1, 0, "unknown drop table"),
        ("enemies.txt", "crit_chance = 0.05", "crit_chance = 0.050", "0.050", 1, 0, "not canonical"),
        ("enemies.txt", "crit_chance = 0.05", "crit_chance = 1.5", "1.5", 1, 0, "0..=1"),
        ("drops.txt", "entry = wolf_pelt 70 1 2", "entry = wolf_pelt 70 3 2", "wolf_pelt 70 3 2", 1, 0, "out of range"),
        ("drops.txt", "entry = healing_herb 10 1 3", "entry = wolf_pelt 10 1 3", "wolf_pelt 10 1 3", 1, 0, "listed twice"),
        ("drops.txt", "entry = healing_herb 10 1 3", "entry = healing_herb 10 1", "healing_herb 10 1", 1, 0, "expected 4 parts"),
        ("recipes.txt", "input = iron_ore 2", "input = iron_ingot 2", "input = iron_ingot 2", 1, 0, "also the output"),
        ("recipes.txt", "ticks = 12", "ticks = 0", "ticks = 0", 1, 0, "out of range"),
        ("regions.txt", "link = ashford 4", "link = ashford 5", "link = wolfwood 4", 1, 0, "differs"),
        ("regions.txt", "link = wolfwood 3", "link = wolfwood 3\nlink = millbrook 1", "link = millbrook 1", 1, 0, "itself"),
        ("regions.txt", "danger = 4", "danger = 11", "danger = 11", 1, 0, "0..=10"),
        ("regions.txt", "spawn = wolf 5", "spawn = dragon 5", "dragon", 1, 0, "unknown enemy"),
        ("regions.txt", "link = millbrook 6\n", "", "link = ashford 6", 1, 0, "no link back"),
        ("prices.txt", "price = iron_ore 20 10 40", "price = iron_ore 20 30 40", "20 30 40", 1, 0, "floor <= base"),
        ("prices.txt", "[millbrook]", "[nowhere]", "[nowhere]", 1, 0, "unknown region"),
        ("characters.txt", "max_hp = 60", "max_hp = 0", "max_hp = 0", 1, 0, ">= 1"),
        ("regions.txt", "spawn = wolf 1", "spawn = wolf 1\nlink = millbrook 6", "link = millbrook 6", 2, 0, "`link` must come before `spawn`"),
        ("items.txt", "heal_hp = 0\n\n[wolf_pelt]", "heal_hp = 0\nname = Again\n\n[wolf_pelt]", "name = Again", 1, 0, "`name` must come before `heal_hp`"),
    ];
    let base = sample_texts();
    for &(file, find, replace, anchor, nth, offset, msg) in cases {
        assert!(base[file].contains(find), "case `{find}` not found in {file}");
        let edited = base[file].replacen(find, replace, 1);
        let line = anchor_line(&edited, anchor, nth, offset);
        let mut texts = base.clone();
        texts.insert(file, edited);
        let errs = load(&texts).expect_err(&format!("accepted: {file} `{replace}`"));
        let e = &errs[0];
        assert_eq!((e.file.as_str(), e.line), (file, line), "{e}");
        assert!(e.message.contains(msg), "{e} (wanted `{msg}`)");
        assert!(e.to_string().starts_with(&format!("{file}:{line}: ")));
    }
    assert_eq!(cases.len(), 36);
}

#[test]
fn format_level_errors() {
    let base = sample_texts();
    let errs_for = |text: String| {
        let mut t = base.clone();
        t.insert("items.txt", text);
        load(&t).unwrap_err()
    };
    let items = base["items.txt"].clone();
    assert_eq!(errs_for(items.replace('\n', "\r\n"))[0].line, 1, "CRLF");
    assert_eq!(errs_for(items.trim_end().to_string())[0].message, "file must end with a newline");
    assert_eq!(errs_for(String::new())[0].line, 1);
    assert_eq!(errs_for(items.clone() + "\n")[0].message, "blank line at end of file");
    let mut missing = base.clone();
    missing.remove("drops.txt");
    assert_eq!(load(&missing).unwrap_err()[0].file, "drops.txt");
}

#[test]
fn event_errors_name_the_line() {
    let data = load(&sample_texts()).unwrap();
    let ev = read(EVENTS_FILE);
    // (find, replace, message part); expected line = the line containing `replace`.
    let cases: &[(&str, &str, &str)] = &[
        ("1 moved entity=1 from=millbrook to=wolfwood", "1 moved entity=1 from=millbrook to=nowhere", "unknown region"),
        ("1 moved entity=1 from=millbrook to=wolfwood", "1 moved entity=1 to=wolfwood from=millbrook", "expected `from=..."),
        ("1 moved entity=1 from=millbrook to=wolfwood", "1 teleport entity=1", "unknown event kind"),
        ("9 moved", "3 moved", "before the previous"),
        ("crit=true", "crit=yes", "true` or `false"),
        ("tax_cents=7", "tax_cents=131", "exceeds"),
        ("buyer=2", "buyer=1", "same entity"),
        ("recipe=brew_health_potion qty=1", "recipe=brew_health_potion qty=1 extra=1", "extra field"),
        ("qty=2 unit", "qty=0 unit", ">= 1"),
    ];
    for &(find, replace, msg) in cases {
        assert!(ev.contains(find), "{find}");
        let edited = ev.replacen(find, replace, 1);
        let line = anchor_line(&edited, replace, 1, 0);
        let e = parse_events(EVENTS_FILE, &edited, &data).unwrap_err();
        assert_eq!(e.line, line, "{e}");
        assert!(e.message.contains(msg), "{e} (wanted `{msg}`)");
    }
    // Moving between regions that are not linked.
    let mut d2 = data.clone();
    let mb = RegionId::new("millbrook").unwrap();
    d2.regions.records.get_mut(&mb).unwrap().links.retain(|l| l.to.as_str() != "wolfwood");
    let e = parse_events(EVENTS_FILE, &ev, &d2).unwrap_err();
    assert!(e.message.contains("not linked"), "{e}");
    let empty = EventLog { comments: vec![], events: vec![] };
    assert_eq!(parse_events("e", &write_events(&empty), &data).unwrap(), empty);
}

// --- Independent check: random valid data sets survive write -> parse -> write. ---

fn slug(r: &mut Rng, prefix: &str) -> String {
    format!("{prefix}_{}", r.below(1_000))
}

fn random_dataset(r: &mut Rng) -> DataSet {
    let mut d = DataSet::default();
    let fx = |r: &mut Rng| Fixed::from_raw(r.below(10_001) as i64);
    let n_items = 1 + r.below(6) as usize;
    let mut item_ids = Vec::new();
    while item_ids.len() < n_items {
        let id = ItemId::new(&slug(r, "item")).unwrap();
        if d.items.records.contains_key(&id) {
            continue;
        }
        let kind = [ItemKind::Weapon, ItemKind::Armor, ItemKind::Consumable, ItemKind::Material, ItemKind::Tool]
            [r.below(5) as usize];
        let heal_hp = if kind == ItemKind::Consumable { r.below(100) as u32 } else { 0 };
        d.items.records.insert(
            id.clone(),
            Item {
                id: id.clone(),
                name: format!("Item {}", r.below(99)),
                kind,
                stack_max: 1 + r.below(99) as u32,
                weight_g: r.below(9_999) as u32,
                value_cents: Money::from_cents(r.below(99_999) as i64),
                attack_bonus: r.range_inclusive(-9, 9) as i32,
                defense_bonus: r.range_inclusive(-9, 9) as i32,
                heal_hp,
            },
        );
        item_ids.push(id);
    }
    let dt = DropTableId::new("table").unwrap();
    d.drops.records.insert(
        dt.clone(),
        DropTable {
            id: dt.clone(),
            rolls: 1 + r.below(3) as u32,
            nothing_weight: r.below(50) as u32,
            entries: item_ids
                .iter()
                .map(|i| {
                    let lo = 1 + r.below(3) as u32;
                    DropEntry { item: i.clone(), weight: 1 + r.below(50) as u32, min_qty: lo, max_qty: lo + r.below(3) as u32 }
                })
                .collect(),
        },
    );
    let stats = |r: &mut Rng| StatBlock {
        max_hp: 1 + r.below(200) as u32,
        attack: r.below(30) as u32,
        defense: r.below(30) as u32,
        speed: 1 + r.below(20) as u32,
        crit_chance: fx(r),
    };
    let en = EnemyId::new("foe").unwrap();
    d.enemies.records.insert(
        en.clone(),
        Enemy { id: en.clone(), name: "Foe".into(), level: 1 + r.below(9) as u32, stats: stats(r), xp: r.below(99) as u32, drops: dt },
    );
    let ch = CharacterId::new("hero").unwrap();
    d.characters.records.insert(
        ch.clone(),
        Character { id: ch, name: "Hero".into(), stats: stats(r), carry_g: r.below(99_999) as u32, start_cents: Money::from_cents(r.below(9_999) as i64) },
    );
    if item_ids.len() >= 2 {
        let rc = RecipeId::new("make").unwrap();
        d.recipes.records.insert(
            rc.clone(),
            Recipe {
                id: rc,
                output: Ingredient { item: item_ids[0].clone(), qty: 1 + r.below(3) as u32 },
                ticks: 1 + r.below(30) as u32,
                inputs: item_ids[1..].iter().map(|i| Ingredient { item: i.clone(), qty: 1 + r.below(5) as u32 }).collect(),
            },
        );
    }
    let (a, b) = (RegionId::new("region_a").unwrap(), RegionId::new("region_b").unwrap());
    let t = 1 + r.below(9) as u32;
    for (me, other) in [(&a, &b), (&b, &a)] {
        d.regions.records.insert(
            me.clone(),
            Region {
                id: me.clone(),
                name: format!("Region {me}"),
                tax_rate: fx(r),
                danger: r.below(11) as u32,
                links: vec![RegionLink { to: other.clone(), travel_ticks: t }],
                spawns: if r.below(2) == 0 { vec![] } else { vec![Spawn { enemy: en.clone(), weight: 1 + r.below(9) as u32 }] },
            },
        );
    }
    d.prices.records.insert(
        a.clone(),
        RegionPrices {
            region: a,
            prices: item_ids
                .iter()
                .map(|i| {
                    let floor = r.below(100) as i64;
                    let base = floor + r.below(100) as i64;
                    let ceil = base + r.below(100) as i64;
                    PriceEntry { item: i.clone(), base_cents: Money::from_cents(base), floor_cents: Money::from_cents(floor), ceiling_cents: Money::from_cents(ceil) }
                })
                .collect(),
        },
    );
    d.items.comments = vec!["# generated".into()];
    d
}

#[test]
fn random_datasets_round_trip_through_text() {
    let mut r = Rng::from_state(77);
    for case in 0..300 {
        let d = random_dataset(&mut r);
        let texts = d.to_texts();
        let back = DataSet::from_texts(&texts.iter().map(|(k, v)| (*k, v.clone())).collect())
            .unwrap_or_else(|e| panic!("case {case}: {e:#?}\n{texts:#?}"));
        assert_eq!(back, d, "case {case}");
        assert_eq!(back.to_texts(), texts, "case {case}");
    }
}

// --- Version discipline. ---

/// (version, fingerprint) pins. Changing any spec changes the fingerprint; then
/// bump CONTRACTS_VERSION and append the new pin. Never edit an existing pin.
const PINNED: &[(u32, u64)] = &[(0, 0x1783_ed03_9353_0847)];

#[test]
fn contract_change_requires_version_bump() {
    let fp = spec::fingerprint();
    let pin = PINNED.iter().find(|(v, _)| *v == CONTRACTS_VERSION);
    assert_eq!(
        pin.map(|p| p.1),
        Some(fp),
        "contracts changed (fingerprint {fp:#018x}) but CONTRACTS_VERSION {CONTRACTS_VERSION} is pinned to another \
         fingerprint: bump CONTRACTS_VERSION and add ({}, {fp:#018x}) to PINNED",
        CONTRACTS_VERSION + 1
    );
    for spec in RECORD_SPECS {
        let header = read(spec.file).lines().find(|l| l.starts_with("contracts ")).unwrap().to_string();
        assert_eq!(header, format!("contracts {CONTRACTS_VERSION} {}", spec.kind));
    }
}

// --- Docs: generated tables must match the specs. ---

fn docs_path() -> PathBuf {
    root().join("docs/contracts.md")
}

fn generated_sections() -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = RECORD_SPECS
        .iter()
        .map(|s| (s.kind, format!("Record id: {}.\n\n{}", s.id_doc, fields_markdown(s.fields))))
        .collect();
    let mut ev = String::new();
    for e in &EVENT_SPECS {
        ev.push_str(&format!("### `{}` — {}\n\n{}\n", e.kind, e.doc, fields_markdown(e.fields)));
    }
    v.push((spec::EVENTS_KIND, ev.trim_end().to_string() + "\n"));
    v
}

fn render_docs(doc: &str) -> String {
    let mut out = doc.to_string();
    for (kind, body) in generated_sections() {
        let (b, e) = (format!("<!-- BEGIN {kind} -->\n"), format!("<!-- END {kind} -->"));
        let start = out.find(&b).unwrap_or_else(|| panic!("docs missing marker for {kind}")) + b.len();
        let end = out[start..].find(&e).unwrap() + start;
        out.replace_range(start..end, &body);
    }
    out
}

#[test]
fn docs_tables_match_specs_and_version() {
    let doc = std::fs::read_to_string(docs_path()).unwrap().replace("\r\n", "\n");
    assert!(doc.starts_with(&format!("# Contracts — version {CONTRACTS_VERSION}\n")), "docs title must state the version");
    assert_eq!(
        render_docs(&doc),
        doc,
        "docs/contracts.md tables are stale; run `cargo test -p game-contracts -- --ignored regenerate_docs`"
    );
}

#[test]
#[ignore = "writes docs/contracts.md"]
fn regenerate_docs() {
    let doc = std::fs::read_to_string(docs_path()).unwrap().replace("\r\n", "\n");
    std::fs::write(docs_path(), render_docs(&doc)).unwrap();
}
