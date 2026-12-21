//! Everything a shell may ask the application to do.

use crate::*;
use caldera_core::maths::{compute_ror, phases};
use caldera_core::model::{Event, EventType};
use caldera_core::profile::{self, Origin, ProfilePreview, PROFILE_FORMAT, PROFILE_VERSION};
use caldera_core::quick;
use caldera_core::rules::SET_SAFETY;
use caldera_core::tracker::{preview, Preview};
use std::path::Path;

fn io_err(what: &str) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("Could not {what}: {e}")
}

impl App {
    pub fn dispatch(&mut self, intent: Intent) -> Result<(), String> {
        let now = self.now();
        let before = self.session.phase();
        let effects = match intent {
            Intent::TogglePreheat => self.session.toggle_preheat(now),
            Intent::NextStage => self.session.next_stage(now),
            Intent::Charge => self.session.charge(now),
            Intent::Drop => self.session.drop_beans(now),
            Intent::Undo => self.session.undo(now),
            Intent::SetControl { channel, value } => self.session.set_control(now, channel, value),
            Intent::Quick { command } => self.session.quick(now, &command),
            Intent::StartMachineCooldown => self.session.start_cooldown(now),
            Intent::StopMachineCooldown => self.session.stop_cooldown(),
            Intent::RetryMachineCooldown => {
                self.session.retry_cooldown();
                Vec::new()
            }
            Intent::ResetCooldownSettings => {
                let mut settings = self.settings.clone();
                settings.cooldown = Default::default();
                self.save_settings(settings)?;
                Vec::new()
            }
            Intent::FirstCrack => self.session.first_crack(now),
            Intent::TakeOver => self.session.take_over(now),
            Intent::FollowAgain => self.session.follow_again(now),
            Intent::ResumeControl { channel } => self.session.resume_control(now, channel),
            Intent::SimulateBeans => {
                if let Some(sim) = &self.sim {
                    sim.charge();
                }
                Vec::new()
            }
            Intent::SetSetup { setup } => {
                self.apply_setup(setup);
                Vec::new()
            }
            Intent::SetRoastedWeight { grams } => {
                self.session.set_roasted_weight(grams);
                Vec::new()
            }
            Intent::SetNotes { notes } => {
                self.session.set_notes(notes);
                Vec::new()
            }
            Intent::Save => {
                self.save_roast()?;
                if self.settings.cooldown.auto_after_save && self.session.view(now).can_cool_down {
                    self.session.start_cooldown(now)
                } else {
                    Vec::new()
                }
            }
            Intent::Discard => {
                if self.session.phase() == Phase::Cooling {
                    self.clear_current_autosave();
                    self.session.reset();
                }
                Vec::new()
            }
            Intent::ToggleRule { id, enabled } => {
                self.toggle_rule(&id, enabled)?;
                Vec::new()
            }
            Intent::Recover { accept } => {
                self.recover(accept)?;
                Vec::new()
            }
            Intent::RoastAgain { id } => {
                self.roast_again(&id)?;
                Vec::new()
            }
            Intent::Connect { machine } => {
                self.connect(machine);
                Vec::new()
            }
            Intent::Reconnect => {
                if let Some(machine) = self.active.clone().or_else(|| self.settings.machine.clone()) {
                    self.connect(machine);
                }
                Vec::new()
            }
            Intent::ForgetMachine => {
                if matches!(self.session.phase(), Phase::Roasting | Phase::Cooling) {
                    return Err("Finish or discard the current roast first".into());
                }
                self.stop_driver();
                self.session.reset();
                self.session.forget_heat();
                self.active = None;
                self.settings.machine = None;
                self.persist_settings();
                self.emit_library();
                Vec::new()
            }
        };
        self.run(effects);
        self.follow_phase(before);
        self.emit_state();
        Ok(())
    }

    pub fn snapshot(&mut self) -> Snapshot {
        self.sent_samples = self.session.samples().len();
        Snapshot { state: self.state(), library: self.library(), samples: self.session.samples().to_vec() }
    }

    pub fn save_settings(&mut self, mut settings: Settings) -> Result<(), String> {
        settings.sanitise();
        self.store.save_settings(&settings).map_err(io_err("save settings"))?;
        let relink = settings
            .machine
            .as_ref()
            .is_some_and(|m| self.active.as_ref().is_none_or(|a| a.id != m.id || a.link != m.link));
        self.settings = settings;
        self.session.set_settings(self.settings.clone());
        if relink {
            if let Some(m) = self.settings.machine.clone() {
                self.connect(m);
            }
        }
        self.emit_library();
        self.emit_state();
        Ok(())
    }

