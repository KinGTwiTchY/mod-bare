# Changelog

## v0.1.2

- Fixed: v0.1.1 could make the player invisible. It took off every piece the wardrobe list did not
  name, and some of those pieces are body and skin meshes. Only pieces the list calls clothing come
  off again.
- Fixed: the player's clothes were missing from the clothing list, so the pants stayed on. The mod
  now reads the list again every 10 seconds while stripping is on, because the game adds clothes to
  it as they stream in. The player is checked again after each read.
- A piece the list does not name stays on, because it can be a body or skin mesh.

## v0.1.1

- Fixed: the player's pants stayed on. The game lists many of the player's own clothes with
  hashes the wardrobe catalog does not know, and the mod skipped them. Unknown items now come
  off like any other garment.
- Fixed: the mod no longer dresses a ped in an edited outfit. That call often failed with
  "the ped didn't change in time" and added GPU work. Each item now comes off with the direct
  per-item call.
- The mod description now says it takes clothes off every NPC, not the NPCs near the player.

## v0.1.0

- First release.
- Ctrl+F9 strips the player and every loaded NPC; Ctrl+F10 dresses the player again.
- Each switch-on saves the player's current clothes, so Ctrl+F10 puts back the latest outfit.
- Reads the game's wardrobe catalog, so body and skin parts stay on.
- New NPCs are stripped a few seconds after they load.
