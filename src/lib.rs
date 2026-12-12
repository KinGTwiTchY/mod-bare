//! Bare: takes the clothing off the player and the NPCs near them.
//!
//! | Action         | Default  | What it does                                                    |
//! |----------------|----------|-----------------------------------------------------------------|
//! | `strip_all`    | Ctrl+F9  | Switches stripping on or off.                                   |
//! | `dress_player` | Ctrl+F10 | Puts the player's own clothes back and switches stripping off.  |
//!
//! While stripping is on, a timer takes the clothing off the player and every NPC the game loads,
//! wherever they are, so clothes the game puts back come off again and NPCs that arrive later
//! are stripped as soon as they appear.
//!
//! The mod reads the game's wardrobe catalog to tell clothing from body and skin. It never takes
//! a body part off. The game dresses a ped in default clothes when no clothing item is left, so
//! the mod leaves one small item (a necklace, a watch and the like) in place.
//!
//! Each time stripping is switched on, the mod saves what the player wears at that moment.
//! `dress_player` puts the latest save back.

#![no_std]

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use viper::appearance::{Item, Outfit};
use viper::{Chord, Error, Flow, Game, Key, Mod, Ped, Result};
use viper_rt::engine::rd;
use viper_rt::link::game_addr;
use viper_rt::sys;

viper::register!(register);

/// How many peds the timer starts stripping each pass.
const PEDS_PER_TICK: usize = 12;
/// How many peds that already lost every garment the timer checks again each pass.
///
/// The game dresses such a ped again in default clothes a second or two after the last garment
/// comes off. Only these peds need the quick check, and one check costs one outfit read, so a
/// street full of bare peds does not slow the pass down.
const WATCH_PER_TICK: usize = 24;
/// The timer clears its list of handled peds after this many passes, to catch reused handles.
const RESCAN_TICKS: u32 = 60;
/// The shortest gap between two wardrobe reads, in passes.
///
/// A read walks every wardrobe piece in game memory, so it is not free. The list only grows when
/// the game streams clothes in, and reading it does not change that. One unnamed piece must
/// therefore not make the mod read the whole list on every pass.
const UNNAMED_RELOAD_TICKS: u32 = 30;


// The game's wardrobe catalog and kinds table (addresses from the SDK's own slot example).
// A piece has a kind; the kinds table says if that kind is a body/skin mesh, which the mod
// must never take off.
const PIECES_GLOBAL: u32 = 0x0AB5_66C0;
const PIECES_SITE: u32 = 0x041A_8CA2;
const PIECES_SITE_BYTES: [u8; 7] = [0x48, 0x8b, 0x0d, 0x67, 0x60, 0x85, 0x05];
const KINDS_GLOBAL: u32 = 0x0AB5_67F8;
const KINDS_SITE_COUNT: u32 = 0x011D_6061;
const KINDS_SITE_COUNT_BYTES: [u8; 7] = [0x0f, 0xb7, 0x15, 0x98, 0x07, 0x98, 0x09];
const KINDS_SITE_LIST: u32 = 0x011D_606D;
const KINDS_SITE_LIST_BYTES: [u8; 7] = [0x4c, 0x8b, 0x05, 0x84, 0x07, 0x98, 0x09];
const KIND_SIZE: usize = 40;
const KIND_KEPT: usize = 0x20;
const PIECE_SIZE: usize = 0x58;
const PIECE_PARENT: usize = 0x04;
const PIECE_KIND: usize = 0x18;

/// Reads game memory only after Windows says the address is readable.
#[derive(Default)]
struct Reader {
    lo: usize,
    hi: usize,
}

impl Reader {
    fn ok(&mut self, at: usize, len: usize) -> bool {
        if !(0x1_0000..0x7FFF_FFFE_0000).contains(&at) {
            return false;
        }
        let end = at + len;
        let mut p = at;
        while p < end {
            if !(self.lo..self.hi).contains(&p) {
                match sys::query(p) {
                    Some(r) if r.readable() => (self.lo, self.hi) = (r.base, r.base + r.size),
                    _ => return false,
                }
            }
            if self.hi <= p {
                return false;
            }
            p = self.hi;
        }
        true
    }

