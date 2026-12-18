//! Hide the sprites of sessions that have been idle for too long (Settings: "Hide idle sessions after").
//! Idle time comes from Claude Code's own session registry (`statusUpdatedAt` while `status` is
//! `idle`), so it survives CodePets restarts; CodePets' own state timer is the fallback.
//! A hidden sprite comes back as soon as its session does something.
use std::path::Path;

pub const DEFAULT_HIDE_IDLE_AFTER_HOURS: u32 = 7 * 24;

/// When the registry says the session became idle (ms since epoch), from `<dir>/<pid>.json`.
pub fn registry_idle_since_ms(dir: &Path, pid: u32) -> Option<u64> {
    let text = std::fs::read_to_string(dir.join(format!("{pid}.json"))).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    if v.get("status").and_then(|s| s.as_str()) != Some("idle") { return None; }
    v.get("statusUpdatedAt").and_then(|t| t.as_u64())
}

/// Seconds the sprite has been idle, or `None` when it is not idle.
pub fn idle_secs(is_idle: bool, since_secs: u64, registry_idle_since_ms: Option<u64>, now_ms: u64) -> Option<u64> {
    if !is_idle { return None; }
    let registry = registry_idle_since_ms.filter(|t| *t <= now_ms).map(|t| (now_ms - t) / 1000).unwrap_or(0);
    Some(since_secs.max(registry))
}

/// Idle longer than the threshold; a threshold of 0 hours means never hide.
pub fn too_idle(idle_secs: Option<u64>, after_hours: u32) -> bool {
    after_hours > 0 && idle_secs.is_some_and(|s| s > after_hours as u64 * 3600)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// What a sprite needs to tint itself: how long it has been idle (`None` while busy) and after how
/// long it is fully "stale" (the hide threshold, or a week when hiding is off).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct IdleInfo { pub idle_secs: Option<u64>, pub stale_after_secs: u64 }

pub fn idle_info(is_idle: bool, since_secs: u64, registry_idle_since_ms: Option<u64>, now_ms: u64, hide_after_hours: u32) -> IdleInfo {
    let hours = if hide_after_hours == 0 { DEFAULT_HIDE_IDLE_AFTER_HOURS } else { hide_after_hours };
    IdleInfo { idle_secs: idle_secs(is_idle, since_secs, registry_idle_since_ms, now_ms), stale_after_secs: hours as u64 * 3600 }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW_MS: u64 = 1_800_000_000_000;
    const H: u64 = 3600;

    #[test] fn idle_time_comes_from_the_registry_when_it_knows_more() {
        let three_days_ago = NOW_MS - 72 * H * 1000;
        assert_eq!(idle_secs(true, 60, Some(three_days_ago), NOW_MS), Some(72 * H), "CodePets restarted a minute ago");
        assert_eq!(idle_secs(true, 600, None, NOW_MS), Some(600), "no registry entry: our own timer");
        assert_eq!(idle_secs(true, 600, Some(NOW_MS + 5000), NOW_MS), Some(600), "a clock in the future is ignored");
    }
    #[test] fn a_busy_sprite_is_never_idle() {
        assert_eq!(idle_secs(false, 999_999, Some(0), NOW_MS), None);
    }
    #[test] fn hides_only_past_the_threshold_and_never_when_it_is_zero() {
        assert!(!too_idle(Some(168 * H), 168));
        assert!(too_idle(Some(168 * H + 1), 168));
        assert!(!too_idle(None, 168), "not idle");
        assert!(!too_idle(Some(u64::MAX), 0), "0 = never hide");
    }
    #[test] fn reads_the_idle_moment_from_the_session_registry() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("101.json"), r#"{"pid":101,"status":"idle","statusUpdatedAt":1797325513185}"#).unwrap();
        std::fs::write(d.path().join("102.json"), r#"{"pid":102,"status":"busy","statusUpdatedAt":1797325513185}"#).unwrap();
        std::fs::write(d.path().join("103.json"), "not json").unwrap();
        assert_eq!(registry_idle_since_ms(d.path(), 101), Some(1797325513185));
        assert_eq!(registry_idle_since_ms(d.path(), 102), None, "busy, not idle");
        assert_eq!(registry_idle_since_ms(d.path(), 103), None);
        assert_eq!(registry_idle_since_ms(d.path(), 104), None, "no file");
    }
    #[test] fn defaults_to_one_week() { assert_eq!(DEFAULT_HIDE_IDLE_AFTER_HOURS, 168); }

    #[test] fn a_sprite_is_fully_stale_at_the_hide_threshold_or_after_a_week_when_hiding_is_off() {
        let i = idle_info(true, 60, Some(NOW_MS - 3 * H * 1000), NOW_MS, 24);
        assert_eq!(i, IdleInfo { idle_secs: Some(3 * H), stale_after_secs: 24 * H });
        assert_eq!(idle_info(true, 60, None, NOW_MS, 0).stale_after_secs, 168 * H);
        assert_eq!(idle_info(false, 60, Some(0), NOW_MS, 24).idle_secs, None, "busy: not idle at all");
    }
}
