use caldera_core::model::*;
use caldera_core::rules::default_always_rules;
use caldera_core::settings::{MachineConfig, Settings};
use caldera_store::Store;

fn roast() -> Roast {
    let sample = |t: f64| Sample { t, bt: 100.0 + t, et: 200.0, heat: 70.0, air: 30.0, drum: 60.0, target: 250.0 };
    Roast {
        charge_detected: None,
        follow: None,
        pre_charge: None,
        format: ROAST_FORMAT.into(),
        version: ROAST_VERSION,
        id: "r_048".into(),
        batch: 48,
        started_at: "2026-12-20T10:42:00+02:00".into(),
        machine: MachineRef { id: "kaleido-m2-lite".into(), name: "Kaleido M2 Lite".into(), connection: LinkKind::Usb },
        coffee: "Guji".into(),
        green_weight_g: 150.0,
        roasted_weight_g: Some(130.0),
        profile_id: None,
        profile_revision: None,
        reference_roast_id: None,
        units: Units::default(),
        events: vec![
            Event { kind: EventType::Charge, t: 0.0, bt: Some(100.0), auto: false, estimated: false },
            Event { kind: EventType::Tp, t: 0.5, bt: Some(100.5), auto: true, estimated: false },
            Event { kind: EventType::Drop, t: 2.0, bt: None, auto: false, estimated: false },
        ],
        automations_run: vec![],
        undone: vec![],
        samples: vec![sample(0.0), sample(1.0), sample(2.0)],
        notes: "Good".into(),
    }
}

#[test]
fn a_roast_round_trips_and_gets_a_log() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.next_batch(), 1);
    store.save_roast(&roast(), 30.0).unwrap();
    assert_eq!(store.roast("r_048").unwrap(), roast());
    assert_eq!(store.next_batch(), 49);

    let csv = std::fs::read_to_string(dir.path().join("roasts/2026/2026-12-20_048.log.csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[1], "# roast=r_048 machine=kaleido-m2-lite started=2026-12-20T10:42:00+02:00");
    assert_eq!(lines[3], "0,100,200,,70,30,60,250,charge");
    assert_eq!(lines[4], "1,101,200,,70,30,60,250,tp");
    assert_eq!(lines[5], "2,102,200,,70,30,60,250,drop");

    let json = std::fs::read_to_string(dir.path().join("roasts/2026/2026-12-20_048.json")).unwrap();
    for key in ["\"startedAt\"", "\"greenWeightG\"", "\"automationsRun\"", "\"type\": \"charge\"", "\"auto\": true"] {
        assert!(json.contains(key), "{key}");
    }
}

#[test]
fn settings_and_rules_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let machine = MachineConfig { id: "kaleido-m2-lite".into(), link: LinkKind::Usb, port: None };
    let mut s = Settings { machine: Some(machine), ..Settings::default() };
    s.preheat.heat = 85.0;
    store.save_settings(&s).unwrap();
    assert_eq!(store.load_settings().unwrap(), s);
    assert!(dir.path().join("machines/kaleido-m2-lite.json").exists());

    let mut rules = store.load_rules().unwrap();
    assert_eq!(rules.len(), 3);
    rules.retain(|r| r.set == "always");
    store.save_rules("always", &[]).unwrap();
    store.save_rules("safety", &[]).unwrap();
    let after = store.load_rules().unwrap();
    assert_eq!(after.len(), 1, "safety comes back, an emptied set stays empty");
    assert!(after[0].locked);
}

#[test]
fn a_default_rule_added_later_reaches_an_older_folder_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    // A folder from before the charge rule: only the drop rule, edited, and no note.
    let mut old = default_always_rules();
    old.retain(|r| r.id == "g_drop_cool");
    old[0].enabled = false;
    store.save_rules("always", &old).unwrap();

    let ids = |store: &Store| -> Vec<String> {
        let rules = store.load_rules().unwrap();
        rules.into_iter().filter(|r| r.set == "always").map(|r| r.id).collect()
    };
    assert_eq!(ids(&store), ["g_charge_target", "g_drop_cool"]);
    assert!(store.load_rules().unwrap().iter().any(|r| r.id == "g_drop_cool" && !r.enabled), "kept as it was");

    // Deleted by the user, it stays deleted.
    let mut rules = store.load_rules().unwrap();
    rules.retain(|r| r.id == "g_drop_cool");
    store.save_rules("always", &rules).unwrap();
    assert_eq!(ids(&store), ["g_drop_cool"]);

    // As does the drop rule, which every older folder was made with.
    std::fs::remove_file(dir.path().join("defaults.json")).unwrap();
    store.save_rules("always", &[]).unwrap();
    assert_eq!(ids(&store), ["g_charge_target"]);
}

#[test]
fn damaged_files_are_kept_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    std::fs::write(dir.path().join("settings.json"), "{oops").unwrap();
    assert_eq!(store.load_settings().unwrap(), Settings::default());
    assert!(dir.path().join("settings.json.bad").exists());
}

#[test]
fn autosaves_are_recoverable_until_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.autosave("a1", &roast()).unwrap();
    assert_eq!(store.unsaved().len(), 1);
    assert!(store.roasts().is_empty());
    store.clear_autosave("a1").unwrap();
    assert!(store.unsaved().is_empty());
}

#[test]
fn ids_cannot_escape_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    assert!(store.save_rules("../oops", &[]).is_err());
}

#[test]
fn the_export_is_a_zip_of_everything_but_unfinished_roasts() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store.save_roast(&roast(), 30.0).unwrap();
    store.autosave("running", &roast()).unwrap();
    let to = out.path().join("backup.zip");
    store.export_zip(&to).unwrap();

    let mut zip = zip::ZipArchive::new(std::fs::File::open(&to).unwrap()).unwrap();
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    assert!(names.iter().any(|n| n.ends_with("2026-12-20_048.log.csv")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains(".inprogress")), "{names:?}");
    let name = names.iter().find(|n| n.ends_with("048.json")).unwrap();
    let saved: Roast = serde_json::from_reader(zip.by_name(name).unwrap()).unwrap();
    assert_eq!(saved, roast());
}