    fn get<T: Copy>(&mut self, at: usize) -> Option<T> {
        self.ok(at, core::mem::size_of::<T>())
            .then(|| unsafe { rd(at) })
    }
}

/// Which kinds the game marks as body or skin (`true` = never take off).
fn load_kept_kinds(m: &mut Reader) -> Option<BTreeMap<u32, bool>> {
    if m.get::<[u8; 7]>(game_addr(KINDS_SITE_COUNT)) != Some(KINDS_SITE_COUNT_BYTES)
        || m.get::<[u8; 7]>(game_addr(KINDS_SITE_LIST)) != Some(KINDS_SITE_LIST_BYTES)
    {
        return None;
    }
    let list: usize = m.get(game_addr(KINDS_GLOBAL))?;
    let n = m.get::<u16>(game_addr(KINDS_GLOBAL) + 8)? as usize;
    if n == 0 || n > 0x4000 {
        return None;
    }
    let mut kept = BTreeMap::new();
    for i in 0..n {
        let Some(kind) = m.get::<u32>(list + i * KIND_SIZE) else {
            break;
        };
        let Some(flag) = m.get::<u8>(list + i * KIND_SIZE + KIND_KEPT) else {
            break;
        };
        kept.insert(kind, flag != 0);
    }
    (!kept.is_empty()).then_some(kept)
}

/// The game's wardrobe: which pieces are clothing, and the kind of every piece.
#[derive(Clone)]
struct Catalog {
    /// Clothing pieces: hash -> how good a piece is to leave on (0 is least visible).
    clothing: BTreeMap<u32, u8>,
    /// Every wardrobe piece: hash -> its kind (0 when no record names one).
    kinds: BTreeMap<u32, u32>,
    /// How many wardrobe pieces the game held when this was read.
    pieces: usize,
}

fn load_catalog() -> Option<Catalog> {
    let mut m = Reader::default();
    if m.get::<[u8; 7]>(game_addr(PIECES_SITE))? != PIECES_SITE_BYTES {
        viper::log!("bare: the game's wardrobe code does not match; cannot read the clothing list");
        return None;
    }
    let kept = load_kept_kinds(&mut m)?;
    let t: usize = m.get(game_addr(PIECES_GLOBAL))?;
    if m.get::<u8>(t + 0x28) != Some(1) {
        viper::log!("bare: the wardrobe catalog is not ready yet");
        return None;
    }
    let (Some(records), Some(raw_n), Some(groups)) = (
        m.get::<usize>(t + 0x10),
        m.get::<u32>(t + 0x18),
        m.get::<usize>(t + 0x20),
    ) else {
        return None;
    };
    let n = (raw_n & 0x0FFF_FFFF) as usize;
    if !n.is_power_of_two() || n > 0x1_0000 {
        return None;
    }

    let mut recs: BTreeMap<u32, usize> = BTreeMap::new();
    for grp in 0..n {
        let base = groups + grp * 0xD0;
        let Some(ctrl) = m.get::<[u8; 16]>(base) else {
            break;
        };
        for (i, c) in ctrl.iter().enumerate() {
            if *c >= 0x80 {
                continue;
            }
            let Some([hash, index]) = m.get::<[u32; 2]>(base + 0x10 + 12 * i) else {
                continue;
            };
            let rec = records + index as usize * PIECE_SIZE;
            if (index as usize) < n * 16 && m.get::<u32>(rec) == Some(hash) {
                recs.insert(hash, rec);
            }
        }
    }

    let mut out = BTreeMap::new();
    let mut kinds = BTreeMap::new();
    for (&hash, &rec) in &recs {
        // A piece can inherit its kind from a parent piece.
        let mut at = Some(rec);
        for _ in 0..8 {
            let Some(r) = at else { break };
            let kind = m.get::<u32>(r + PIECE_KIND).unwrap_or(0);
            if kind != 0 {
                kinds.insert(hash, kind);
                // Only kinds the kinds table marks as not body/skin may come off, and not the
                // kinds that stay on (hair, jewellery, hats): see `stays_on`.
                if kept.get(&kind).copied() == Some(false) && !stays_on(kind) {
                    out.insert(hash, rank_of(kind));
                }
                break;
            }
            at = m
                .get::<u32>(r + PIECE_PARENT)
                .filter(|h| *h != 0)
                .and_then(|h| recs.get(&h).copied());
        }
    }
    (!out.is_empty()).then_some(Catalog {
        clothing: out,
        kinds,
        pieces: recs.len(),
    })
}

