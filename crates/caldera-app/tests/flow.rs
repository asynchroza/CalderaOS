//! The whole roast flow through the real threads, against the simulated roaster.

use caldera_app::*;
use caldera_core::model::{
    Channel, ChargeSource, Event, EventType, LinkKind, MachineRef, Roast, Sample, Units, ROAST_FORMAT, ROAST_VERSION,
};
use caldera_core::profile::{Curve, Profile, StepValue};
use caldera_core::rules::{Action, Repeat, Rule, Trigger};
use caldera_core::session::{Notice, Phase};
use caldera_core::settings::{MachineConfig, Settings};
use caldera_machine::ConnectionState;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const M2_LITE: &str = "kaleido-m2-lite";

fn start(dir: &std::path::Path) -> (AppHandle, Receiver<AppEvent>) {
    start_at(dir, 100.0)
}

/// `speed` is simulated seconds per real second.
fn start_at(dir: &std::path::Path, speed: f64) -> (AppHandle, Receiver<AppEvent>) {
    let (tx, rx) = channel();
    let config = Config { data_dir: dir.to_path_buf(), simulate: Some(speed) };
    let app = AppHandle::start(
        config,
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    )
    .unwrap();
    (app, rx)
}

fn wait(app: &AppHandle, what: &str, mut until: impl FnMut(&AppState) -> bool) -> AppState {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = app.call(|a| a.snapshot().state).unwrap();
        if until(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}: {:?}", state.session);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn send(app: &AppHandle, intent: Intent) {
    app.call(move |a| a.dispatch(intent)).unwrap().unwrap();
}

fn connect(app: &AppHandle) {
    let machine = MachineConfig { id: M2_LITE.into(), link: LinkKind::Usb, port: None };
    let settings = Settings { machine: Some(machine), ..Settings::default() };
    app.call(move |a| a.save_settings(settings)).unwrap().unwrap();
    wait(app, "connection", |s| s.connection == ConnectionState::Connected && s.session.bt.is_some());
}

#[test]
fn preheat_charge_mark_drop_save() {
    let dir = tempfile::tempdir().unwrap();
    let (app, events) = start(dir.path());
    connect(&app);

    send(&app, Intent::TogglePreheat);
    wait(&app, "heat on", |s| s.session.phase == Phase::Preheating && s.session.controls.heat == 100.0);
    send(&app, Intent::TogglePreheat);
    wait(&app, "heat off", |s| s.session.phase == Phase::Idle && s.session.controls.heat == 0.0);
    send(&app, Intent::TogglePreheat);
    wait(&app, "a hot drum", |s| s.session.bt.is_some_and(|bt| bt > 190.0));

    send(&app, Intent::NextStage);
    let tp = wait(&app, "turning point", |s| s.session.events.iter().any(|e| e.kind == EventType::Tp));
    assert!(tp.session.t >= 68.0);
    send(&app, Intent::SetControl { channel: Channel::Heat, value: 65.0 });
    send(&app, Intent::NextStage);
    send(&app, Intent::NextStage);
    wait(&app, "rate of rise", |s| !s.ror.is_empty());
    send(&app, Intent::Drop);
    wait(&app, "cooling rule", |s| s.session.phase == Phase::Cooling && s.session.controls.air == 100.0);
    send(&app, Intent::SetRoastedWeight { grams: Some(130.0) });
    send(&app, Intent::Save);
    wait(&app, "idle", |s| s.session.phase == Phase::Idle && s.batch == 2);

    let library = app.call(|a| a.snapshot().library).unwrap();
    assert_eq!(library.roasts.len(), 1);
    assert_eq!(library.roasts[0].loss_pct, Some(13.3));
    let id = library.roasts[0].id.clone();
    let detail = app.call(move |a| a.roast_detail(&id)).unwrap().unwrap();
    // Recorded past the turning point. How many samples that takes depends on the computer's speed.
    let samples = &detail.roast.samples;
    assert!(samples.len() > 10 && samples.last().is_some_and(|s| s.t >= 68.0), "{}", samples.len());
    assert!(detail.roast.automations_run.iter().any(|r| r.rule_id == "g_drop_cool"));
    assert!(events.try_iter().any(|e| matches!(e, AppEvent::Notice(Notice::Saved { batch: 1 }))));
    assert!(app.call(|a| a.snapshot().state.recovery).unwrap().is_none());

    // Saving ends the roast, not the connection: the next one starts on the same link.
    let state = app.call(|a| a.snapshot().state).unwrap();
    assert_eq!(state.connection, ConnectionState::Connected);
    send(&app, Intent::SetControl { channel: Channel::Drum, value: 35.0 });
    wait(&app, "a control change after saving", |s| {
        s.connection == ConnectionState::Connected && s.session.controls.drum == 35.0
    });
}

