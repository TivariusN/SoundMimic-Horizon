# SoundMimic — Horizon Rust port core

This project is a Rust reimplementation of the portable gameplay/audio logic in
SoundMimic 1.0.2. It is intended to be embedded in a **native Horizon mod**.
It is not a Forge `.jar`, and this source-only crate is not itself a finished
`.hmod` package.

## What is ported

- PCM16 little-endian conversion, peak extraction and normalization.
- Activity-window detection, the 40-point amplitude envelope, Pearson shape
  correlation, duration/brightness comparison and the original 0–100 score.
- The original client defaults and spam/ignore sound patterns.
- Walk/attack/mine/place/block-use/item-use gate decisions and role aliases.
- First-take-wins or latest-passing-take voice storage policy.
- Sound replacement/muting and prompt-rate-limit decisions for an event hook.
- Read/write support for the Forge mod's `.voice` record layout, including
  Java modified UTF-8, so existing saved takes can be migrated. The codec
  accepts the original 268,696-byte stored-payload ceiling; the original default
  microphone capture itself was capped at six seconds (264,600 bytes at 22,050 Hz).

The Rust modules are SDK-independent and intentionally compile without
third-party crates. The `HorizonEventAdapter` is the bridge boundary: the
actual mod's `Hooks` implementation must translate Horizon events into its
methods and apply the returned decisions to the engine events.

## Build the portable core

With a Rust toolchain installed (this environment did not include `rustc` or
`cargo`, so these commands have not been run here):

```sh
cargo test
cargo build --release
```

This produces a Rust library, **not** a launcher-installable `.hmod`.

## Create the native Horizon mod shell

Use the official Horizon mod tool against the exact Horizon installation that
will load the mod:

```sh
cargo horizon-mod new ./soundmimic-horizon --template native
```

Then move/copy the modules in `src/` into the generated project's source tree,
wire `HorizonEventAdapter` into the generated `Hooks` implementation, and use
that project's generated manifest and SDK dependency. Keep the exact `game`,
`horizon`, and `mixins` commit pins generated for that installation. Do not copy
pins from another launcher build: native mods are built for a specific Horizon
revision.

## Required Horizon integration work

The game-side adapter still needs to provide four engine-specific pieces:

1. **Microphone capture:** capture mono PCM16 at the challenge target's sample
   rate (the Forge version used 22,050 Hz by default), capped at 6 seconds.
2. **Target sound decode:** resolve the game's weighted sound event, decode
   its Ogg/Vorbis asset, downmix to mono and feed samples to `MimicCore`.
3. **PCM playback:** play the captured PCM buffer for replaced game sounds,
   including spatial playback for world sources.
4. **World/network integration and UI:** persist voices/unlocks in world-scoped
   host data, synchronize accepted takes to players in the world, register the
   challenge UI/key binding, and detect the concrete entity/block/item role.

The Horizon hooks provide useful input and sound-event interception points, but
this core does not claim that those hooks alone provide raw microphone capture
or arbitrary PCM playback. Supply these through a compatible native audio
backend/bridge and keep it version-pinned with the generated native project.

## Data compatibility

`StoredVoice::encode_compatible` and `decode_compatible` implement the upstream
record layout:

- magic `0x534D5631` (`1397577265`), big-endian;
- Java `writeUTF` key and owner;
- big-endian alias count and Java `writeUTF` aliases;
- big-endian sample rate and PCM byte count;
- mono signed PCM16 little-endian payload.

The server-side world store should use Horizon's world-scoped data-files host,
not a process-global directory, to preserve the original per-world behavior.

## Upstream behavior notes

The uploaded JAR metadata identifies SoundMimic 1.0.2, Forge 67+, Minecraft
26.4.x, and MIT as its declared license. The port follows the behavior and
settings in that artifact; consult the upstream project/license before
redistributing the original mod's assets or other material not included here.