/// Kinds the mod never takes off.
///
/// These are not clothes in the sense the mod uses. Hair and facial hair are drawn on the head: a
/// ped without them looks broken, so they stay. Tattoos and body paint lie on the skin, so they
/// stay. Watches, necklaces, rings, bracelets, anklets, piercings, body chains, glasses and hats
/// show almost no skin and are worn on purpose, so they stay too. Every other kind that the kinds
/// table does not mark as body or skin comes off.
fn stays_on(kind: u32) -> bool {
    matches!(
        kind,
        // hair and facial hair
        0x864B_03AE // hair
        | 0x50FA_3613 // wigs
        | 0x44D2_709F // beard
        | 0x129C_4311 // stubble
        | 0x1A19_EE85 // mustache
        | 0x5A0F_0F72 // chin hair
        | 0xF693_CF81 // chops
        | 0x7C50_AD43 // brows
        // jewellery
        | 0x7FE8_4E9E // watches
        | 0x284F_1925 // necklaces
        | 0x7939_AA29 // rings
        | 0xE42F_A6F7 // bracelets
        | 0x192E_2C0B // bracelet left
        | 0xC612_EE21 // anklets
        | 0x8009_30D2 // body piercings
        | 0x30A1_9102 // body chains
        // head gear, glasses included
        | 0x9925_C067 // hats
        | 0x119F_1244 // helmets
        | 0xB8F8_D0AE // bandanas
        | 0xBCC9_A791 // headphones
    )
}

/// How good a kind is to leave on: lower stays on, so the mod takes the big garments first.
/// The kinds `stays_on` names never reach this function.
fn rank_of(kind: u32) -> u8 {
    // 0: small and out of the way, 1: footwear, 3: torso, 4: other garment, 5: underwear,
    // 6: legs.
    match kind {
        0xEABE_0032 // gloves
        | 0x7FE8_4E9E // watches
        | 0xE42F_A6F7 // bracelets
        | 0x192E_2C0B // bracelet left
        | 0x284F_1925 // necklaces
        | 0x7939_AA29 // rings
        | 0x8009_30D2 // body piercings
        | 0x30A1_9102 // body chains
        | 0xC612_EE21 // anklets
        | 0x2BBA_24D3 // belt buckles
        | 0xCB93_90D3 // belt attachments
        | 0xA0D2_7180 // backpacks
        | 0x9EE0_C21A // loot bag
        | 0x36F7_8B53 // bag straps
        | 0xE193_801E // leg holsters
        | 0x9BD3_32FB // shoulder holsters
        | 0xBC87_A0F7 // slings
        | 0xE6D5_B700 // gun straps
        | 0xA478_703E // lights
        | 0x2558_4DB6 // camera
        | 0x93D8_D754 // towel
        => 0,
        0xD7C6_BADD // shoes
        | 0x777E_C6EF // boots
        | 0x7B42_0F92 // socks
        => 1,
        0x9925_C067 // hats
        | 0x119F_1244 // helmets
        | 0xB8F8_D0AE // bandanas
        | 0xBCC9_A791 // headphones
        => 2,
        0x864B_03AE // hair
        | 0x50FA_3613 // wigs
        | 0x44D2_709F // beard
        | 0x129C_4311 // stubble
        | 0x1A19_EE85 // mustache
        | 0x5A0F_0F72 // chin hair
        | 0xF693_CF81 // chops
        | 0x7C50_AD43 // brows
        => 9,
        0xB717_4333 // tshirts
        | 0xC2F6_269A // tshirt
        | 0x3F50_F104 // tank tops
        | 0x1B3E_549C // shirts
        | 0x690F_FEE0 // sweatshirts
        | 0x70D4_BE6A // hoodies
        | 0x96B7_9275 // bodice
        | 0xB82D_0DBA // jackets
        | 0xAC64_1C9A // gilets
        | 0x3459_6CE1 // base tops
        | 0xE067_789F // dress
        | 0xAC82_AD6B // full body
        | 0x596D_BAB8 // costume
        | 0x1FA3_2872 // swimsuit
        => 3,
        0x768B_C00A // undies
        | 0xA997_270C // bras
        | 0xB26E_035D // lingerie
        => 5,
        0x1D4C_528A // pants
        | 0x9173_11A8 // shorts
        | 0xA0E3_AB7F // skirts
        | 0x4E34_7DC1 // base bottoms
        => 6,
        _ => 4,
    }
}

