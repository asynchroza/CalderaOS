//! The data folder: plain JSON and CSV the user can open.

pub mod csv;

use caldera_core::maths::phases;
use caldera_core::model::*;
pub use caldera_core::profile::Profile;
use caldera_core::rules::{default_always_rules, default_safety_rule, Rule, SET_ALWAYS, SET_SAFETY};
use caldera_core::settings::{CooldownSettings, MachineConfig, Settings};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use ts_rs::TS;

/// A profile as it was, with its own automations. `profile.revision` numbers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfileVersion {
    pub saved_at: String,
    pub profile: Profile,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// One row of the History table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RoastSummary {
    pub id: String,
    pub batch: u32,
    pub started_at: String,
    pub coffee: String,
    pub profile_id: Option<String>,
    pub profile_revision: Option<u32>,
    pub green_weight_g: f64,
    pub roasted_weight_g: Option<f64>,
    pub loss_pct: Option<f64>,
    pub total_s: f64,
    pub dtr: Option<f64>,
    pub notes: String,
    /// Air temperature as the beans went in.
    pub charge_et: Option<f64>,
    pub soak_s: Option<f64>,
    pub batch_in_session: Option<u32>,
}

impl From<&Roast> for RoastSummary {
    fn from(r: &Roast) -> Self {
        let p = phases(&r.events, r.samples.last().map_or(0.0, |s| s.t));
        RoastSummary {
            id: r.id.clone(),
            batch: r.batch,
            started_at: r.started_at.clone(),
            coffee: r.coffee.clone(),
            profile_id: r.profile_id.clone(),
            profile_revision: r.profile_revision,
            green_weight_g: r.green_weight_g,
            roasted_weight_g: r.roasted_weight_g,
            loss_pct: r.weight_loss(),
            total_s: p.total,
            dtr: p.dtr,
            notes: r.notes.clone(),
            charge_et: r.samples.first().map(|s| s.et),
            soak_s: r.pre_charge.as_ref().and_then(|p| p.soak_seconds),
            batch_in_session: r.pre_charge.as_ref().map(|p| p.batch_in_session),
        }
    }
}

/// `machines/<id>.json`: connection and preheat values.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MachineFile {
    #[serde(flatten)]
    config: MachineConfig,
    preheat: Controls,
    /// Absent in files written before cool down existed.
    #[serde(default)]
    cooldown: Option<CooldownSettings>,
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

fn invalid(e: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

/// Ids become file names, so they may not wander out of their folder.
fn safe_id(id: &str) -> io::Result<&str> {
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then_some(id).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("bad id: {id}")))
}

/// Writes beside the target and renames, so a crash never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value).map_err(invalid)?)
}

/// `None` if the file is missing. A damaged file is kept as `.bad` instead of being overwritten.
fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(_) => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            fs::rename(path, bad)?;
            Ok(None)
        }
    }
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
}

