//! Game-independent state machine for action gates, recording submissions and voices.

use std::collections::{HashMap, HashSet};

use crate::audio::{self, Analysis};
use crate::config::{Config, StorePolicy};
use crate::voice::{StoredVoice, VoiceError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    Walk,
    Attack,
    Mine,
    Place,
    UseBlock,
    UseItem,
    Sound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreResult {
    Saved,
    ExistingTakeKept,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Submission {
    pub analysis: Analysis,
    pub accepted: bool,
    pub store_result: Option<StoreResult>,
}

#[derive(Debug, Clone)]
pub struct MimicCore {
    pub config: Config,
    pub store_policy: StorePolicy,
    unlocked: HashSet<String>,
    voices: HashMap<String, StoredVoice>,
    alias_to_key: HashMap<String, String>,
}

impl Default for MimicCore {
    fn default() -> Self {
        Self::new(Config::default(), StorePolicy::default())
    }
}

impl MimicCore {
    pub fn new(mut config: Config, store_policy: StorePolicy) -> Self {
        config.sanitize();
        Self {
            config,
            store_policy,
            unlocked: HashSet::new(),
            voices: HashMap::new(),
            alias_to_key: HashMap::new(),
        }
    }

    pub fn unlocked_keys(&self) -> impl Iterator<Item = &str> {
        self.unlocked.iter().map(String::as_str)
    }

    pub fn voices(&self) -> impl Iterator<Item = &StoredVoice> {
        self.voices.values()
    }

    pub fn load_unlocked<I, S>(&mut self, keys: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.unlocked.extend(keys.into_iter().map(Into::into));
    }

    pub fn load_voice(&mut self, voice: StoredVoice) -> Result<(), VoiceError> {
        voice.validate()?;
        let key = voice.key.clone();
        self.replace_alias_mappings(&key, &voice.aliases);
        self.voices.insert(key, voice);
        Ok(())
    }

    pub fn is_unlocked(&self, key_or_alias: &str) -> bool {
        if self.unlocked.contains(key_or_alias) {
            return true;
        }
        let canonical = self.resolve_key(key_or_alias);
        self.unlocked.contains(canonical)
            || (self.store_policy == StorePolicy::FirstTakeWins
                && self.voices.contains_key(canonical))
    }

    pub fn resolve_key<'a>(&'a self, key_or_alias: &'a str) -> &'a str {
        self.alias_to_key
            .get(key_or_alias)
            .map(String::as_str)
            .unwrap_or(key_or_alias)
    }

    pub fn voice_for(&self, key_or_alias: &str) -> Option<&StoredVoice> {
        let resolved = self.resolve_key(key_or_alias);
        self.voices
            .get(resolved)
            .or_else(|| self.voices.get(key_or_alias))
    }

    /// Returns true when the attempted action should be cancelled by the host.
    /// `target_key` should be the concrete entity/block/item/sound key where one
    /// exists; an empty key falls back to the corresponding role alias.
    pub fn should_block(&self, action: ActionKind, target_key: &str) -> bool {
        let enabled = match action {
            ActionKind::Walk => self.config.lock_walking,
            ActionKind::Attack => self.config.lock_attacking,
            ActionKind::Mine => self.config.lock_mining,
            ActionKind::Place => self.config.lock_placing,
            ActionKind::UseBlock => self.config.lock_using_blocks,
            ActionKind::UseItem => self.config.lock_items,
            ActionKind::Sound => self.config.lock_all_sounds,
        };
        if !enabled {
            return false;
        }

        let role = role_key(action);
        let concrete_unlocked = !target_key.is_empty() && self.is_unlocked(target_key);
        let role_unlocked = self.is_unlocked(role);
        !(concrete_unlocked || role_unlocked)
    }

    /// Handles the analysis/acceptance portion after the Horizon audio backend
    /// has captured raw little-endian PCM16 samples.
    pub fn submit_pcm16_take(
        &mut self,
        key: impl Into<String>,
        owner: impl Into<String>,
        aliases: Vec<String>,
        capture_rate: u32,
        pcm: Vec<u8>,
        target_mono: &[f32],
        target_rate: u32,
    ) -> Result<Submission, VoiceError> {
        let key = key.into();
        let owner = owner.into();
        let take = audio::pcm16_to_float(&pcm);
        let analysis = audio::analyze(&take, capture_rate, target_mono, target_rate);
        let accepted = analysis.passes(self.config.require_match, self.config.pass_threshold);

        let store_result = if accepted {
            let voice = StoredVoice {
                key,
                owner,
                aliases,
                sample_rate: capture_rate,
                pcm,
            };
            Some(self.store_voice(voice)?)
        } else {
            None
        };

        Ok(Submission {
            analysis,
            accepted,
            store_result,
        })
    }

    /// Stores an already-validated passing take under the world's configured
    /// first-take/latest-take policy. Aliases point back to the canonical key.
    pub fn store_voice(&mut self, voice: StoredVoice) -> Result<StoreResult, VoiceError> {
        voice.validate()?;
        let key = voice.key.clone();

        // The server records an unlock for every player who submits a passing
        // take, even when first-take-wins means their audio does not replace
        // the world's already-saved voice.
        if self.store_policy == StorePolicy::FirstTakeWins && self.voices.contains_key(&key) {
            self.unlocked.insert(key);
            return Ok(StoreResult::ExistingTakeKept);
        }

        self.replace_alias_mappings(&key, &voice.aliases);
        self.voices.insert(key.clone(), voice);
        self.unlocked.insert(key);
        Ok(StoreResult::Saved)
    }

    fn replace_alias_mappings(&mut self, key: &str, aliases: &[String]) {
        if let Some(previous) = self.voices.get(key) {
            for old_alias in &previous.aliases {
                if self.alias_to_key
                    .get(old_alias)
                    .is_some_and(|mapped| mapped.as_str() == key) {
                    self.alias_to_key.remove(old_alias);
                }
            }
        }
        for alias in aliases {
            self.alias_to_key.insert(alias.clone(), key.to_owned());
        }
    }
}

pub const fn role_key(action: ActionKind) -> &'static str {
    match action {
        ActionKind::Walk => "walk",
        ActionKind::Attack => "hit",
        ActionKind::Mine => "mine",
        ActionKind::Place => "place",
        ActionKind::UseBlock => "use",
        ActionKind::UseItem => "item",
        ActionKind::Sound => "sound",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(key: &str, aliases: &[&str]) -> StoredVoice {
        StoredVoice {
            key: key.into(),
            owner: "test-owner".into(),
            aliases: aliases.iter().map(|s| (*s).into()).collect(),
            sample_rate: 22_050,
            pcm: vec![0x10, 0x00, 0x20, 0x00],
        }
    }

    #[test]
    fn role_and_concrete_keys_unlock_actions() {
        let mut core = MimicCore::default();
        assert!(core.should_block(ActionKind::Walk, ""));
        core.load_voice(voice("minecraft:entity.zombie.hurt", &["hit"])).unwrap();
        assert!(!core.should_block(ActionKind::Attack, "minecraft:entity.zombie.hurt"));
        assert!(!core.should_block(ActionKind::Attack, "minecraft:entity.skeleton.hurt"));
        assert!(core.should_block(ActionKind::Mine, "minecraft:block.stone.break"));
    }

    #[test]
    fn first_take_policy_does_not_replace_saved_voice_but_unlocks_submitter() {
        let mut core = MimicCore::default();
        assert_eq!(core.store_voice(voice("walk", &[])).unwrap(), StoreResult::Saved);
        let replacement = StoredVoice {
            pcm: vec![1, 0, 2, 0],
            ..voice("walk", &[])
        };
        assert_eq!(
            core.store_voice(replacement).unwrap(),
            StoreResult::ExistingTakeKept
        );
        assert!(core.is_unlocked("walk"));
    }

    #[test]
    fn latest_policy_requires_a_player_unlock_from_the_world_store() {
        let mut core = MimicCore::new(Config::default(), StorePolicy::LatestPassingTakeWins);
        core.load_voice(voice("walk", &[])).unwrap();
        assert!(!core.is_unlocked("walk"));
        core.load_unlocked(["walk"]);
        assert!(core.is_unlocked("walk"));
    }
}
