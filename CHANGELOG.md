# Changelog

## v0.1.10

- No change to what the mod does. The code is the same as v0.1.9.
- Added: the README now explains how to build a DLL with no local paths in it and still keep the
  `/NOENTRY` and `/NODEFAULTLIB` link flags. A build that loses those flags gets an entry point,
  and the launcher refuses it.
- Added: the release now holds `viper_bare.toml`, the default settings file, next to the DLL.

## v0.1.9

- Changed: the mod now keeps only hair, facial hair, tattoos, watches, necklaces and other
  jewellery, glasses and hats on. Every other clothing item comes off, including shoes, gloves,
  belts and bags, which the old rule sometimes left on.
- The pieces that stay on are dropped from the clothing list at read time. They never come off and
  are never the one item the mod leaves on when the game dresses a ped again.

## v0.1.8

- Fixed: the mod took hair and facial hair off peds. The game lists them as clothing, so they came
  off with the rest and left peds bald with no brows or beard. Hair and facial hair now stay on.
- They can no longer be the one item the mod leaves on when the game dresses a ped again, so a
  spare item is always a real garment or accessory.

## v0.1.7

- Fixed: NPCs could walk around dressed. The mod stopped checking a ped once it had no clothes
  left, and the game dresses such a ped again in default clothes a second or two later. The mod
  only looked at that ped again after a full rescan, so the default clothes stayed on.
- The mod now checks every bare ped on every pass, so those clothes come off at once. At most 24
  bare peds get this check per pass, and this budget is separate from the 12 new peds per pass.
- Fixed: a new ped could take the game handle of a ped that is gone, inherit its bare or spare
  state and keep one item on. The mod now drops the bare and spare state of peds that are gone,
  every 60 seconds.

## v0.1.6

- Fixed: the player's pants could stay on. The game dresses the player again (default jeans and
  a top) as soon as the last garment comes off. The mod checked the player only once per wardrobe
  read, so it did not see that and could not use its spare rule. It now checks the player on every
  pass, sees the re-dress, and keeps one item on so the game leaves the player alone.
- When the game dresses the player again, the mod logs `bare: the game dressed the player again;
  one item stays on now`.
- The mod now logs `bare: <hash> is still on after the take-off` when a garment it removed is
  still listed on the player at once. This tells a refused take-off from a re-dress.
- If the game re-dresses a ped, the spare item stays on when it is the ped's only garment: taking
  the last garment off makes the game dress the ped again.

## v0.1.5

- The mod no longer walks the whole wardrobe list every 10 seconds. That list rarely changes, and
  the walk reads every wardrobe piece in game memory.
- It now reads the list again only when a ped wears a piece the list does not name at all, because
  the game can add that piece to the list later. Two reads stay at least 30 seconds apart, so one
  unnamed piece cannot make the mod rebuild the list on every pass.

## v0.1.4

- The mod now takes every clothing item off. It only keeps one item on when it has seen the game
  dress a ped again after the ped lost every garment. It then keeps that ped's least visible item
  and stops stripping that ped, so no strip loop starts.
- It logs `bare: the game dressed a ped again; one item stays on that ped now` the first time this
  happens for each ped.

## v0.1.3

- Fixed: the player's pants stayed on. The mod's "leave one item on so the game does not re-dress
  the ped" rule picked that item by kind alone, and pants tied with the top, so the pants stayed
  and the top came off. The rule now only leaves a small item on: a necklace, watch, shoes, socks
  or a hat. It never leaves a shirt, pants, a skirt or underwear on.
- The mod now takes clothes off in order: underwear, then pants and skirts, then tops, then
  shoes, socks and hats. Hair comes off last. This also covers a fully bare ped that the game
  re-dresses: the next pass takes the default clothes off first.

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
