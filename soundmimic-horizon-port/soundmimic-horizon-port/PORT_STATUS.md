# Port status

## Implemented in this source bundle

- Audio analysis and matching logic reimplemented in Rust.
- SoundMimic client configuration defaults and ignored/spammy sound filters.
- Pure action-gating decisions for movement, attack, mining, placement, block
  use, item use and sound events.
- Sound replacement/mute decision logic plus prompt rate limiting.
- Stored-voice data model and compatible `.voice` binary codec.
- World policy abstraction for first accepted take vs latest passing take.

## Not yet implemented / cannot be truthfully marked complete

- A native Horizon `Hooks` module compiled against a specific local game build.
- Microphone enumeration and raw PCM capture.
- Ogg/Vorbis asset resolution/decoding from the active game resource pack.
- Arbitrary PCM and 3D/spatial playback.
- Full challenge GUI, prompt rendering, key registration and client config UI.
- Per-world persistence, multiplayer upload/download messages and permissions.
- Concrete game-context mapping from hit results/entities/blocks/items to
  challenge keys and aliases.
- A built `.hmod`.

The blockers are version/environment specific: Horizon's native manifest pins
must match the user's exact local game/Horizon/mixin commits, and the supplied
runtime environment has no Rust/Cargo compiler. The Rust source therefore has
not been compiler-verified or test-run here. No build pins, successful test run,
or successful native build are fabricated in this bundle.
