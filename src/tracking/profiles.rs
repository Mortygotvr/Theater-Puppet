//! Tracking profiles: the whole tracking setup under a name (which inputs
//! are on, what drives what, how it feels, and each Puppet's own picks,
//! controller and desk), changed in one click from the Tracking Profiles
//! dock (theater-scripts/puppet_profiles_dock.rhai).
//!
//! Kept in plugin_config/theater-puppet/tracking_profiles.json. What belongs
//! to the place rather than to a way of tracking is in none of them, and
//! stays as it is when they change: the addresses and ports, the pairing
//! code, the Python used, the user's height (SHARED).
//!
//! A profile changes only when it's saved: settings changed since are
//! "changed" (the dock offers to save or undo them).

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::config;

/// The settings no profile has (a path into tracking.json)
const SHARED: &[&[&str]] = &[
    &["ifacialmocap", "ip"],
    &["ifacialmocap", "port"],
    &["telemetry", "ip"],
    &["telemetry", "port"],
    &["network", "port"],
    &["network", "code"],
    &["python"],
    &["user_height"],
];

/// A Puppet's settings no profile has: its animations aren't tracking
const NOT_TRACKING: &[&str] = &["animation_folder"];

const LONGEST_NAME: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// tracking.json's settings, without SHARED
    pub tracking: Map<String, Value>,
    /// Each Puppet source's own settings, by its name in OBS
    pub puppets: BTreeMap<String, Map<String, Value>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    /// The one last saved or changed to ("": none)
    pub active: String,
    pub profiles: Vec<Profile>,
}

/// The setup as it is now: what a profile saves, and is compared with
#[derive(Clone, Debug, Default, PartialEq)]
struct Setup {
    tracking: Map<String, Value>,
    puppets: BTreeMap<String, Map<String, Value>>,
}

impl Profiles {
    fn place(&self, name: &str) -> Result<usize, String> {
        self.profiles.iter().position(|p| p.name == name).ok_or_else(|| format!("no profile \"{name}\""))
    }

    /// A name for a profile, tidied: not empty, and no other profile's
    /// (`but`: the one being renamed)
    fn free_name(&self, name: &str, but: Option<usize>) -> Result<String, String> {
        let name: String = name.trim().chars().take(LONGEST_NAME).collect();
        if name.is_empty() {
            return Err("give it a name first".into());
        }
        match self.profiles.iter().enumerate().find(|(i, p)| Some(*i) != but && p.name.to_lowercase() == name.to_lowercase()) {
            Some((_, p)) => Err(format!("there's already a profile \"{}\"", p.name)),
            None => Ok(name),
        }
    }

    fn add(&mut self, name: &str, now: Setup) -> Result<(), String> {
        let name = self.free_name(name, None)?;
        self.active = name.clone();
        self.profiles.push(Profile { name, tracking: now.tracking, puppets: now.puppets });
        Ok(())
    }

    /// The setup now into a profile it has. A Puppet that isn't there now
    /// (another scene collection's) keeps what was saved for it
    fn save(&mut self, name: &str, now: Setup) -> Result<(), String> {
        let i = self.place(name)?;
        self.profiles[i].tracking = now.tracking;
        self.profiles[i].puppets.extend(now.puppets);
        self.active = name.to_string();
        Ok(())
    }

    fn rename(&mut self, name: &str, to: &str) -> Result<(), String> {
        let i = self.place(name)?;
        let to = self.free_name(to, Some(i))?;
        if self.active == name {
            self.active = to.clone();
        }
        self.profiles[i].name = to;
        Ok(())
    }

    fn delete(&mut self, name: &str) -> Result<(), String> {
        let i = self.place(name)?;
        self.profiles.remove(i);
        if self.active == name {
            self.active.clear();
        }
        Ok(())
    }
}

/// A profile's setting and the one now are the same (a number written to the
/// file and read back can differ in its last digit; one the profile has not,
/// newer than it, doesn't count)
fn same(saved: &Value, now: &Value) -> bool {
    match (saved, now) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap_or(0.0) - b.as_f64().unwrap_or(0.0)).abs() < 1e-5,
        (Value::Object(a), Value::Object(b)) => same_map(a, b),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        _ => saved == now,
    }
}

fn same_map(saved: &Map<String, Value>, now: &Map<String, Value>) -> bool {
    saved.iter().all(|(k, v)| now.get(k).is_none_or(|n| same(v, n)))
}

