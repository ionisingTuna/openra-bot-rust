# OpenRA Bot Rust

https://github.com/user-attachments/assets/e059960d-2863-42fe-b2f1-5473f9561432

[Watch the 8 second promo](promo/promo.mp4)

A desktop bot that plays the opening of an **offline Allied Red Alert skirmish** in [OpenRA](https://www.openra.net/). It deploys the MCV, places seven structures, and queues five light tanks. The placement loop waits for the game's `READY` label, tries another tile if the game rejects a placement, and stops if it cannot confirm a step. It does not read game memory or edit game files.

![OpenRA after the automated opener: the Allied base, two light tanks on the field and three remaining in the vehicle queue](gameplay.png)

*Captured from the bot's Linux run on OpenRA release-20250330. The local test used fast production and $20,000 starting cash; the game still enforced terrain and placement rules.*

## Quick start

1. Install [Rust](https://rustup.rs/) 1.88 or newer and OpenRA Red Alert. Live capture and input support Linux on **Xorg** and Windows. macOS and native Wayland are outside this MVP.
2. Run `cargo build --release --locked` from the repo. For the included profile, use English Red Alert release-20250330, 1280 × 720 windowed, UI scale 1, default camera zoom, and the default `F` (deploy) and `E` (buildings) shortcuts. Start an offline Allied skirmish with ample starting cash and open grass around the MCV. Use `Q` then `Home` to centre the camera on your starting unit if necessary. The profile is for the reference setup, not every OpenRA skin, team colour or map.
3. Run `cargo run --release --locked -- run --offline-skirmish`. Focus OpenRA and press and release `F8`. Press `Esc` or switch away to stop; the bot never refocuses the game. It exits after sending the tank orders.

Order: power plant, barracks, ore refinery, war factory, second power plant, second ore refinery, service depot, then five light tanks. Leave the camera and cursor alone while it's running. The bot doesn't fight, scout, manage its economy after the opener, or detect multiplayer automatically. `--offline-skirmish` is your acknowledgement to use it in a local game only.

## Check or tune a profile

```sh
cargo run --release --locked -- plan
cargo run --release --locked -- profile reference-profile
cargo run --release --locked -- capture openra-shot.png
cargo run --release --locked -- preflight openra-shot.png
cargo run --release --locked -- crop openra-shot.png my-template.png 1073 302 58 42
cargo run --release --locked -- match openra-shot.png my-template.png
```

`capture` uses the same `F8` focus check but sends no input. Capture the undeployed MCV first, then run `preflight` to check that the profile is complete and that its starting MCV crops match your saved screenshot. A successful preflight reports the centre and score; a mismatch exits nonzero without sending input. A pass does not check the later in-game screens. Put `--templates path/to/folder` on both `preflight` and `run` if using a custom profile. `preflight`, `crop`, `profile`, `plan` and `match` do not need a game window. Capture a new pair of images if the UI scale, language, terrain or zoom differs. Crop around the icon when idle and around its centre and `READY` label when done (roughly 38 × 17 pixels at UI scale 1). Name the ready crop `ready-` followed by the regular filename and check [the profile guide](reference-profile/README.md) for the names. Pass `--templates <folder>` to use your own profile.

- `--spacing 72` sets the first ring of placement candidates in client pixels; higher rings are tried if needed. Widen the spacing or choose a less cramped starting area if the placement loop stops.
- `--delay-scale 2` increases the time allowed for production without replacing the visual check. Use it on slow systems or slower game speeds.
- `--confidence` defaults to `0.85` for normal templates and at least `0.91` for `READY`; verify crops before lowering it. Use `--window-title` only if your version has a different exact title.
- `--legacy-timing` supports the old PNG-only profile without `READY` crops. It uses fixed waits and does not confirm or retry placement. This is a compatibility fallback, not the default.

```mermaid
flowchart TD
    A[Validate the PNG profile] --> B[Arm with F8 in the focused game]
    B --> C[Match the MCV and deploy]
    C --> D[Queue the next building]
    D --> E[Wait for its READY label]
    E --> F[Try an in-bounds placement]
    F --> G{READY still visible?}
    G -->|Yes, spots remain| F
    G -->|No, more buildings| D
    G -->|No, opener complete| H[Queue five light tanks]
    G -->|Yes, no more spots| I[Stop with an error]
```

## Verification

`cargo test --locked` covers build order, missing targets, cancellation, strict readiness, placement retries, and image matching. The full opening was tested in the actual Linux/X11 game with the fixture described above, including in-game rejection and placement retry. The Windows backend compiles and passes Clippy; Windows gameplay has not been tested. A refused click or missed icon leaves the match in its current state, so restart or continue manually rather than running the opener again in the same match.

This is a standalone rewrite of [the original OpenRA Bot](https://github.com/ionisingTuna/openra-bot). The game and game data are not included. The reference template crops and screenshot depict OpenRA; the MIT licence covers the Rust source.
