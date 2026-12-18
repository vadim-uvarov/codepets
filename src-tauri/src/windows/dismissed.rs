//! Sprites the user dismissed, kept on disk so they stay away after CodePets restarts.
//! An entry is dropped when its agent goes away; entries of sessions that ended while CodePets
//! was not running are pruned after `KEEP_SECS`.
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

pub const KEEP_SECS: u64 = 7 * 24 * 3600;

pub struct Dismissed { map: BTreeMap<String, u64>, path: PathBuf }

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Dismissed {
    pub fn load(path: PathBuf, now: u64) -> Self {
        let mut map: BTreeMap<String, u64> = std::fs::read_to_string(&path).ok()
            .and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        map.retain(|_, at| now.saturating_sub(*at) <= KEEP_SECS);
        Self { map, path }
    }
    pub fn keys(&self) -> HashSet<String> { self.map.keys().cloned().collect() }
    pub fn add(&mut self, key: &str, now: u64) { self.map.insert(key.into(), now); self.save(); }
    pub fn remove(&mut self, key: &str) { if self.map.remove(key).is_some() { self.save(); } }
    fn save(&self) {
        if let Some(parent) = self.path.parent() { let _ = std::fs::create_dir_all(parent); }
        if let Err(e) = std::fs::write(&self.path, serde_json::to_string_pretty(&self.map).unwrap_or_default()) {
            log::warn!("cannot save dismissed sprites: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 1_800_000_000;

    #[test] fn a_dismissed_sprite_stays_dismissed_after_a_restart() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("dismissed.json");
        Dismissed::load(p.clone(), NOW).add("local:abc", NOW);
        assert!(Dismissed::load(p, NOW + 60).keys().contains("local:abc"));
    }
    #[test] fn removing_an_entry_is_saved_too() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("dismissed.json");
        let mut ds = Dismissed::load(p.clone(), NOW);
        ds.add("local:a", NOW); ds.add("local:b", NOW);
        ds.remove("local:a");
        assert_eq!(Dismissed::load(p, NOW).keys(), HashSet::from(["local:b".to_string()]));
    }
    #[test] fn entries_older_than_a_week_are_forgotten_on_load() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("dismissed.json");
        let mut ds = Dismissed::load(p.clone(), NOW);
        ds.add("local:old", NOW); ds.add("local:new", NOW + KEEP_SECS);
        let keys = Dismissed::load(p, NOW + KEEP_SECS + 1).keys();
        assert_eq!(keys, HashSet::from(["local:new".to_string()]));
    }
    #[test] fn a_missing_or_invalid_file_means_nothing_is_dismissed() {
        let d = tempfile::tempdir().unwrap();
        assert!(Dismissed::load(d.path().join("none.json"), NOW).keys().is_empty());
        let p = d.path().join("bad.json");
        std::fs::write(&p, "garbage").unwrap();
        assert!(Dismissed::load(p, NOW).keys().is_empty());
    }
}
