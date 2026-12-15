//! Terrain tiles for the minimap on the public Sunrise path: the native scanner's choices
//! (`MapItem.update`: the first block with a map colour going down, a fluid's colour over a block
//! that is not sturdy on top, the water depth; below a height, the floor and cut walls), read from
//! public chunk snapshots. Tiles are filled nearest first within a time budget on the client tick
//! and rescanned when their chunk is captured again after a second.
use mod_api::HostBlockStates as _;
use mod_api::{BlockState, ChunkSnapshot, ClientHost, LevelRef};
use std::{
    collections::{BTreeMap, HashMap},
    time::{Duration, Instant},
};

/// Marks a column the map cuts through (a wall at the player's height).
pub const WALL: u8 = 0x80;
/// Water's and lava's map colours (`MapColor.WATER`, `MapColor.FIRE`).
const WATER: u8 = 12;
const LAVA: u8 = 4;
/// A tile is rescanned at most this often.
const RESCAN: Duration = Duration::from_secs(1);
/// Distinct states remembered before the palette starts over (a resource reload can change them).
const PALETTE_LIMIT: usize = 65_536;

const FLUID: u8 = 3;
const AIR: u8 = 4;
const STURDY_TOP: u8 = 8;

/// What the map shows of each column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The top block, as map items show it.
    Surface,
    /// Underground, in the Nether or under a roof: the floor below this height (the player's
    /// head), and walls cut at it.
    Below(i32),
}

/// A state's map colour id and flags (0 none, 1 water, 2 lava; | AIR; | STURDY_TOP).
pub trait Palette<S> {
    fn get(&mut self, state: Option<S>) -> (u8, u8);
}

/// The palette read from the game's block tables, one lookup per distinct state.
pub struct HostPalette<'a> {
    pub host: &'a dyn ClientHost,
    pub cache: &'a mut HashMap<BlockState, (u8, u8)>,
}

impl Palette<BlockState> for HostPalette<'_> {
    fn get(&mut self, state: Option<BlockState>) -> (u8, u8) {
        let Some(state) = state else {
            return (0, AIR);
        };
        if let Some(entry) = self.cache.get(&state) {
            return *entry;
        }
        if self.cache.len() >= PALETTE_LIMIT {
            self.cache.clear();
        }
        let states = self.host.block_states();
        let lava = state
            .block()
            .id(self.host)
            .is_some_and(|id| id == "minecraft:lava");
        let mut flags = if lava {
            2
        } else if state
            .fluid_state(&states)
            .is_some_and(|fluid| fluid.amount > 0)
        {
            1
        } else {
            0
        };
        if states.is_air(state).unwrap_or(true) {
            flags |= AIR;
        }
        // The game's `isFaceSturdy(UP, FULL)` is per position; a full collision cube is sturdy
        // on every face, which is what decides a waterlogged block's colour here.
        if states.collision_is_full_block(state).unwrap_or(false) {
            flags |= STURDY_TOP;
        }
        let entry = (states.map_color(state).unwrap_or(0), flags);
        self.cache.insert(state, entry);
        entry
    }
}

/// The blocks of one chunk, as the scan reads them.
pub trait Column {
    type State: Copy;
    fn min_y(&self) -> i32;
    fn state(&self, x: u8, y: i32, z: u8) -> Option<Self::State>;
    /// The top of the highest section holding anything but air, else `min_y`.
    fn top(&self) -> i32;
}

impl Column for ChunkSnapshot {
    type State = BlockState;
    fn min_y(&self) -> i32 {
        ChunkSnapshot::min_y(self)
    }
    fn state(&self, x: u8, y: i32, z: u8) -> Option<BlockState> {
        self.block_state(x, y, z)
    }
    fn top(&self) -> i32 {
        (0..self.section_count())
            .rev()
            .find(|&i| self.section(i).is_some_and(|s| !s.is_empty()))
            .map_or(ChunkSnapshot::min_y(self), |i| {
                ChunkSnapshot::min_y(self) + i as i32 * 16 + 15
            })
    }
}

#[derive(Clone)]
pub struct Tile {
    /// Map colour id per column (`z * 16 + x`), `| WALL` for cut walls.
    pub color: [u8; 256],
    pub height: [i16; 256],
    /// Water depth below the surface, for the map's water shading.
    pub depth: [u8; 256],
    layer: Layer,
    scanned: Instant,
}