#[test]
fn a_saved_profile_is_followed_from_the_moment_the_beans_go_in() {
    let dir = tempfile::tempdir().unwrap();
    // Spotting the beans needs readings from both sides of the fall, so a busy computer must not
    // lose it: a slower simulator and the widest window allow a stall of about 0.6 s.
    let (app, _events) = start_at(dir.path(), 50.0);
    connect(&app);

    let json = include_str!("../../caldera-core/tests/fixtures/ethiopia_light.json");
    let mut profile: Profile = serde_json::from_str(json).unwrap();
    profile.id = String::new();
    profile.charge.auto_detect.within_s = 30.0;
    let saved = app.call(move |a| a.save_profile(profile)).unwrap().unwrap();
    let file = std::fs::read_to_string(dir.path().join("profiles").join(format!("{}.json", saved.id))).unwrap();
    assert_eq!(serde_json::from_str::<Profile>(&file).unwrap(), saved);

    let mut setup = app.call(|a| a.snapshot().state.session.setup).unwrap();
    setup.profile_id = Some(saved.id.clone());
    send(&app, Intent::SetSetup { setup });
    send(&app, Intent::TogglePreheat);
    wait(&app, "a hot drum", |s| s.session.bt.is_some_and(|bt| bt > 190.0));
    send(&app, Intent::SimulateBeans);
    wait(&app, "charge", |s| s.session.phase == Phase::Roasting);
    let state = wait(&app, "the drum plan", |s| s.session.controls.drum < 70.0);
    assert!(state.session.follow.is_some());
    send(&app, Intent::Drop);
    send(&app, Intent::Save);
    wait(&app, "idle", |s| s.session.phase == Phase::Idle && s.batch == 2);

    let id = app.call(|a| a.snapshot().library.roasts[0].id.clone()).unwrap();
    let roast = app.call(move |a| a.roast_detail(&id)).unwrap().unwrap().roast;
    assert_eq!(roast.profile_id, Some(saved.id));
    assert_eq!(roast.charge_detected, Some(ChargeSource::Auto));
    assert!(roast.follow.is_some_and(|f| !f.segments.is_empty()));
    let copy = app.call(move |a| a.profile_from_roast(&roast.id));
    // Dropped seconds after charge, so there is no curve to copy.
    assert!(copy.unwrap().is_err());
}

/// A finished roast that left its profile behind: heat eased from full to 60 and then 45.
fn past_roast() -> Roast {
    let points = serde_json::from_str::<Profile>(include_str!("../../caldera-core/tests/fixtures/ethiopia_light.json"))
        .unwrap()
        .curve
        .unwrap()
        .points;
    let curve = Curve::new(&points);
    let heat = |t: f64| {
        if t < 120.0 {
            100.0
        } else if t < 300.0 {
            60.0
        } else {
            45.0
        }
    };
    let sample = |i: u32| {
        let t = f64::from(i);
        Sample { t, bt: curve.at(t), et: 220.0, heat: heat(t), air: 30.0, drum: 60.0, target: 230.0 }
    };
    let event = |kind, t: f64| Event { kind, t, bt: Some(curve.at(t)), auto: false, estimated: false };
    Roast {
        format: ROAST_FORMAT.into(),
        version: ROAST_VERSION,
        id: "r_007".into(),
        batch: 7,
        started_at: "2026-12-01T10:00:00+00:00".into(),
        machine: MachineRef { id: M2_LITE.into(), name: "M2 Lite".into(), connection: LinkKind::Usb },
        coffee: "Guji".into(),
        green_weight_g: 175.0,
        roasted_weight_g: None,
        profile_id: Some("p_deleted".into()),
        profile_revision: None,
        reference_roast_id: None,
        charge_detected: None,
        follow: None,
        pre_charge: None,
        units: Units::default(),
        events: vec![
            event(EventType::Charge, 0.0),
            event(EventType::Tp, 71.0),
            event(EventType::DryEnd, 270.0),
            event(EventType::FcStart, 480.0),
            event(EventType::Drop, 584.0),
        ],
        automations_run: Vec::new(),
        undone: Vec::new(),
        samples: (0..=584).map(sample).collect(),
        notes: String::new(),
    }
}