struct Store {
    on: Cell<bool>,
    /// What the player wore when stripping was last switched on.
    saved: RefCell<Option<Vec<Item>>>,
    catalog: RefCell<Option<Catalog>>,
    /// Peds already stripped, so each one is handled once per rescan.
    done: RefCell<BTreeMap<[u64; 2], ()>>,
    /// Peds the game would not dress, with the number of failed tries.
    failed: RefCell<BTreeMap<[u64; 2], u8>>,
    /// Whether the player's clothing list was logged since the last switch-on.
    player_logged: Cell<bool>,
    /// Peds the mod took every garment off.
    bare: RefCell<BTreeSet<[u64; 2]>>,
    /// Peds the game dressed again: these keep one item on from then on.
    spare: RefCell<BTreeSet<[u64; 2]>>,
    /// Peds seen since the last rescan. The game reuses entity handles, so a new ped must not
    /// inherit the bare or spare state of a ped that is gone.
    alive: RefCell<BTreeSet<[u64; 2]>>,
    /// The first pass in which the wardrobe list may be read again.
    reload_at: Cell<u32>,
    ticks: Cell<u32>,
    warned: Cell<bool>,
    /// The wardrobe piece count the log last spoke about.
    pieces: Cell<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Nothing to do: the ped is dressed down already, or is not alive.
    Done { unnamed: bool },
    /// Clothes came off; `kept_item` says whether an item stayed on so the game would not re-dress.
    Modified { kept_item: bool, unnamed: bool },
}