    /// Replaces one rule set. Safety rules can be adjusted but not removed or turned off.
    pub fn save_rules(&mut self, set: &str, mut rules: Vec<Rule>) -> Result<(), String> {
        for rule in &mut rules {
            rule.set = set.to_string();
            rule.locked = set == SET_SAFETY;
            rule.enabled |= set == SET_SAFETY;
        }
        if set == SET_SAFETY {
            let kept =
                self.rules.iter().filter(|r| r.set == SET_SAFETY).all(|old| rules.iter().any(|r| r.id == old.id));
            if !kept {
                return Err("Safety rules cannot be deleted".into());
            }
        }
        self.store.save_rules(set, &rules).map_err(io_err("save the rules"))?;
        self.rules.retain(|r| r.set != set);
        self.rules.extend(rules);
        self.session.set_rules(self.rules.clone());
        let revision = |app: &Self| app.profiles.iter().find(|p| p.id == set).map(|p| p.revision);
        let before = revision(self);
        self.record_version(set).map_err(io_err("keep the profile version"))?;
        if revision(self) != before {
            // The next charge has to record the new one.
            let setup = self.session.setup().clone();
            self.apply_setup(setup);
        }
        self.emit_library();
        self.emit_state();
        Ok(())
    }

    fn toggle_rule(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        let Some(set) = self.rules.iter().find(|r| r.id == id).map(|r| r.set.clone()) else {
            return Ok(());
        };
        let mut rules: Vec<Rule> = self.rules.iter().filter(|r| r.set == set).cloned().collect();
        rules.iter_mut().filter(|r| r.id == id).for_each(|r| r.enabled = enabled);
        self.save_rules(&set, rules)
    }

    /// Writes a profile, new or edited. An empty id makes a new one.
    pub fn save_profile(&mut self, mut profile: Profile) -> Result<Profile, String> {
        profile.name = profile.name.trim().to_string();
        profile.format = PROFILE_FORMAT.into();
        profile.version = PROFILE_VERSION;
        profile.temporary = false;
        profile.validate()?;
        let now = chrono::Local::now();
        if profile.id.is_empty() {
            profile.id = format!("p_{}", now.timestamp_millis());
            profile.created_at = now.to_rfc3339();
        }
        // Numbered here, whatever the screen sent back.
        profile.revision = self.profiles.iter().find(|p| p.id == profile.id).map_or(1, |p| p.revision);
        self.store.save_profile(&profile).map_err(io_err("save the profile"))?;
        match self.profiles.iter_mut().find(|p| p.id == profile.id) {
            Some(slot) => *slot = profile.clone(),
            None => self.profiles.push(profile.clone()),
        }
        self.record_version(&profile.id).map_err(io_err("keep the profile version"))?;
        profile.revision = self.profiles.iter().find(|p| p.id == profile.id).map_or(profile.revision, |p| p.revision);
        let setup = self.session.setup().clone();
        self.apply_setup(setup);
        self.emit_library();
        self.emit_state();
        Ok(profile)
    }

    /// Every version kept of a profile, oldest first.
    pub fn profile_versions(&self, id: &str) -> Result<Vec<ProfileVersion>, String> {
        self.store.profile_versions(id).map_err(io_err("read the profile versions"))
    }

    /// The curve, rise and plan lanes of a profile that may not be saved yet.
    pub fn profile_preview(&self, profile: &Profile) -> Result<ProfilePreview, String> {
        profile::preview(profile)
    }

    /// A new profile, not yet saved, copied from a past roast: its curve, and the controls as
    /// they were set then.
    pub fn profile_from_roast(&self, roast_id: &str) -> Result<Profile, String> {
        let roast = self.store.roast(roast_id).ok_or("That roast no longer exists")?;
        Self::profile_of_roast(&roast)
    }

    fn profile_of_roast(roast: &Roast) -> Result<Profile, String> {
        let curve = profile::curve_from_roast(roast)?;
        let end = curve.points.last().map_or(0.0, |p| p.t);
        let name = if roast.coffee.trim().is_empty() { "New profile".into() } else { roast.coffee.clone() };
        let mut out = Profile::reference_only(String::new(), name, roast.id.clone(), String::new());
        out.machine_id = Some(roast.machine.id.clone());
        out.created_from = Some(Origin { kind: "roast".into(), id: Some(roast.id.clone()) });
        out.plan = Some(profile::plan_from_roast(roast, end));
        out.curve = Some(curve);
        Ok(out)
    }

    /// Sets up a roast like a past one: the coffee and weight, and a plan made from that roast's
    /// own curve and controls rather than from the profile it started with. The plan lives only
    /// for the roast; the roast file records the one it repeated.
    fn roast_again(&mut self, id: &str) -> Result<(), String> {
        let roast = self.store.roast(id).ok_or("That roast no longer exists")?;
        let mut plan = Self::profile_of_roast(&roast)?;
        plan.id = roast.id.clone();
        plan.name = format!("Repeat of #{:03}", roast.batch);
        plan.temporary = true;
        let mut setup = self.session.setup().clone();
        setup.coffee = roast.coffee.clone();
        setup.green_weight_g = roast.green_weight_g;
        setup.profile_id = Some(plan.id.clone());
        setup.follow = true;
        self.roast_plan = Some(plan);
        self.apply_setup(setup);
        self.emit_library();
        Ok(())
    }