#[test]
fn roasting_again_follows_that_roast_not_its_profile() {
    let dir = tempfile::tempdir().unwrap();
    caldera_store::Store::open(dir.path()).unwrap().save_roast(&past_roast(), 30.0).unwrap();
    let (app, _events) = start(dir.path());
    connect(&app);

    send(&app, Intent::RoastAgain { id: "r_007".into() });
    let state = app.call(|a| a.snapshot().state).unwrap();
    let setup = state.session.setup;
    assert_eq!((setup.coffee.as_str(), setup.green_weight_g), ("Guji", 175.0));
    assert_eq!(setup.profile_id.as_deref(), Some("r_007"));
    assert_eq!(setup.reference_roast_id.as_deref(), Some("r_007"));
    assert!(setup.follow);
    assert_eq!(state.session.armed.map(|a| a.name), Some("Repeat of #007".into()));

    // The controls as they were run, kept for the roast only.
    let library = app.call(|a| a.snapshot().library).unwrap();
    let plan = library.profiles.iter().find(|p| p.id == "r_007").unwrap();
    assert!(plan.temporary);
    let heat: Vec<StepValue> = plan.plan.as_ref().unwrap().heat.iter().map(|s| s.value).collect();
    assert_eq!(heat, [100.0, 60.0, 45.0].map(StepValue::Percent));
    assert!(
        !dir.path().join("profiles").exists()
            || std::fs::read_dir(dir.path().join("profiles")).unwrap().next().is_none()
    );

    send(&app, Intent::TogglePreheat);
    wait(&app, "a hot drum", |s| s.session.bt.is_some_and(|bt| bt > 190.0));
    // Charge by hand: spotting the beans is tested above, and depends on timing.
    send(&app, Intent::NextStage);
    wait(&app, "charge", |s| s.session.phase == Phase::Roasting && s.session.follow.is_some());
    send(&app, Intent::Drop);
    send(&app, Intent::Save);
    wait(&app, "idle", |s| s.session.phase == Phase::Idle && s.batch == 9);
    let id = app.call(|a| a.snapshot().library.roasts.iter().find(|r| r.batch == 8).unwrap().id.clone()).unwrap();
    let roast = app.call(move |a| a.roast_detail(&id)).unwrap().unwrap().roast;
    assert_eq!((roast.profile_id.as_deref(), roast.reference_roast_id.as_deref()), (Some("r_007"), Some("r_007")));

    // Choosing something else lets the plan go.
    let mut setup = app.call(|a| a.snapshot().state.session.setup).unwrap();
    setup.profile_id = None;
    send(&app, Intent::SetSetup { setup });
    assert!(app.call(|a| a.snapshot().library.profiles).unwrap().is_empty());
}

#[test]
fn the_coffee_of_a_saved_roast_can_be_changed() {
    let dir = tempfile::tempdir().unwrap();
    caldera_store::Store::open(dir.path()).unwrap().save_roast(&past_roast(), 30.0).unwrap();
    let (app, _events) = start(dir.path());

    app.call(|a| a.update_roast("r_007", Some(" Huila ".into()), None, None)).unwrap().unwrap();
    let library = app.call(|a| a.snapshot().library).unwrap();
    assert_eq!(library.roasts[0].coffee, "Huila");
    // A profile saved from the roast is named after the new coffee.
    assert_eq!(app.call(|a| a.profile_from_roast("r_007")).unwrap().unwrap().name, "Huila");

    // Other edits leave the coffee alone, and it is on disk.
    app.call(|a| a.update_roast("r_007", None, Some("Sweet".into()), None)).unwrap().unwrap();
    let saved = caldera_store::Store::open(dir.path()).unwrap().roast("r_007").unwrap();
    assert_eq!((saved.coffee.as_str(), saved.notes.as_str()), ("Huila", "Sweet"));

    // It may be cleared again.
    app.call(|a| a.update_roast("r_007", Some(String::new()), None, None)).unwrap().unwrap();
    let library = app.call(|a| a.snapshot().library).unwrap();
    assert_eq!((library.roasts[0].coffee.as_str(), library.roasts[0].notes.as_str()), ("", "Sweet"));
}

