# Changelog

## v0.1.4

- **Fixed: double presses in mod menus.** With several mods installed, one tap of an arrow key,
  Enter, the D-pad or A / Cross could count twice (moving two rows, or selecting and then closing
  the menu). Built on VIper 08494111, which stops the controller copy that older mods needed from
  being read a second time; one updated mod with a menu fixes it for every mod menu.

## v0.1.3

- **New controller chord: View + D-pad down** (hold it, 600 ms) opens the mod menus, instead of L3 + R3, which also is the game's focus mode. Change it with `pad_menu_chord` under `[viper]` in this mod's settings (for example `"L3+R3"` for the old one), and `pad_menu_hold_ms` for the hold time. Every mod uses the same chord. Arrow keys and controller buttons count once in menus. New: `game_language` under `[viper]` runs the game in any of its 13 languages, Japanese included (VIper 3b3fe10f).

## v0.1.2

- **Controller menus work alongside every other mod**: **L3 + R3** opens the newest mod's "VIper Mods" picker even when older mods are installed, and while any mod menu is open the game gets no controller or menu-key input at all (B no longer punches, D-pad up no longer opens the phone) until you let go of the buttons. Native DualSense under every runtime, LARP included (VIper 707533a1).

## v0.1.1

- **Controller menus**: this mod's menu now works with a controller, a native DualSense included. Press **L3 + R3** to open it (with several mods, pick it in the "VIper Mods" list); the D-pad or left stick moves, A / Cross selects, B / Circle goes back, LB / RB change pages, and L3 + R3 closes it. `[viper] pad_menu = false` in its settings turns this off (VIper aa18256e).

## v0.1.0

- First release (experimental), an add-on for VIper VR 0.3.12 or later. A separate mod because
  VIper VR stays purely Xbox / PlayStation controller based.
- Quest / Touch controllers through VIper VR's OpenXR session (no second session): poses, grips,
  triggers, thumbsticks and buttons.
- Controller mapping: the controllers act as an Xbox controller (move, look and every button),
  with a per-button remappable layout, Left-Handed and a stick deadzone. Menu tap = Start, menu
  hold = Shift (right stick = D-pad, A = Back).
- Hand-aimed guns (experimental, off by default): hold the grip to raise the gun where your hand
  points, pull the trigger to fire.
- Not yet tested with a headset.