    pub fn roast_detail(&self, id: &str) -> Result<RoastDetail, String> {
        let roast = self.store.roast(id).ok_or("That roast no longer exists")?;
        let ror = roast
            .event(EventType::Tp)
            .map(|tp| compute_ror(&roast.samples, self.settings.ror_window_s, tp.t))
            .unwrap_or_default();
        let phases = phases(&roast.events, roast.samples.last().map_or(0.0, |s| s.t));
        Ok(RoastDetail { roast, ror, phases })
    }

    /// Edits to a saved roast: its coffee, its notes, and where its turning point sits.
    pub fn update_roast(
        &mut self,
        id: &str,
        coffee: Option<String>,
        notes: Option<String>,
        tp_t: Option<f64>,
    ) -> Result<(), String> {
        let mut roast = self.store.roast(id).ok_or("That roast no longer exists")?;
        if let Some(coffee) = coffee {
            roast.coffee = coffee.trim().to_string();
        }
        if let Some(notes) = notes {
            roast.notes = notes;
        }
        if let Some(t) = tp_t {
            let sample = roast
                .samples
                .iter()
                .min_by(|a, b| (a.t - t).abs().total_cmp(&(b.t - t).abs()))
                .ok_or("This roast has no readings")?;
            let tp = Event { kind: EventType::Tp, t: sample.t, bt: Some(sample.bt), auto: false, estimated: false };
            roast.events.retain(|e| e.kind != EventType::Tp);
            roast.events.push(tp);
            roast.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        }
        self.store.save_roast(&roast, self.settings.ror_window_s).map_err(io_err("save the roast"))?;
        self.reload_roasts();
        self.emit_library();
        Ok(())
    }

    /// Where each of `rules` would fire on a past roast.
    pub fn preview_rules(&self, rules: Vec<Rule>, reference_id: &str) -> Result<Vec<PreviewResult>, String> {
        let roast = self.store.roast(reference_id).ok_or("The reference roast no longer exists")?;
        Ok(preview(&rules, &roast.samples, &roast.events, self.settings.ror_window_s)
            .into_iter()
            .map(|p| match p {
                Preview::Off => PreviewResult::Off,
                Preview::Never => PreviewResult::Never,
                Preview::At { t, bt } => PreviewResult::At { t, bt },
            })
            .collect())
    }

    pub fn parse_quick(&self, command: &str) -> Vec<quick::Setting> {
        let id = self.settings.machine.as_ref().map_or_else(|| first_id(&self.registry), |m| m.id.clone());
        let specs = self.registry.get(&id).map(|m| m.descriptor().controls).unwrap_or_default();
        quick::parse(command, &specs, self.settings.unit)
    }

    pub fn export_roast(&self, id: &str, kind: ExportKind, to: &Path) -> Result<(), String> {
        let roast = self.store.roast(id).ok_or("That roast no longer exists")?;
        let bytes = match kind {
            ExportKind::Json => serde_json::to_vec_pretty(&roast).map_err(|e| e.to_string())?,
            ExportKind::Csv => caldera_store::csv::log(&roast, self.settings.ror_window_s).into_bytes(),
        };
        std::fs::write(to, bytes).map_err(io_err("write the file"))
    }

    pub fn export_all(&self, to: &Path) -> Result<(), String> {
        self.store.export_zip(to).map_err(io_err("export"))
    }

    /// Switches to another data folder. Nothing is moved.
    pub fn set_data_dir(&mut self, dir: &Path) -> Result<(), String> {
        if matches!(self.session.phase(), Phase::Roasting | Phase::Cooling) {
            return Err("Finish or discard the current roast first".into());
        }
        let store = Store::open(dir).map_err(io_err("open that folder"))?;
        // The machine stays configured when the new folder has no settings of its own.
        let mut settings = store.load_settings().map_err(io_err("read settings"))?;
        if settings.machine.is_none() {
            settings = self.settings.clone();
            store.save_settings(&settings).map_err(io_err("save settings"))?;
        }
        self.rules = store.load_rules().map_err(io_err("read the rules"))?;
        self.profiles = store.load_profiles().map_err(io_err("read the profiles"))?;
        self.unsaved = store.unsaved();
        (self.registry, self.machine_problems) = roasters(&store);
        self.store = store;
        self.reload_roasts();
        self.record_versions();
        self.settings = settings;
        self.session.set_settings(self.settings.clone());
        self.session.set_rules(self.rules.clone());
        let setup = self.session.setup().clone();
        self.apply_setup(setup);
        self.emit_library();
        self.emit_state();
        Ok(())
    }

    fn recover(&mut self, accept: bool) -> Result<(), String> {
        if self.session.phase() != Phase::Idle {
            return Err("Finish the current roast first".into());
        }
        if self.unsaved.is_empty() {
            return Ok(());
        }
        let (key, roast) = self.unsaved.remove(0);
        if accept {
            let batch = self.next_batch();
            self.meta = Some(RoastMeta { key, batch, started_at: roast.started_at.clone() });
            let now = self.now();
            self.session.restore(now, roast);
        } else {
            self.store.clear_autosave(&key).map_err(io_err("remove the autosave"))?;
        }
        Ok(())
    }
}
