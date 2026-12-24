//! Event decisions for a thin Horizon `Hooks` adapter.
//!
//! The Horizon hook implementation should translate native input and sound
//! events into these calls, then apply the returned decision to the event.
//! Keeping this module independent of SDK types lets it compile in isolation.

use std::collections::HashMap;

use crate::engine::{ActionKind, MimicCore};
use crate::voice::StoredVoice;

#[derive(Debug, Clone, Copy)]
pub struct ActionAttempt<'a> {
    pub kind: ActionKind,
    /// Resource/event key for the current entity, block, item or sound.
    pub target_key: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionDecision {
    Allow,
    Cancel,
}

#[derive(Debug)]
pub enum SoundDecision<'a> {
    /// The original engine sound should remain audible.
    PlayOriginal,
    /// Replace the engine sound with the stored microphone take.
    ReplaceStoredVoice(&'a StoredVoice),
    /// Suppress the sound; `request_recording` tells the UI whether to open a
    /// new challenge prompt on this event or whether it was rate-limited.
    Mute { request_recording: bool },
}

#[derive(Debug, Default)]
pub struct HorizonEventAdapter {
    last_prompt_for_key: HashMap<String, u64>,
    last_any_prompt: Option<u64>,
}

impl HorizonEventAdapter {
    pub fn action(&self, core: &MimicCore, attempt: ActionAttempt<'_>) -> ActionDecision {
        if core.should_block(attempt.kind, attempt.target_key) {
            ActionDecision::Cancel
        } else {
            ActionDecision::Allow
        }
    }

    /// Returns whether horizontal movement should be zeroed for this input
    /// frame. Jump/sneak and other controls remain untouched by this core.
    pub fn block_movement(&self, core: &MimicCore, forward: f32, strafe: f32) -> bool {
        (forward != 0.0 || strafe != 0.0) && core.should_block(ActionKind::Walk, "walk")
    }

    /// Decides whether a sound should be replaced or muted.
    ///
    /// `looping` should be passed as the event's loop flag. `lockable` should
    /// account for non-lockable sources (music/records), UI/music IDs and the
    /// configured ignored/spammy IDs. Existing voices are checked before the
    /// lockability filter, like the Forge implementation. `distance` is the
    /// source-to-player distance in blocks, when known. `now_seconds`
    /// is monotonic world/client time supplied by the host.
    pub fn sound_started<'a>(
        &mut self,
        core: &'a MimicCore,
        sound_id: &'a str,
        looping: bool,
        lockable: bool,
        source_is_relative: bool,
        distance: Option<f32>,
        now_seconds: u64,
    ) -> SoundDecision<'a> {
        if looping {
            return SoundDecision::PlayOriginal;
        }
        if let Some(voice) = core.voice_for(sound_id) {
            return SoundDecision::ReplaceStoredVoice(voice);
        }

        if !lockable || core.config.is_ignored_sound(sound_id) || !core.config.lock_all_sounds
        {
            return SoundDecision::PlayOriginal;
        }

        let within_radius = source_is_relative
            || distance.is_some_and(|d| d.is_finite() && d <= core.config.sound_prompt_radius);
        if !within_radius {
            // SoundMimic mutes lockable sounds outside the prompt radius too;
            // the radius controls the prompt, not whether the sound is muted.
            return SoundDecision::Mute {
                request_recording: false,
            };
        }

        let prompt_gap_ok = self
            .last_any_prompt
            .is_none_or(|last| now_seconds.saturating_sub(last) >= core.config.sound_prompt_gap_seconds as u64);
        let key_gap_ok = self
            .last_prompt_for_key
            .get(sound_id)
            .is_none_or(|last| now_seconds.saturating_sub(*last) >= core.config.sound_reprompt_seconds as u64);
        let request_recording = prompt_gap_ok && key_gap_ok;

        if request_recording {
            self.last_any_prompt = Some(now_seconds);
            self.last_prompt_for_key
                .insert(sound_id.to_owned(), now_seconds);
        }

        SoundDecision::Mute { request_recording }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_actions_until_the_role_is_unlocked() {
        let core = MimicCore::default();
        let adapter = HorizonEventAdapter::default();
        assert_eq!(
            adapter.action(
                &core,
                ActionAttempt {
                    kind: ActionKind::Attack,
                    target_key: "minecraft:entity.zombie.hurt",
                }
            ),
            ActionDecision::Cancel
        );
    }

    #[test]
    fn sound_prompt_rate_limits_but_keeps_locked_sound_muted() {
        let core = MimicCore::default();
        let mut adapter = HorizonEventAdapter::default();
        assert!(matches!(
            adapter.sound_started(&core, "minecraft:block.stone.break", false, true, false, Some(2.0), 100),
            SoundDecision::Mute { request_recording: true }
        ));
        assert!(matches!(
            adapter.sound_started(&core, "minecraft:block.stone.break", false, true, false, Some(2.0), 101),
            SoundDecision::Mute { request_recording: false }
        ));
        assert!(matches!(
            adapter.sound_started(&core, "minecraft:block.stone.break", false, true, false, Some(2.0), 160),
            SoundDecision::Mute { request_recording: true }
        ));
    }
    #[test]
    fn locked_sound_outside_prompt_radius_is_still_muted() {
        let core = MimicCore::default();
        let mut adapter = HorizonEventAdapter::default();
        assert!(matches!(
            adapter.sound_started(
                &core,
                "minecraft:block.stone.break",
                false,
                true,
                false,
                Some(40.0),
                100,
            ),
            SoundDecision::Mute { request_recording: false }
        ));
    }

}
