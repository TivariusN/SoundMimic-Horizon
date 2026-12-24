//! SoundMimic 1.0.2 client/server defaults and sound ignore rules.

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub require_match: bool,
    pub pass_threshold: f32,
    /// Empty selects the system/default microphone in the host adapter.
    pub microphone: String,
    pub lock_walking: bool,
    pub lock_attacking: bool,
    pub lock_mining: bool,
    pub lock_placing: bool,
    pub lock_using_blocks: bool,
    pub lock_items: bool,
    pub lock_all_sounds: bool,
    pub sound_prompt_radius: f32,
    pub sound_reprompt_seconds: u32,
    pub ignored_sounds: Vec<String>,
    pub sound_prompt_gap_seconds: u32,
    pub ignore_spammy_sounds: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            require_match: true,
            pass_threshold: 50.0,
            microphone: String::new(),
            lock_walking: true,
            lock_attacking: true,
            lock_mining: true,
            lock_placing: true,
            lock_using_blocks: true,
            lock_items: true,
            lock_all_sounds: true,
            sound_prompt_radius: 16.0,
            sound_reprompt_seconds: 60,
            ignored_sounds: Vec::new(),
            sound_prompt_gap_seconds: 30,
            ignore_spammy_sounds: true,
        }
    }
}

impl Config {
    /// Clamp editable settings to sane values before applying them.
    pub fn sanitize(&mut self) {
        if !self.pass_threshold.is_finite() {
            self.pass_threshold = 50.0;
        }
        self.pass_threshold = self.pass_threshold.clamp(0.0, 100.0);
        if !self.sound_prompt_radius.is_finite() {
            self.sound_prompt_radius = 16.0;
        }
        self.sound_prompt_radius = self.sound_prompt_radius.clamp(0.0, 128.0);
        self.sound_reprompt_seconds = self.sound_reprompt_seconds.min(86_400);
        self.sound_prompt_gap_seconds = self.sound_prompt_gap_seconds.min(86_400);
        self.microphone = self.microphone.trim().to_owned();
        self.ignored_sounds.retain(|entry| !entry.trim().is_empty());
    }

    pub fn is_ignored_sound(&self, sound_id: &str) -> bool {
        let path = sound_id
            .split_once(':')
            .map(|(_, path)| path)
            .unwrap_or(sound_id);
        self.ignored_sounds
            .iter()
            .any(|pattern| sound_pattern_match(pattern, sound_id, path))
            || (self.ignore_spammy_sounds
                && SPAMMY_SOUNDS
                    .iter()
                    .any(|pattern| sound_pattern_match(pattern, sound_id, path)))
    }
}

/// The world owner chooses whether an accepted recording is immutable or can
/// be replaced by a later passing take. The original implementation stores
/// this as the world's `firstComeFirstServed` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorePolicy {
    FirstTakeWins,
    LatestPassingTakeWins,
}

impl Default for StorePolicy {
    fn default() -> Self {
        Self::FirstTakeWins
    }
}

pub const SPAMMY_SOUNDS: [&str; 16] = [
    "entity.experience_orb.*",
    "entity.experience_bottle.*",
    "entity.player.levelup",
    "entity.player.attack.*",
    "entity.player.hurt",
    "entity.generic.hurt",
    "entity.player.burp",
    "entity.player.breath",
    "entity.arrow.hit",
    "entity.arrow.hit_player",
    "item.shield.block",
    "entity.generic.explode",
    "weather.*",
    "block.sand.idle",
    "block.deadbush.idle",
    "block.dry_grass.ambient",
];

/// Minimal glob matcher: `*` matches any sequence (including an empty one).
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    let p = pattern.as_bytes();
    let v = value.as_bytes();
    let (mut pi, mut vi) = (0, 0);
    let mut star = None;
    let mut retry_value = 0;

    while vi < v.len() {
        if pi < p.len() && p[pi] == v[vi] {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            pi += 1;
            retry_value = vi;
        } else if let Some(star_index) = star {
            pi = star_index + 1;
            retry_value += 1;
            vi = retry_value;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// Mirrors the Java matcher: a trailing `*` is a prefix match; otherwise the
/// whole sound ID must match. Patterns are checked both with and without the
/// namespace (for example `minecraft:entity.player.hurt` / `entity.player.hurt`).
fn sound_pattern_match(pattern: &str, full_id: &str, path: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        full_id.starts_with(prefix) || path.starts_with(prefix)
    } else {
        pattern == full_id || pattern == path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_forge_defaults() {
        let config = Config::default();
        assert!(config.require_match);
        assert_eq!(config.pass_threshold, 50.0);
        assert_eq!(config.sound_prompt_radius, 16.0);
        assert_eq!(config.sound_reprompt_seconds, 60);
        assert_eq!(config.sound_prompt_gap_seconds, 30);
        assert!(config.lock_walking && config.lock_all_sounds);
    }

    #[test]
    fn wildcard_patterns_match_sound_ids() {
        assert!(wildcard_match("weather.*", "weather.rain"));
        assert!(!wildcard_match("weather.*", "entity.player.hurt"));
        assert!(Config::default().is_ignored_sound("entity.experience_orb.pickup"));
        assert!(Config::default().is_ignored_sound("minecraft:entity.experience_orb.pickup"));
    }
}
