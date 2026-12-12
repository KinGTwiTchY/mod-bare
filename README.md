# Bare

A VIper mod for GTA VI. It takes the clothing off the player and off every NPC the game loads.

**Ctrl+F9** switches stripping on or off. **Ctrl+F10** puts the player's own clothes back and
switches stripping off. Copy `viper_bare.toml` next to the DLL to use other keys.

While stripping is on:

- every loaded NPC loses its clothing, wherever it is;
- NPCs that load later are stripped within a few seconds;
- if the game puts clothes back, the mod takes them off again.

Each time you switch stripping on, the mod saves what the player wears at that moment, so
Ctrl+F10 puts back the most recent clothes.

## Content note

This mod removes clothing from fictional characters. It has no nudity of its own: the game's
model shows under the removed items. Post and use it only where such content is allowed.

## Install

1. Copy `viper_bare.dll` into the game's `mods` folder.
2. Optional: copy `viper_bare.toml` next to it to change the keys or the timer.
3. Start the game through VIper.

## Settings (`viper_bare.toml`)

```toml
[keys]
strip_all = "Ctrl+F9"     # switch stripping on or off
dress_player = "Ctrl+F10" # put the player's saved clothes back

[mod]
interval_ms = "1000" # how often the mod looks for clothes to take off
auto = "false"       # "true" starts with stripping on
```

## How it works

- The mod reads the game's wardrobe list and the kinds table to tell clothing from body and skin
  parts. It never takes a body part off.
- Each clothing item comes off with the game's own per-item call, which changes the ped at once.
- It reads the list once. If a ped wears a piece the list does not name at all, it reads the list
  again, because the game adds clothes to that list as it streams them in. A read walks every
  wardrobe piece, so a ped that keeps one unnamed piece cannot make the mod read the list more than
  once every 30 seconds.
- The player is checked on every pass, not once. The game dresses the player again (default jeans
  and a top) as soon as the last garment comes off, and the mod must see that to keep one item on.
- A piece the list does not name stays on. Such pieces can be body or skin meshes, and taking one
  off makes the ped invisible.
- The mod takes every garment off: pants, skirts, underwear, tops, shoes, gloves, belts and
  bags. None of them stays on in place of another.
- The mod takes every clothing item off by default. If the game then dresses a ped in default
  clothes, the mod sees it on the next pass, keeps that ped's least visible garment on and stops
  stripping that ped. It logs `bare: the game dressed a ped again; one item stays on that ped
  now`, so a strip loop cannot start. The player is handled the same way and gets its own log
  line. The item kept is the least visible garment, never pants while a top is there; jewellery
  and hats stay on anyway, so they are never the item that is kept.
- A ped that lost every garment is checked again on every pass, so the default clothes the game
  puts on it come off at once. At most 24 such peds get this check per pass; the rest wait for
  the next pass. This budget is separate, so a crowd of bare peds cannot stop a new ped from
  being stripped.
- Hair, facial hair, tattoos, watches, necklaces, rings, bracelets, anklets, piercings, glasses
  and hats stay on. They show almost no skin, and the game draws them on the body: they are not
  the clothes the mod removes. The mod drops them from its clothing list when it reads the list,
  so they never come off and are never the one item the mod leaves on.
- It starts at most 12 new peds per second, so a busy street clears over several seconds.
- A ped the game refuses to change gets 3 tries, then waits 60 seconds.
- Every 60 seconds the mod forgets the peds it knows. A new ped that takes the game handle of a
  ped that is gone does not start out as bare or spare.

## Build

Needs the Rust toolchain and the `x86_64-pc-windows-msvc` target.

```sh
cargo build --release --locked
```

The DLL is `target/x86_64-pc-windows-msvc/release/viper_bare.dll`.

### A build with no local paths (for the store and for releases)

The build writes your own paths into the DLL. Do not ship that DLL to the store.

A `RUSTFLAGS` setting on the command line **replaces** the flags in `.cargo/config.toml`. If you
strip the paths that way, the linker loses `/NOENTRY` and `/NODEFAULTLIB`. The DLL then has an
entry point, and VIper refuses it with: `mod: has an entry point (link it with /NOENTRY; see the
example mod's .cargo/config.toml)`.

Give the same command the three link flags as well as the path settings:

```sh
RUSTFLAGS="-C link-arg=/NOENTRY -C link-arg=/NODEFAULTLIB -C link-arg=/DYNAMICBASE \
--remap-path-prefix=C:/Users/Admin=. --remap-path-prefix=C:\\Users\\Admin=. \
--remap-path-prefix=E:/gta6=. --remap-path-prefix=E:\\gta6=." cargo build --release --locked
```

Change the paths to your own. You need each path twice, once with `/` and once with `\`, because
the DLL holds both forms.

Check the DLL before you ship it:

- the entry point is 0. Read the `AddressOfEntryPoint` field in the PE header. The field is at
  offset `0x10` in the optional header, which starts at the `PE` header plus 24 bytes;
- the file holds no `Users` or `gta6` text: `grep -a -c Users viper_bare.dll` prints `0`;
- the build prints no error.

The mod needs VIper 0.2.25-beta.2. The game's wardrobe addresses are for the game build that
version targets. A new game build can move them; the mod then logs
`the game's wardrobe code does not match` in `viper-bare.log` and does nothing.

## License

GPL-3.0-or-later. The clothing kind list and the wardrobe addresses come from the VIper SDK's
`npc-slot-unequip` example.