fn scan_column<C: Column>(
    chunk: &C,
    palette: &mut impl Palette<C::State>,
    x: u8,
    z: u8,
    top: i32,
    layer: Layer,
) -> (u8, i16, u8) {
    let mut y = top;
    if let Layer::Below(head) = layer {
        let (color, flags) = palette.get(chunk.state(x, head, z));
        if flags & AIR == 0 && color != 0 && flags & FLUID == 0 {
            return (color | WALL, head as i16, 0);
        }
    }
    let bottom = chunk.min_y();
    while y > bottom {
        let (mut color, flags) = palette.get(chunk.state(x, y, z));
        if color == 0 {
            y -= 1;
            continue;
        }
        let mut depth = 0u8;
        let fluid = flags & FLUID;
        if fluid != 0 {
            let mut below = y - 1;
            while below > bottom && palette.get(chunk.state(x, below, z)).1 & FLUID != 0 {
                depth = depth.saturating_add(1);
                below -= 1;
            }
            depth = depth.saturating_add(1);
            if flags & STURDY_TOP == 0 {
                color = if fluid == 2 { LAVA } else { WATER };
            }
        }
        return (color, y as i16, depth);
    }
    (0, bottom as i16, 0)
}

fn scan_tile<C: Column>(chunk: &C, palette: &mut impl Palette<C::State>, layer: Layer) -> Tile {
    let top = match layer {
        Layer::Surface => chunk.top(),
        Layer::Below(head) => chunk.top().min(head),
    };
    let mut tile = Tile {
        color: [0; 256],
        height: [chunk.min_y() as i16; 256],
        depth: [0; 256],
        layer,
        scanned: Instant::now(),
    };
    for z in 0..16u8 {
        for x in 0..16u8 {
            let (c, h, d) = scan_column(chunk, palette, x, z, top, layer);
            let i = usize::from(z) * 16 + usize::from(x);
            tile.color[i] = c;
            tile.height[i] = h;
            tile.depth[i] = d;
        }
    }
    tile
}

/// Chunk offsets at Chebyshev distance `ring`.
fn ring_offsets(ring: i32) -> impl Iterator<Item = (i32, i32)> {
    (-ring..=ring).flat_map(move |dz| {
        (-ring..=ring)
            .filter(move |&dx| dx.abs() == ring || dz.abs() == ring)
            .map(move |dx| (dx, dz))
    })
}

/// The tiles around the player, filled nearest first.
#[derive(Default)]
pub struct Scanner {
    tiles: BTreeMap<(i32, i32), Tile>,
    palette: HashMap<BlockState, (u8, u8)>,
}

impl Scanner {
    /// Forget everything (a new world or dimension, or another scan layer).
    pub fn clear(&mut self) {
        self.tiles.clear();
    }

    /// Forget the block tables too (a resource or registry reload).
    pub fn forget_palette(&mut self) {
        self.palette.clear();
    }

    /// Fill and refresh tiles around chunk `center` within `radius` chunks of `level`, nearest
    /// first, until `budget` is spent. Returns the tiles scanned.
    pub fn update(
        &mut self,
        host: &dyn ClientHost,
        level: LevelRef,
        center: (i32, i32),
        radius: i32,
        layer: Layer,
        budget: Duration,
    ) -> usize {
        let started = Instant::now();
        self.tiles.retain(|k, _| {
            (k.0 - center.0).abs() <= radius + 2 && (k.1 - center.1).abs() <= radius + 2
        });
        let mut palette = HostPalette {
            host,
            cache: &mut self.palette,
        };
        let mut scanned = 0;
        for ring in 0..=radius {
            for (dx, dz) in ring_offsets(ring) {
                let key = (center.0 + dx, center.1 + dz);
                let stale = match self.tiles.get(&key) {
                    None => true,
                    Some(t) => t.layer != layer || t.scanned.elapsed() >= RESCAN,
                };
                if !stale {
                    continue;
                }
                // `LevelRef::chunk_ref` is server-only and returns None on a client; `Host::chunk`
                // finds a loaded client chunk, whose snapshot is captured on either side.
                let Some(chunk) = host
                    .chunk(level, [key.0, key.1])
                    .and_then(|chunk| chunk.snapshot(host))
                else {
                    self.tiles.remove(&key);
                    continue;
                };
                self.tiles
                    .insert(key, scan_tile(&chunk, &mut palette, layer));
                scanned += 1;
                if started.elapsed() >= budget {
                    return scanned;
                }
            }
        }
        scanned
    }