fn fixture_profile() -> Profile {
    let json = include_str!("../../caldera-core/tests/fixtures/ethiopia_light.json");
    let mut profile: Profile = serde_json::from_str(json).unwrap();
    profile.id = String::new();
    profile
}

fn roast_once(app: &AppHandle, profile_id: &str, batch: u32) -> Roast {
    let mut setup = app.call(|a| a.snapshot().state.session.setup).unwrap();
    setup.profile_id = Some(profile_id.into());
    send(app, Intent::SetSetup { setup });
    send(app, Intent::NextStage);
    wait(app, "charge", |s| s.session.phase == Phase::Roasting);
    send(app, Intent::Drop);
    send(app, Intent::Save);
    wait(app, "idle", |s| s.session.phase == Phase::Idle && s.batch == batch + 1);
    let id = app.call(move |a| a.snapshot().library.roasts.iter().find(|r| r.batch == batch).unwrap().id.clone());
    let id = id.unwrap();
    app.call(move |a| a.roast_detail(&id)).unwrap().unwrap().roast
}

fn save(app: &AppHandle, profile: &Profile) -> Profile {
    let profile = profile.clone();
    app.call(move |a| a.save_profile(profile)).unwrap().unwrap()
}

fn versions(app: &AppHandle, id: &str) -> Vec<u32> {
    let id = id.to_string();
    app.call(move |a| a.profile_versions(&id)).unwrap().unwrap().iter().map(|v| v.profile.revision).collect()
}

#[test]
fn a_roasted_version_is_kept_and_the_next_edit_makes_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _events) = start(dir.path());
    connect(&app);

    // Nothing has been roasted, so edits amend the first version.
    let mut profile = save(&app, &fixture_profile());
    profile.follow.tolerance_c = 4.0;
    profile = save(&app, &profile);
    assert_eq!((profile.revision, versions(&app, &profile.id)), (1, vec![1]));

    let first = roast_once(&app, &profile.id, 1);
    assert_eq!(first.profile_revision, Some(1));

    // A new name alone is not a new version.
    profile.name = "Renamed".into();
    profile = save(&app, &profile);
    assert_eq!(profile.revision, 1);

    // The number the screen sends back is not trusted.
    profile.follow.tolerance_c = 5.0;
    profile.revision = 9;
    profile = save(&app, &profile);
    assert_eq!((profile.revision, versions(&app, &profile.id)), (2, vec![1, 2]));
    let id = profile.id.clone();
    let kept = app.call(move |a| a.profile_versions(&id)).unwrap().unwrap();
    assert_eq!(kept[0].profile.follow.tolerance_c, 4.0);

    // Taking the change back returns to the first.
    profile.follow.tolerance_c = 4.0;
    profile = save(&app, &profile);
    assert_eq!((profile.revision, versions(&app, &profile.id)), (1, vec![1]));

    // The profile's own automations are part of it.
    let id = profile.id.clone();
    let own = vec![rule("own", Trigger::Event { event: EventType::FcStart }, &[(Channel::Air, 60.0)])];
    app.call(move |a| a.save_rules(&id, own)).unwrap().unwrap();
    assert_eq!(versions(&app, &profile.id), [1, 2]);
    let second = roast_once(&app, &profile.id, 2);
    assert_eq!(second.profile_revision, Some(2));
    let library = app.call(|a| a.snapshot().library).unwrap();
    let recorded: Vec<Option<u32>> = library.roasts.iter().map(|r| r.profile_revision).collect();
    assert_eq!(recorded, [Some(2), Some(1)]);
}

#[test]
fn an_edit_during_a_roast_leaves_the_version_being_roasted_alone() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _events) = start(dir.path());
    connect(&app);
    let mut profile = save(&app, &fixture_profile());
    let mut setup = app.call(|a| a.snapshot().state.session.setup).unwrap();
    setup.profile_id = Some(profile.id.clone());
    send(&app, Intent::SetSetup { setup });
    send(&app, Intent::NextStage);
    wait(&app, "charge", |s| s.session.phase == Phase::Roasting);

    profile.follow.tolerance_c = 5.0;
    profile = save(&app, &profile);
    assert_eq!(profile.revision, 2);
    send(&app, Intent::Drop);
    send(&app, Intent::Save);
    wait(&app, "idle", |s| s.session.phase == Phase::Idle && s.batch == 2);
    let library = app.call(|a| a.snapshot().library).unwrap();
    assert_eq!(library.roasts[0].profile_revision, Some(1));
}