fn register(m: &mut Mod) {
    let interval = m.setting_u64("interval_ms").unwrap_or(1000).max(500);
    let st = Rc::new(Store {
        on: Cell::new(m.setting_bool("auto").unwrap_or(false)),
        saved: RefCell::new(None),
        catalog: RefCell::new(None),
        done: RefCell::new(BTreeMap::new()),
        failed: RefCell::new(BTreeMap::new()),
        player_logged: Cell::new(false),
        bare: RefCell::new(BTreeSet::new()),
        spare: RefCell::new(BTreeSet::new()),
        alive: RefCell::new(BTreeSet::new()),
        reload_at: Cell::new(0),
        ticks: Cell::new(0),
        warned: Cell::new(false),
        pieces: Cell::new(0),
    });

    m.description("Takes all clothing off the player and every NPC, including NPCs that load later.");

    {
        let s = st.clone();
        m.action("strip_all", Chord::new(Key::F9).ctrl(), move |g| {
            let on_now = !s.on.get();
            s.on.set(on_now);
            s.done.borrow_mut().clear();
            s.failed.borrow_mut().clear();
            s.player_logged.set(false);
            s.bare.borrow_mut().clear();
            s.spare.borrow_mut().clear();
            s.alive.borrow_mut().clear();
            *s.catalog.borrow_mut() = None;
            if !on_now {
                let _ = g.notify("Clothes stay off; Ctrl+F10 dresses the player");
                return Ok(());
            }
            // Save what the player wears now, before anything comes off. This replaces the
            // earlier save, so `dress_player` puts back the most recent clothes.
            if let Err(e) = g.player().and_then(|me| remember(g, &me, &s.saved)) {
                s.on.set(false);
                return Err(e);
            }
            Ok(())
        });
    }

    {
        let s = st.clone();
        m.action("dress_player", Chord::new(Key::F10).ctrl(), move |g| {
            s.on.set(false);
            dress_player(g, &s.saved)
        });
    }

    // One timer for the life of the mod. It strips only while stripping is on, so turning the
    // toggle on and off never leaves a second timer behind.
    let s = st.clone();
    m.on_start(move |g| {
        // With `auto`, save the player's clothes before the timer takes them off.
        if s.on.get() {
            if let Ok(me) = g.player() {
                let _ = remember(g, &me, &s.saved);
            }
        }
        let s = s.clone();
        g.every(interval, move |g| {
            if !s.on.get() {
                return Ok(Flow::Continue);
            }
            let ticks = s.ticks.get().wrapping_add(1);
            s.ticks.set(ticks);
            if ticks % RESCAN_TICKS == 0 {
                s.done.borrow_mut().clear();
                s.failed.borrow_mut().clear();
                // Forget peds that are gone, so a ped that takes one of their handles does not
                // start out marked bare or spare.
                {
                    let alive = s.alive.borrow();
                    s.bare.borrow_mut().retain(|k| alive.contains(k));
                    s.spare.borrow_mut().retain(|k| alive.contains(k));
                }
                s.alive.borrow_mut().clear();
            }
            if s.catalog.borrow().is_none() {
                match load_catalog() {
                    Some(c) => {
                        if c.pieces != s.pieces.get() {
                            s.pieces.set(c.pieces);
                            viper::log!(
                                "bare: {} clothing pieces of {} wardrobe pieces (body and skin protected)",
                                c.clothing.len(),
                                c.pieces
                            );
                        }
                        *s.catalog.borrow_mut() = Some(c);
                    }
                    None => {
                        if !s.warned.get() {
                            s.warned.set(true);
                            let _ = g.notify("Clothes: cannot read the game's clothing list");
                        }
                        return Ok(Flow::Continue);
                    }
                }
            }
            let Some(cat) = s.catalog.borrow().clone() else {
                return Ok(Flow::Continue);
            };

            // The player first, then every other loaded ped, so PEDs that load later are
            // stripped too, wherever they are.
            let me = g.player().ok();
            let me_key = me
                .as_ref()
                .and_then(|p| p.entity().handle().ok())
                .map(|h| h.0);
            // The player has no place in the ped list below, so keep it in the seen set here.
            if let Some(key) = me_key {
                s.alive.borrow_mut().insert(key);
            }
            let mut modified = 0usize;
            if let Some(me) = me.as_ref() {
                if let Some(key) = me_key {
                    // The player is checked every pass. The game dresses the player again
                    // (default jeans and a top) as soon as the last garment comes off, and the
                    // spare rule can only see that on a later pass.
                    if !blocked(&s, &key) {
                        // One list of the player's own clothes per switch-on, for diagnosis.
                        let verbose = !s.player_logged.get();
                        if verbose {
                            s.player_logged.set(true);
                        }
                        let forced = s.spare.borrow().contains(&key);
                        let out = strip_ped(g, me, &cat, verbose, forced);
                        if handle_strip(&s, g, me, &cat, key, out, false) {
                            modified += 1;
                        }
                    }
                }
            }

            let mut seen = 0usize;
            let mut watched = 0usize;
            for ped in g.peds() {
                let Ok(h) = ped.entity().handle() else {
                    continue;
                };
                s.alive.borrow_mut().insert(h.0);
                if Some(h.0) == me_key {
                    continue;
                }
                if s.bare.borrow().contains(&h.0) {
                    // It lost every garment: check it again on every pass. The game dresses it
                    // again in default clothes within a second or two, and the mod must see that
                    // to keep one item on the ped. These checks have their own budget, so a crowd
                    // of bare peds cannot stop a new ped from being stripped.
                    if watched >= WATCH_PER_TICK {
                        continue;
                    }
                    watched += 1;
                } else {
                    if seen >= PEDS_PER_TICK || s.done.borrow().contains_key(&h.0) {
                        continue;
                    }
                    seen += 1;
                }
                // A ped the game will not dress: do not retry it every pass.
                if blocked(&s, &h.0) {
                    continue;
                }
                let forced = s.spare.borrow().contains(&h.0);
                let out = strip_ped(g, &ped, &cat, false, forced);
                if handle_strip(&s, g, &ped, &cat, h.0, out, true) {
                    modified += 1;
                }
            }
            if modified > 0 {
                viper::log!("bare: took clothes off {modified} ped(s)");
            }
            Ok(Flow::Continue)
        });
        Ok(())
    });
}

