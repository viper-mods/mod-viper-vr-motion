# VIper VR Motion Controls (experimental)

Play GTA VI in VR with Quest / Touch motion controllers. An add-on for
[VIper VR](https://github.com/viper-mods/mod-viper-vr) (0.3.12 or later), which must be installed
and running.

## Why a separate mod

VIper VR is meant to stay purely Xbox / PlayStation controller based, so motion controls live
here instead of in VIper VR. Players who use a gamepad never get any of this; players who want
motion controls install this add-on next to VIper VR.

## How it works with VIper VR

A game can only have one OpenXR session, and VIper VR owns it. This add-on doesn't open its own:
it calls VIper VR's `motion.attach` export, and VIper VR then creates one action set for the hand
controllers on its session, syncs it every headset frame and writes the controllers' state into a
small shared block (`src/link.rs` is the reader; VIper VR's `src/motion_input.rs` the writer).
Without this add-on VIper VR creates nothing and behaves as before.

## Features

- **Controller mapping.** The Touch controllers act as an Xbox controller, so every situation
  (on foot, driving, the game's menus) works the way it does with a pad. A real controller keeps
  working alongside.

  | Touch                  | Xbox                    |
  |------------------------|-------------------------|
  | left stick             | left stick (move)       |
  | right stick            | right stick (look)      |
  | A / B / X / Y          | A / B / X / Y           |
  | left / right trigger   | LT / RT                 |
  | left / right grip      | LB / RB                 |
  | stick clicks           | L3 / R3                 |
  | menu (tap)             | Start                   |
  | menu (hold)            | Shift: right stick = D-pad, A = Back (View) |

  Every Xbox button can be given any Touch input in the menu (Button Layout). Left-Handed swaps
  the hands. Stick Deadzone is adjustable.
- **Hand-aimed guns (experimental, off by default).** On foot with a gun, hold the aiming hand's
  grip to raise the gun where the controller points; that hand's trigger fires (held: repeats).
  While you hold a gun on foot, that hand's grip and trigger belong to the gun and don't press
  RB / RT.

Settings are in the mod's menu and saved with the mod (`controls`, `hand_aim`, `left_handed`,
`deadzone`, `layout`).

## Status

Experimental. The mapping and the aiming maths are unit-tested; everything that needs a headset
(the OpenXR bindings on each runtime, the feel of the sticks, hand aim in the game) has not been
tested yet. Feedback is welcome in the VR thread on Discord.

The controllers reach the game through XInput: the add-on swaps the `XInputGetState` import of the
runtime that hosts the game (no code is patched; unloading puts it back). If the menu's Status row
says "no XInput import found", your runtime reads controllers another way and the mapping can't
reach the game yet; hand-aimed guns still work.

## Building

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked
```

The DLL is `target/x86_64-pc-windows-msvc/release/viper_vr_motion.dll`. Tests run on the host:
`cargo test --target <your host triple>`.

## Releasing

Bump `version` in `Cargo.toml`, add a `## v<version>` section to `CHANGELOG.md`, and merge the
change into `main` through a pull request. GitHub Actions builds and attests the DLL, and the
VIper marketplace publishes it after its checks. See
[docs/mod-repos.md](https://github.com/viper-community/viper/blob/main/docs/mod-repos.md).

Don't edit `.github/` or `CODEOWNERS`: they come from the VIper template.

## License

GPL-3.0-or-later. See `LICENSE`.

## Credits

- **bobinson** (`@sirbobinson`, [Discord](https://discord.com/users/733819417489702973)) — VR request & headset testing
