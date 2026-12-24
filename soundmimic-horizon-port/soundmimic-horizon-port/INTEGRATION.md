# Horizon adapter checklist

This document is the handoff contract for the mod-specific layer.

## Hook mapping

Use the current `horizon-mod-api` version declared by the generated native
project. At a high level, connect the following events to
`HorizonEventAdapter`:

| Horizon event family | Port-core call | Apply result |
|---|---|---|
| `movement_input` | `block_movement(core, forward, strafe)` | Zero horizontal input when true. |
| `interaction_key_mapping_triggered` | `action(core, ActionAttempt { kind, target_key })` | Cancel the interaction when `ActionDecision::Cancel`. |
| `play_sound` | `sound_started(core, sound_id, looping, lockable, source_is_relative, distance, now_seconds)` | Keep original, substitute stored PCM, or suppress and optionally open the challenge. |
| client tick / challenge UI | drive recorder state and prompt timers | Render the record/score/unlock flow. |

Do not treat every sound as lockable. Preserve upstream exclusions for looping
sounds, music, records, UI audio, explicitly ignored sounds and spammy events.
Only prompt for a spatial source within `sound_prompt_radius`.

## Recording submission path

1. Resolve the challenge key, owner identity and its role aliases from the
   current game context.
2. Decode the target sound to mono float samples and retain its actual sample
   rate.
3. Capture mono signed PCM16 little-endian at the challenge rate, capped at
   six seconds. The Forge default is 22,050 Hz, so its capture ceiling is
   264,600 bytes (`MAX_CAPTURE_PCM_BYTES`). `MAX_PCM_BYTES` (268,696) is the
   separate upper bound accepted by the stored-voice/network record format.
4. Call `MimicCore::submit_pcm16_take(...)`.
5. On an accepted take, serialize the resulting `StoredVoice` with
   `encode_compatible`, save it under the current world's data-files root and
   synchronize it to that world's players.
6. On playback, retrieve `voice.pcm` and `voice.sample_rate`; do not reinterpret
   it as an Ogg asset or as the mixer's current output rate.

## Storage/network boundary

The original server kept voice files and unlock state per world, and supported
first-take-wins or newest-passing-take semantics. Store `.voice` records under
the Horizon server host's world-scoped data-files API. Keep owner/unlock state
server-authoritative; do not trust a client-supplied “passed” boolean. The
server should re-run validation for payload size, even PCM byte length and
sample-rate range before accepting a transferred record.

## Security and user permissions

Native mods execute with the permissions of the user running Horizon. Request
microphone access only when a challenge is actively recording, stop capture
when the challenge ends, and explain clearly which recorded audio is shared
with other players in the current world.