/// How many failed tries a ped gets before the next rescan.
const MAX_TRIES: u8 = 3;

fn blocked(s: &Rc<Store>, key: &[u64; 2]) -> bool {
    s.failed.borrow().get(key).copied().unwrap_or(0) >= MAX_TRIES
}

fn fail(s: &Rc<Store>, key: &[u64; 2]) {
    let mut f = s.failed.borrow_mut();
    let n = f.entry(*key).or_insert(0);
    *n = n.saturating_add(1);
}

/// Notes one strip result. Peds that lost every garment are remembered; if the game dresses such
/// a ped again, the mod keeps one item on it from then on and says so, instead of stripping the
/// same clothes off in a loop.
fn handle_strip(
    s: &Rc<Store>,
    g: &Game<'_>,
    ped: &Ped<'_>,
    cat: &Catalog,
    key: [u64; 2],
    out: Result<Outcome>,
    mark_done: bool,
) -> bool {
    match out {
        Ok(Outcome::Modified { kept_item, unnamed }) => {
            if mark_done {
                s.done.borrow_mut().insert(key, ());
            }
            if unnamed {
                reload_for_unnamed(s);
            }
            if !kept_item {
                if s.bare.borrow().contains(&key) {
                    // It had no clothes left last time and has some now: the game dressed it.
                    s.bare.borrow_mut().remove(&key);
                    if s.spare.borrow_mut().insert(key) {
                        if mark_done {
                            viper::log!(
                                "bare: the game dressed a ped again; one item stays on that ped now"
                            );
                        } else {
                            viper::log!(
                                "bare: the game dressed the player again; one item stays on now"
                            );
                        }
                    }
                    // Keep the least visible item on and leave the ped alone from now on.
                    let _ = strip_ped(g, ped, cat, false, true);
                } else {
                    // It lost every garment: watch it on every pass, so the game's re-dress
                    // shows up before the ped walks away dressed.
                    s.bare.borrow_mut().insert(key);
                    s.done.borrow_mut().remove(&key);
                }
            }
            true
        }
        Ok(Outcome::Done { unnamed }) => {
            if mark_done {
                s.done.borrow_mut().insert(key, ());
            }
            if unnamed {
                reload_for_unnamed(s);
            }
            false
        }
        Err(_) => {
            fail(s, &key);
            false
        }
    }
}

/// Reads the wardrobe list again for a ped that wears a piece the list does not name.
///
/// The game adds clothes to its wardrobe list as it streams them in, so a piece missing from the
/// read can appear in a later one. Reading again is the only way to find out. A ped can keep
/// wearing a piece the list never names (a body mesh, for one), so the reads are spaced to stop a
/// single such piece from making the mod rebuild the whole list every pass.
fn reload_for_unnamed(s: &Rc<Store>) {
    let ticks = s.ticks.get();
    if ticks < s.reload_at.get() {
        return;
    }
    s.reload_at.set(ticks.saturating_add(UNNAMED_RELOAD_TICKS));
    *s.catalog.borrow_mut() = None;
    viper::log!("bare: a ped wears a piece the wardrobe list does not name; reading the list again");
}