#[test]
fn a_profile_roasted_before_versions_keeps_what_it_was_as_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = caldera_store::Store::open(dir.path()).unwrap();
    let mut old = fixture_profile();
    old.id = "p_old".into();
    store.save_profile(&old).unwrap();
    let mut roast = past_roast();
    roast.profile_id = Some(old.id.clone());
    store.save_roast(&roast, 30.0).unwrap();

    let (app, _events) = start(dir.path());
    old.follow.tolerance_c = 5.0;
    assert_eq!(save(&app, &old).revision, 2);
    assert_eq!(versions(&app, "p_old"), [1, 2]);
}

#[test]
fn an_interrupted_roast_is_offered_again() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (app, _events) = start(dir.path());
        connect(&app);
        send(&app, Intent::Charge);
        wait(&app, "some samples", |s| s.session.t > 30.0);
    }
    let (app, _events) = start(dir.path());
    let state = app.call(|a| a.snapshot().state).unwrap();
    assert!(state.recovery.is_some());
    send(&app, Intent::Recover { accept: true });
    send(&app, Intent::Save);
    let library = app.call(|a| a.snapshot().library).unwrap();
    assert_eq!(library.roasts.len(), 1);
    assert!(library.roasts[0].total_s >= 0.0);
}

#[test]
fn safety_rules_cannot_be_deleted_or_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _events) = start(dir.path());
    assert!(app.call(|a| a.save_rules("safety", vec![])).unwrap().is_err());
    let mut rules = app.call(|a| a.snapshot().library.rules).unwrap();
    rules.retain(|r| r.set == "safety");
    rules[0].enabled = false;
    app.call(move |a| a.save_rules("safety", rules)).unwrap().unwrap();
    let rules = app.call(|a| a.snapshot().library.rules).unwrap();
    assert!(rules.iter().any(|r| r.set == "safety" && r.enabled && r.locked));
}

fn rule(id: &str, trigger: Trigger, set: &[(Channel, f64)]) -> Rule {
    Rule {
        id: id.into(),
        set: "always".into(),
        name: id.into(),
        enabled: true,
        locked: false,
        trigger,
        actions: set.iter().map(|&(channel, value)| Action::Set { channel, value }).collect(),
        repeat: Repeat::Once,
        hysteresis: None,
    }
}

fn status(state: &AppState, id: &str) -> caldera_core::session::RuleState {
    state.session.rules.iter().find(|r| r.rule.id == id).expect("listed").status
}

#[test]
fn automations_reach_the_roaster_and_survive_a_restart() {
    use caldera_core::session::RuleState;
    let dir = tempfile::tempdir().unwrap();
    let (app, events) = start(dir.path());
    connect(&app);

    let at = |event| Trigger::Event { event };
    // Listed as the app lists them: the defaults first, so the user's own target of 240 wins.
    let mut rules = caldera_core::rules::default_always_rules();
    rules.extend([
        rule("start", at(EventType::Charge), &[(Channel::Target, 240.0), (Channel::Heat, 70.0), (Channel::Air, 35.0)]),
        rule("later", Trigger::Time { after: EventType::Charge, seconds: 60.0 }, &[(Channel::Drum, 75.0)]),
        rule("dry", at(EventType::DryEnd), &[(Channel::Heat, 55.0)]),
    ]);
    app.call(move |a| a.save_rules("always", rules)).unwrap().unwrap();

    send(&app, Intent::Charge);
    wait(&app, "the charge rule", |s| s.session.controls.heat == 70.0 && s.session.controls.air == 35.0);
    wait(&app, "the timed rule", |s| s.session.controls.drum == 75.0);
    send(&app, Intent::ToggleRule { id: "dry".into(), enabled: false });
    send(&app, Intent::NextStage);
    let state = wait(&app, "the marker", |s| s.session.events.iter().any(|e| e.kind == EventType::DryEnd));
    assert_eq!(state.session.controls.heat, 70.0, "a rule switched off mid-roast stays quiet");
    assert_eq!(status(&state, "dry"), RuleState::Off);
    assert!(matches!(status(&state, "start"), RuleState::Ran { .. }));

    send(&app, Intent::Drop);
    wait(&app, "cooling", |s| {
        let c = s.session.controls;
        (c.heat, c.air, c.drum, c.cooling) == (0.0, 100.0, 100.0, 1.0)
    });
    // Longer than the time allowed for a change to be confirmed: nothing falls back.
    std::thread::sleep(Duration::from_millis(1300));
    let c = wait(&app, "a settled state", |_| true).session.controls;
    assert_eq!((c.heat, c.air, c.drum, c.target, c.cooling), (0.0, 100.0, 100.0, 240.0, 1.0));
    let refused: Vec<_> = events
        .try_iter()
        .filter(|e| matches!(e, AppEvent::Notice(Notice::WriteFailed { .. } | Notice::NotConnected)))
        .collect();
    assert!(refused.is_empty(), "{refused:?}");

    send(&app, Intent::Save);
    let library = app.call(|a| a.snapshot().library).unwrap();
    let id = library.roasts[0].id.clone();
    let saved = app.call(move |a| a.roast_detail(&id)).unwrap().unwrap();
    let ran: Vec<_> = saved.roast.automations_run.iter().map(|r| r.rule_id.as_str()).collect();
    assert_eq!(ran, ["g_charge_target", "start", "later", "g_drop_cool"]);

    drop(app);
    let (app, _events) = start(dir.path());
    let rules = app.call(|a| a.snapshot().library.rules).unwrap();
    let dry = rules.iter().find(|r| r.id == "dry").expect("kept");
    assert!(!dry.enabled);
    assert!(rules.iter().any(|r| r.id == "later"));
}