/// The setup isn't as the profile saved it (Puppets not there now aside)
fn changed(p: &Profile, now: &Setup) -> bool {
    !same_map(&p.tracking, &now.tracking) || p.puppets.iter().any(|(name, saved)| now.puppets.get(name).is_some_and(|n| !same_map(saved, n)))
}

/// tracking.json's settings without SHARED
fn profiled(config: &config::Config) -> Map<String, Value> {
    let Ok(Value::Object(mut out)) = serde_json::to_value(config) else { return Map::new() };
    for path in SHARED {
        match path {
            [key] => {
                out.remove(*key);
            }
            [group, key] => {
                if let Some(Value::Object(g)) = out.get_mut(*group) {
                    g.remove(*key);
                }
            }
            _ => {}
        }
    }
    out
}

/// `config` with the profile's settings over it (the rest, SHARED, left as it is)
fn over(config: &config::Config, p: &Profile) -> Result<config::Config, String> {
    let mut all = serde_json::to_value(config).map_err(|e| e.to_string())?;
    super::dock::merge(&mut all, &p.tracking);
    let mut c: config::Config = serde_json::from_value(all).map_err(|e| format!("\"{}\" can't be read: {e}", p.name))?;
    if c.network.enabled && c.network.code.trim().is_empty() {
        c.network.code = super::network::new_code();
    }
    Ok(c)
}

fn setup_now() -> Setup {
    let puppets = crate::parts::sources()
        .into_iter()
        .filter_map(|(source, name)| match crate::source::avatar_settings(source) {
            Value::Object(mut s) => {
                s.retain(|k, _| !NOT_TRACKING.contains(&k.as_str()));
                (!s.is_empty()).then_some((name, s))
            }
            _ => None,
        })
        .collect();
    Setup { tracking: profiled(&config::get()), puppets }
}

/// Changes to a profile: each Puppet's own settings, then every Puppet's
fn apply(p: &Profile) -> Result<(), String> {
    let config = over(&config::get(), p)?;
    for (source, name) in crate::parts::sources() {
        let Some(saved) = p.puppets.get(&name) else { continue };
        let Value::Object(now) = crate::source::avatar_settings(source) else { continue };
        // Only what differs: a Puppet already as saved isn't touched
        let values: Map<String, Value> = saved.iter().filter(|(k, v)| now.get(*k).is_some_and(|n| !same(v, n))).map(|(k, v)| (k.clone(), v.clone())).collect();
        if !values.is_empty() {
            crate::source::set_avatar_settings(source, &values)?;
        }
    }
    config::set(config);
    Ok(())
}

static PROFILES: Mutex<Option<Profiles>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::config_dir().join("tracking_profiles.json")
}

fn load() -> Profiles {
    if cfg!(test) {
        return Profiles::default();
    }
    let Ok(text) = std::fs::read_to_string(file()) else { return Profiles::default() };
    serde_json::from_str(&text).unwrap_or_else(|e| {
        // Kept aside: the next save would write over it
        let aside = file().with_extension("json.unreadable");
        let _ = std::fs::rename(file(), &aside);
        crate::log(&format!("[Puppet] ⚠️ Tracking profiles: the file can't be read ({e}); kept as {}", aside.display()));
        Profiles::default()
    })
}

/// Written beside, then put in its place: never half a file
fn store(p: &Profiles) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    let beside = file().with_extension("json.new");
    std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, file())).map_err(|e| format!("can't write the profiles' file: {e}"))
}

/// The dock's `profile_…` actions (`name`, and `to` for a new name)
pub fn act(action: &str, name: &str, to: &str) -> Result<(), String> {
    let mut cached = PROFILES.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = cached.get_or_insert_with(load).clone();
    match action {
        "profile_new" => all.add(name, setup_now())?,
        "profile_save" => all.save(name, setup_now())?,
        "profile_rename" => all.rename(name, to)?,
        "profile_delete" => all.delete(name)?,
        "profile_use" => {
            let i = all.place(name)?;
            apply(&all.profiles[i])?;
            all.active = name.to_string();
        }
        _ => return Err(format!("no action \"{action}\"")),
    }
    // The file first: one that can't be written says so, and nothing seems saved
    store(&all)?;
    *cached = Some(all);
    crate::log(&format!("[Puppet] 🎭 Tracking profiles: {} \"{}\"", action.trim_start_matches("profile_"), if to.is_empty() { name } else { to }));
    Ok(())
}