    /// The tiles scanned at or after `since`, as the map's tiles.
    pub fn tiles_since(
        &self,
        since: Instant,
    ) -> impl Iterator<Item = ((i32, i32), &[u8; 256], &[i16; 256], &[u8; 256])> {
        self.tiles
            .iter()
            .filter(move |(_, tile)| tile.scanned >= since)
            .map(|(key, tile)| (*key, &tile.color, &tile.height, &tile.depth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// States by ordinal: air, grass (colour 1), stone (11), water, glass (no colour),
    /// waterlogged slab (not sturdy on top), lava.
    struct Fixed;
    impl Palette<u16> for Fixed {
        fn get(&mut self, state: Option<u16>) -> (u8, u8) {
            match state {
                Some(1) => (1, STURDY_TOP),
                Some(2) => (11, STURDY_TOP),
                Some(3) => (WATER, 1),
                Some(4) => (0, 0),
                Some(5) => (11, 1),
                Some(6) => (LAVA, 2),
                _ => (0, AIR),
            }
        }
    }

    struct Blocks(BTreeMap<(u8, i32, u8), u16>);
    impl Column for Blocks {
        type State = u16;
        fn min_y(&self) -> i32 {
            0
        }
        fn state(&self, x: u8, y: i32, z: u8) -> Option<u16> {
            self.0.get(&(x, y, z)).copied()
        }
        fn top(&self) -> i32 {
            self.0
                .keys()
                .map(|&(_, y, _)| (y / 16) * 16 + 15)
                .max()
                .unwrap_or(0)
        }
    }

    fn blocks(columns: &[(u8, u8, &[(i32, u16)])]) -> Blocks {
        let mut map = BTreeMap::new();
        for &(x, z, column) in columns {
            for &(y, ordinal) in column {
                map.insert((x, y, z), ordinal);
            }
        }
        Blocks(map)
    }

    #[test]
    fn columns_take_the_first_coloured_block_and_fluids_over_it() {
        let c = blocks(&[
            (0, 0, &[(60, 2), (61, 1)]),
            (1, 0, &[(61, 1), (62, 4)]),
            (2, 0, &[(60, 2), (61, 3), (62, 3), (63, 3)]),
            (3, 0, &[(70, 6)]),
        ]);
        let top = c.top();
        assert_eq!(top, 79);
        let p = &mut Fixed;
        assert_eq!(scan_column(&c, p, 0, 0, top, Layer::Surface), (1, 61, 0));
        assert_eq!(scan_column(&c, p, 1, 0, top, Layer::Surface), (1, 61, 0));
        assert_eq!(
            scan_column(&c, p, 2, 0, top, Layer::Surface),
            (WATER, 63, 3)
        );
        assert_eq!(scan_column(&c, p, 3, 0, top, Layer::Surface), (LAVA, 70, 1));
        assert_eq!(scan_column(&c, p, 4, 0, top, Layer::Surface).0, 0);
        assert_eq!(
            scan_column(
                &blocks(&[(0, 0, &[(60, 2), (61, 5)])]),
                p,
                0,
                0,
                70,
                Layer::Surface
            ),
            (WATER, 61, 1)
        );
    }

    #[test]
    fn below_a_height_shows_the_floor_and_cuts_walls() {
        let p = &mut Fixed;
        let mut cave: Vec<(i32, u16)> = (0..=20).map(|y| (y, 2)).collect();
        let solid = cave.clone();
        cave.retain(|&(y, _)| y != 10 && y != 11);
        let c = blocks(&[(0, 0, &cave), (1, 0, &solid)]);
        let layer = Layer::Below(11);
        assert_eq!(scan_column(&c, p, 0, 0, 11, layer), (11, 9, 0));
        assert_eq!(scan_column(&c, p, 1, 0, 11, layer), (11 | WALL, 11, 0));
        assert_eq!(scan_column(&c, p, 0, 0, 31, Layer::Surface), (11, 20, 0));
    }

    #[test]
    fn rings_cover_each_offset_once() {
        let mut seen = std::collections::HashSet::new();
        for r in 0..=3 {
            for o in ring_offsets(r) {
                assert!(seen.insert(o));
            }
        }
        assert_eq!(seen.len(), 49);
    }
}