/// Writes the TypeScript types the UI imports.
#[test]
fn export_typescript_bindings() {
    use ts_rs::TS;
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/ipc/bindings");
    let _ = std::fs::remove_dir_all(dir);
    AppEvent::export_all_to(dir).unwrap();
    Snapshot::export_all_to(dir).unwrap();
    Intent::export_all_to(dir).unwrap();
    RoastDetail::export_all_to(dir).unwrap();
    PreviewResult::export_all_to(dir).unwrap();
    ExportKind::export_all_to(dir).unwrap();
    caldera_store::ProfileVersion::export_all_to(dir).unwrap();
    caldera_core::profile::ProfilePreview::export_all_to(dir).unwrap();
    caldera_core::quick::Setting::export_all_to(dir).unwrap();
    caldera_bluetooth::Device::export_all_to(dir).unwrap();
}

#[test]
fn asking_again_for_the_roaster_in_use_keeps_the_link() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _events) = start(dir.path());
    connect(&app);
    send(&app, Intent::SetControl { channel: Channel::Drum, value: 35.0 });
    wait(&app, "drum", |s| s.session.controls.drum == 35.0);

    // Pressing Connect for the device already in use, as the setup screen allows.
    let endpoint = app.call(|a| a.snapshot().state.endpoint).unwrap();
    for port in [None, endpoint] {
        let machine = MachineConfig { id: M2_LITE.into(), link: LinkKind::Usb, port };
        send(&app, Intent::Connect { machine });
        let state = app.call(|a| a.snapshot().state).unwrap();
        assert_eq!((state.connection, state.session.controls.drum), (ConnectionState::Connected, 35.0));
    }
}

#[test]
fn saving_a_roast_can_start_a_cool_down_of_the_machine() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _events) = start(dir.path());
    connect(&app);
    let mut settings = app.call(|a| a.snapshot().library.settings).unwrap();
    settings.cooldown.auto_after_save = true;
    app.call(move |a| a.save_settings(settings)).unwrap().unwrap();

    send(&app, Intent::TogglePreheat);
    wait(&app, "a hot drum", |s| s.session.bt.is_some_and(|bt| bt > 190.0));
    send(&app, Intent::Charge);
    send(&app, Intent::Drop);
    send(&app, Intent::Save);
    wait(&app, "cooling", |s| s.session.cooldown.is_some() && s.session.controls.heat == 0.0);
    wait(&app, "everything off", |s| {
        let c = s.session.controls;
        s.session.cooldown.is_none() && (c.heat, c.air, c.drum) == (0.0, 0.0, 0.0)
    });

    // The settings stay with the machine, and survive a restart.
    drop(app);
    let (app, _events) = start(dir.path());
    let kept = app.call(|a| a.snapshot().library.settings.cooldown).unwrap();
    assert!(kept.auto_after_save);
    send(&app, Intent::ResetCooldownSettings);
    assert!(!app.call(|a| a.snapshot().library.settings.cooldown.auto_after_save).unwrap());
}