/// Takes the clothing off one ped with the game's per-item call.
/// With `force_spare`, one item stays on: used for a ped the game dressed again.
fn strip_ped(
    g: &Game<'_>,
    ped: &Ped<'_>,
    cat: &Catalog,
    verbose: bool,
    force_spare: bool,
) -> Result<Outcome> {
    if !ped.is_alive() {
        return Ok(Outcome::Done { unnamed: false });
    }
    let outfit = Outfit::of(g, ped)?;
    let items = outfit.items(g);
    // A piece the wardrobe list does not hold at all: a later read may name it as clothing.
    let unnamed = items.iter().any(|it| !cat.kinds.contains_key(&it.hash));
    if verbose {
        for it in &items {
            let rank = cat.clothing.get(&it.hash).copied().unwrap_or(255);
            let kind = cat.kinds.get(&it.hash).copied().unwrap_or(0);
            viper::log!("bare: player item {:08x} rank {rank} kind {kind:08x}", it.hash);
        }
    }
    if items.len() <= 1 {
        outfit.release(g);
        return Ok(Outcome::Done { unnamed });
    }
    // Only pieces the catalog calls clothing come off. Everything else the ped wears is a body
    // or skin mesh: taking one off makes the ped invisible.
    //
    // Hair, facial hair, jewellery and hats are not in the clothing map: `stays_on` keeps them
    // out when the list is read, so they never come off and can never be the one item the mod
    // leaves on.
    let mut remove: Vec<(u8, u32)> = items
        .iter()
        .filter_map(|it| cat.clothing.get(&it.hash).map(|&rank| (rank, it.hash)))
        .collect();
    if remove.is_empty() {
        outfit.release(g);
        return Ok(Outcome::Done { unnamed });
    }

    let mut kept_item = false;
    if force_spare {
        // The game dressed this ped after it lost every garment. Keep its least visible item on,
        // so the game leaves the ped alone and the mod does not strip the same clothes again.
        // Keep that item back only when more than one garment is left: taking the last one off
        // makes the game dress the ped again.
        if remove.len() <= 1 {
            outfit.release(g);
            return Ok(Outcome::Done { unnamed });
        }
        if let Some((idx, _)) = remove.iter().enumerate().min_by_key(|(_, (rank, _))| *rank) {
            remove.remove(idx);
            kept_item = true;
        }
    }
    // No other item stays on. Shoes, gloves, belts and bags come off with the rest; a spare item
    // is only kept on a ped that the game dressed again, and that is handled above.
    // Never take every item off either.
    if remove.len() >= items.len() {
        remove.truncate(items.len() - 1);
        kept_item = true;
    }
    if remove.is_empty() {
        outfit.release(g);
        return Ok(Outcome::Done { unnamed });
    }

    // The direct call is the one that shows on screen at once. Do not ask the game to dress the
    // ped in an edited outfit: that streaming request kept timing out and adds GPU work.
    for &(_, hash) in &remove {
        let _ = ped.take_off(hash);
    }
    let count = remove.len();
    outfit.release(g);
    if verbose {
        // A piece the game puts back at once shows here: the take-off call did not stick.
        for &(_, hash) in &remove {
            if ped.is_wearing(hash).unwrap_or(false) {
                viper::log!("bare: {hash:08x} is still on after the take-off");
            }
        }
        // What is left after both calls: shows whether a top or bottom survives.
        if let Ok(after) = Outfit::of(g, ped) {
            let left = after.items(g);
            after.release(g);
            let mut line = alloc::string::String::new();
            for it in &left {
                let _ = core::fmt::Write::write_fmt(&mut line, format_args!(" {:08x}", it.hash));
            }
            viper::log!(
                "bare: player left with {} items ({count} taken off, one kept: {kept_item}):{line}",
                left.len()
            );
        }
    }
    Ok(Outcome::Modified { kept_item, unnamed })
}

/// Saves what the player wears now, replacing the last save.
fn remember(g: &Game<'_>, ped: &Ped<'_>, kept: &RefCell<Option<Vec<Item>>>) -> Result<()> {
    let outfit = Outfit::of(g, ped)?;
    let items = outfit.items(g);
    outfit.release(g);
    // Already naked: keep the last good outfit, so `dress_player` still has clothes to put back.
    if items.is_empty() {
        viper::log!("bare: the player wears nothing to remember; keeping the last save");
        return Ok(());
    }
    *kept.borrow_mut() = Some(items);
    Ok(())
}

fn dress_player(g: &Game<'_>, kept: &RefCell<Option<Vec<Item>>>) -> Result<()> {
    let items = kept
        .borrow()
        .clone()
        .ok_or(Error::InvalidArgument("the player has no saved clothes yet"))?;
    let me = g.player()?;
    let outfit = Outfit::new(g)?;
    for item in items {
        if let Err(e) = outfit.add(g, item) {
            outfit.release(g);
            return Err(e);
        }
    }
    outfit.apply(g, &me, move |g, r| {
        outfit.release(g);
        match r {
            Ok(()) => {
                let _ = g.notify("Dressed");
            }
            Err(e) => viper::log!("bare: dress failed: {e}"),
        }
        Ok(())
    })
}