/// What the dock shows: the profiles' names, the active one, whether the
/// settings changed since, and the Puppets it has nothing saved for
pub fn state() -> Value {
    let mut cached = PROFILES.lock().unwrap_or_else(|e| e.into_inner());
    let all = cached.get_or_insert_with(load);
    let active = all.profiles.iter().find(|p| p.name == all.active);
    let now = active.map(|_| setup_now()).unwrap_or_default();
    json!({
        "names": all.profiles.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
        "active": active.map_or("", |p| p.name.as_str()),
        "changed": active.is_some_and(|p| changed(p, &now)),
        "unsaved_puppets": active.map_or(Vec::new(), |p| now.puppets.keys().filter(|n| !p.puppets.contains_key(*n)).cloned().collect::<Vec<_>>()),
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Pick, Source};
    use super::*;
    use crate::tracking::config::Config;

    fn setup(c: &Config, arms: &str) -> Setup {
        let own = json!({ "tracked": true, "assign.Arms": arms, "desk_up": 0.1 });
        Setup { tracking: profiled(c), puppets: [("Morty".to_string(), own.as_object().unwrap().clone())].into() }
    }

    #[test]
    fn a_profile_brings_its_setup_back_and_leaves_the_addresses() {
        let mut vr = Config { steamvr: true, smoothing: 0.3, user_height: 1.6, ..Config::default() };
        vr.assign.arms = Pick::Only(Source::SteamVr);
        vr.ifacialmocap.enabled = true;
        vr.ifacialmocap.ip = "192.168.1.20".into();
        let mut all = Profiles::default();
        all.add(" VR ", setup(&vr, "SteamVr")).unwrap();
        assert_eq!((all.active.as_str(), all.profiles[0].name.as_str()), ("VR", "VR"));
        // As the file gives it back
        let all: Profiles = serde_json::from_str(&serde_json::to_string(&all).unwrap()).unwrap();
        assert!(!changed(&all.profiles[0], &setup(&vr, "SteamVr")));
        assert!(!serde_json::to_string(&all).unwrap().contains("192.168.1.20"));
        // From the desk, the phone's address and the height changed since
        let mut desk = Config { user_height: 1.8, ..Config::default() };
        desk.assign.arms = Pick::Only(Source::Desk);
        desk.ifacialmocap.ip = "192.168.1.77".into();
        desk.network.code = "123456".into();
        assert!(changed(&all.profiles[0], &setup(&desk, "SteamVr")));
        let back = over(&desk, &all.profiles[0]).unwrap();
        assert!(back.steamvr && back.ifacialmocap.enabled);
        assert_eq!((back.assign.arms, back.smoothing), (Pick::Only(Source::SteamVr), 0.3));
        assert_eq!((back.ifacialmocap.ip.as_str(), back.network.code.as_str(), back.user_height), ("192.168.1.77", "123456", 1.8));
        assert!(!changed(&all.profiles[0], &setup(&back, "SteamVr")));
    }

    #[test]
    fn a_puppets_own_pick_counts_as_a_change() {
        let c = Config::default();
        let mut all = Profiles::default();
        all.add("Desk", setup(&c, "Desk")).unwrap();
        assert!(!changed(&all.profiles[0], &setup(&c, "Desk")));
        assert!(changed(&all.profiles[0], &setup(&c, "Leap")));
        // Not there now (another scene collection): no change, and kept when saved
        let gone = Setup { tracking: profiled(&c), puppets: BTreeMap::new() };
        assert!(!changed(&all.profiles[0], &gone));
        all.save("Desk", gone).unwrap();
        assert_eq!(all.profiles[0].puppets["Morty"]["assign.Arms"], "Desk");
    }

    #[test]
    fn names_are_one_profiles_only() {
        let c = Config::default();
        let mut all = Profiles::default();
        all.add("Desk", setup(&c, "")).unwrap();
        all.add("VR", setup(&c, "")).unwrap();
        assert!(all.add("  ", setup(&c, "")).is_err());
        assert!(all.add("desk", setup(&c, "")).is_err());
        assert!(all.rename("VR", "DESK").is_err());
        // Its own name in other letters is fine, and stays the active one
        all.rename("VR", "vr").unwrap();
        assert_eq!(all.active, "vr");
        all.delete("vr").unwrap();
        assert_eq!((all.active.as_str(), all.profiles.len()), ("", 1));
        assert!(all.save("vr", setup(&c, "")).is_err());
    }
}