impl Store {
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(&root)?;
        // Made up front so people can find where their own roaster files go.
        fs::create_dir_all(root.join("roasters"))?;
        Ok(Store { root })
    }

    /// The roaster definitions added by hand, as `(file name, contents)`.
    pub fn roaster_files(&self) -> Vec<(String, io::Result<String>)> {
        json_files(&self.root.join("roasters"))
            .into_iter()
            .map(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                (name, fs::read_to_string(path))
            })
            .collect()
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    // ----- settings -----

    fn machine_path(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.root.join("machines").join(format!("{}.json", safe_id(id)?)))
    }

    pub fn load_settings(&self) -> io::Result<Settings> {
        let mut s: Settings = read_json(&self.root.join("settings.json"))?.unwrap_or_default();
        if let Some(m) = &s.machine {
            if let Some(file) = read_json::<MachineFile>(&self.machine_path(&m.id)?)? {
                s.machine = Some(file.config);
                s.preheat = file.preheat;
                s.cooldown = file.cooldown.unwrap_or(s.cooldown);
            }
        }
        s.sanitise();
        Ok(s)
    }

    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        if let Some(config) = &s.machine {
            let file = MachineFile { config: config.clone(), preheat: s.preheat, cooldown: Some(s.cooldown) };
            write_json(&self.machine_path(&config.id)?, &file)?;
        }
        write_json(&self.root.join("settings.json"), s)
    }

    // ----- rules and profiles -----

    fn rules_path(&self, set: &str) -> io::Result<PathBuf> {
        Ok(self.root.join("rules").join(format!("{}.json", safe_id(set)?)))
    }

    /// All rules, writing the defaults on first use. The safety rule always exists.
    /// Gives a folder made by an earlier version the default rules that have appeared since.
    /// Each is offered once, noted in `defaults.json`, so that deleting it afterwards sticks.
    fn offer_new_defaults(&self) -> io::Result<()> {
        /// What every folder without a note was made with.
        const BEFORE_NOTES: &str = "g_drop_cool";
        let note = self.root.join("defaults.json");
        let path = self.rules_path(SET_ALWAYS)?;
        let existing: Option<Vec<Rule>> = read_json(&path)?;
        let offered: Option<Vec<String>> = read_json(&note)?;
        let defaults = default_always_rules();
        let all: Vec<String> = defaults.iter().map(|r| r.id.clone()).collect();
        match existing {
            None => write_json(&path, &defaults)?,
            Some(mut rules) => {
                let offered = offered.clone().unwrap_or_else(|| vec![BEFORE_NOTES.into()]);
                let new: Vec<Rule> = defaults
                    .into_iter()
                    .filter(|d| !offered.contains(&d.id) && rules.iter().all(|r| r.id != d.id))
                    .collect();
                if !new.is_empty() {
                    // First in the list, so that the user's own rules win where they disagree.
                    rules.splice(0..0, new);
                    write_json(&path, &rules)?;
                }
            }
        }
        if offered.as_ref() != Some(&all) {
            write_json(&note, &all)?;
        }
        Ok(())
    }

    pub fn load_rules(&self) -> io::Result<Vec<Rule>> {
        let safety = self.rules_path(SET_SAFETY)?;
        if read_json::<Vec<Rule>>(&safety)?.is_none_or(|rules| rules.is_empty()) {
            write_json(&safety, &vec![default_safety_rule()])?;
        }
        self.offer_new_defaults()?;
        let mut all = Vec::new();
        for path in json_files(&self.root.join("rules")) {
            let Some(set) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
            for mut rule in read_json::<Vec<Rule>>(&path)?.unwrap_or_default() {
                rule.set = set.clone();
                all.push(rule);
            }
        }
        Ok(all)
    }

    pub fn save_rules(&self, set: &str, rules: &[Rule]) -> io::Result<()> {
        write_json(&self.rules_path(set)?, &rules)
    }

    pub fn load_profiles(&self) -> io::Result<Vec<Profile>> {
        let mut out = Vec::new();
        for path in json_files(&self.root.join("profiles")) {
            out.extend(read_json::<Profile>(&path)?);
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        Ok(out)
    }

    pub fn save_profile(&self, p: &Profile) -> io::Result<()> {
        write_json(&self.root.join("profiles").join(format!("{}.json", safe_id(&p.id)?)), p)
    }

    /// `profiles/versions/<id>/<revision>.json`
    fn versions_dir(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.root.join("profiles").join("versions").join(safe_id(id)?))
    }

    /// The versions kept of one profile, oldest first.
    pub fn profile_versions(&self, id: &str) -> io::Result<Vec<ProfileVersion>> {
        let mut out = Vec::new();
        for path in json_files(&self.versions_dir(id)?) {
            out.extend(read_json::<ProfileVersion>(&path)?);
        }
        out.sort_by_key(|v| v.profile.revision);
        Ok(out)
    }

    pub fn save_profile_version(&self, v: &ProfileVersion) -> io::Result<()> {
        write_json(&self.versions_dir(&v.profile.id)?.join(format!("{}.json", v.profile.revision)), v)
    }

    pub fn delete_profile_version(&self, id: &str, revision: u32) -> io::Result<()> {
        fs::remove_file(self.versions_dir(id)?.join(format!("{revision}.json")))
    }

    // ----- roasts -----

    fn roast_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for year in fs::read_dir(self.root.join("roasts")).into_iter().flatten().flatten() {
            if year.path().is_dir() {
                out.extend(json_files(&year.path()));
            }
        }
        out
    }

    /// Every readable roast, newest first.
    pub fn roasts(&self) -> Vec<Roast> {
        let mut out: Vec<Roast> = self
            .roast_files()
            .iter()
            .filter_map(|p| serde_json::from_slice(&fs::read(p).ok()?).ok())
            .filter(|r: &Roast| r.format == ROAST_FORMAT)
            .collect();
        out.sort_by(|a, b| b.batch.cmp(&a.batch).then_with(|| b.started_at.cmp(&a.started_at)));
        out
    }

    pub fn roast(&self, id: &str) -> Option<Roast> {
        self.roasts().into_iter().find(|r| r.id == id)
    }

    pub fn next_batch(&self) -> u32 {
        self.roasts().first().map_or(1, |r| r.batch + 1)
    }

    /// `roasts/2026/2026-12-20_048.json`
    fn roast_path(&self, r: &Roast) -> PathBuf {
        let date: String = r.started_at.chars().take(10).filter(|c| c.is_ascii_digit() || *c == '-').collect();
        let year: String = date.chars().take(4).collect();
        self.root.join("roasts").join(year).join(format!("{date}_{:03}.json", r.batch))
    }

    /// Writes the roast and its CSV log.
    pub fn save_roast(&self, r: &Roast, ror_window: f64) -> io::Result<()> {
        let path = self.roast_path(r);
        write_json(&path, r)?;
        write_atomic(&path.with_extension("log.csv"), csv::log(r, ror_window).as_bytes())
    }

    // ----- autosave -----

    fn autosave_path(&self, key: &str) -> io::Result<PathBuf> {
        Ok(self.root.join("roasts").join(format!(".inprogress-{}.json", safe_id(key)?)))
    }

    pub fn autosave(&self, key: &str, roast: &Roast) -> io::Result<()> {
        write_json(&self.autosave_path(key)?, roast)
    }

    pub fn clear_autosave(&self, key: &str) -> io::Result<()> {
        match fs::remove_file(self.autosave_path(key)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Roasts that were never saved or discarded, with the key that clears each.
    pub fn unsaved(&self) -> Vec<(String, Roast)> {
        json_files(&self.root.join("roasts"))
            .iter()
            .filter_map(|p| {
                let key = p.file_stem()?.to_str()?.strip_prefix(".inprogress-")?.to_string();
                Some((key, serde_json::from_slice(&fs::read(p).ok()?).ok()?))
            })
            .collect()
    }

    // ----- export -----

    /// Everything except unfinished roasts, as one zip.
    pub fn export_zip(&self, to: &Path) -> io::Result<()> {
        let mut zip = zip::ZipWriter::new(fs::File::create(to)?);
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut queue: Vec<PathBuf> =
            ["settings.json", "defaults.json", "machines", "profiles", "rules", "roasters", "roasts"]
                .iter()
                .map(|n| self.root.join(n))
                .collect();
        while let Some(path) = queue.pop() {
            let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden || path == to {
                continue;
            }
            if path.is_dir() {
                queue.extend(fs::read_dir(&path)?.flatten().map(|e| e.path()));
            } else if path.is_file() {
                let name = path.strip_prefix(&self.root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                zip.start_file(name, options).map_err(io::Error::other)?;
                zip.write_all(&fs::read(&path)?)?;
            }
        }
        zip.finish().map_err(io::Error::other)?;
        Ok(())
    }

    /// Size of the data folder in bytes.
    pub fn size(&self) -> u64 {
        let mut queue = vec![self.root.clone()];
        let mut total = 0;
        while let Some(dir) = queue.pop() {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                match entry.metadata() {
                    Ok(m) if m.is_dir() => queue.push(entry.path()),
                    Ok(m) => total += m.len(),
                    Err(_) => {}
                }
            }
        }
        total
    }
}
