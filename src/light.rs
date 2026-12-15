//! Light levels, 0 to 15, of two kinds: sky light, which falls from the open sky and dims
//! as it spreads sideways under roofs and into caves, and block light from torches and
//! lava. Each level loses one per block it travels, plus more through leaves and water.
//!
//! Light never reaches more than 15 blocks, so the light of a chunk only depends on that
//! chunk and the eight around it. It is worked out from scratch whenever a chunk is meshed,
//! on the mesh workers, so there is no light state to keep in step with edits.

use crate::world::{Block, Hood, CHUNK, H};

pub const MAX: u8 = 15;
/// The region reaches one chunk past the middle one on every side.
const SIDE: i32 = CHUNK * 3;

/// Light of the 3 x 3 chunks around a chunk being meshed.
pub struct Region {
    /// Cells at this height and above see the open sky and nothing lights them.
    top: i32,
    sky: Vec<u8>,
    block: Vec<u8>,
}

fn index(x: i32, y: i32, z: i32) -> usize {
    ((y * SIDE + z) * SIDE + x) as usize
}

impl Region {
    /// Works out the light around the middle chunk of `hood`.
    pub fn new(hood: &Hood) -> Region {
        // Above the highest block plus the reach of light, everything is open sky.
        let mut highest = 0;
        let mut blocks = vec![];
        for y in (0..H).rev() {
            let any = (0..SIDE).any(|z| (0..SIDE).any(|x| hood.get_far(x - CHUNK, y, z - CHUNK) != Block::Air));
            if any {
                highest = y;
                break;
            }
        }
        let top = (highest + 1 + MAX as i32).min(H);
        let n = (SIDE * SIDE * top) as usize;
        blocks.reserve(n);
        for y in 0..top {
            for z in 0..SIDE {
                for x in 0..SIDE {
                    blocks.push(hood.get_far(x - CHUNK, y, z - CHUNK));
                }
            }
        }
        let cost: Vec<u8> = blocks.iter().map(|b| b.light_cost()).collect();
        let mut sky = vec![0u8; n];
        // Straight down from the sky, losing light only in leaves and water.
        for z in 0..SIDE {
            for x in 0..SIDE {
                let mut level = MAX;
                for y in (0..top).rev() {
                    let i = index(x, y, z);
                    level = level.saturating_sub(cost[i]);
                    sky[i] = level;
                }
            }
        }
        let mut block: Vec<u8> = blocks.iter().map(|b| b.emits()).collect();
        let mut queue = vec![];
        // Sky light only needs to spread from cells next to darker open cells.
        for y in 0..top {
            for z in 0..SIDE {
                for x in 0..SIDE {
                    let i = index(x, y, z);
                    let l = sky[i];
                    if l < 2 {
                        continue;
                    }
                    let darker = neighbours(x, y, z, top).any(|j| cost[j] < MAX && sky[j] + 1 < l);
                    if darker {
                        queue.push(i as u32);
                    }
                }
            }
        }
        spread(&mut sky, &cost, &mut queue, top);
        queue.extend((0..n).filter(|i| block[*i] > 0).map(|i| i as u32));
        spread(&mut block, &cost, &mut queue, top);
        Region { top, sky, block }
    }

    /// Sky and block light at chunk-local coordinates, anywhere within one chunk of the
    /// middle one.
    pub fn get(&self, lx: i32, y: i32, lz: i32) -> (u8, u8) {
        if y >= self.top {
            return (MAX, 0);
        }
        if y < 0 {
            return (0, 0);
        }
        let (x, z) = (lx + CHUNK, lz + CHUNK);
        if !(0..SIDE).contains(&x) || !(0..SIDE).contains(&z) {
            return (MAX, 0);
        }
        let i = index(x, y, z);
        (self.sky[i], self.block[i])
    }

    /// The middle chunk's light, packed sky * 16 + block, in chunk order
    /// (`(lz * 16 + lx) * H + y`).
    pub fn chunk(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity((CHUNK * CHUNK * H) as usize);
        for lz in 0..CHUNK {
            for lx in 0..CHUNK {
                for y in 0..H {
                    let (s, b) = self.get(lx, y, lz);
                    out.push(s << 4 | b);
                }
            }
        }
        out
    }
}

fn neighbours(x: i32, y: i32, z: i32, top: i32) -> impl Iterator<Item = usize> {
    [(-1, 0, 0), (1, 0, 0), (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1)].into_iter().filter_map(move |(dx, dy, dz)| {
        let (nx, ny, nz) = (x + dx, y + dy, z + dz);
        ((0..SIDE).contains(&nx) && (0..top).contains(&ny) && (0..SIDE).contains(&nz)).then(|| index(nx, ny, nz))
    })
}

/// Spreads light from the queued cells until nothing gets brighter.
fn spread(level: &mut [u8], cost: &[u8], queue: &mut Vec<u32>, top: i32) {
    while let Some(i) = queue.pop() {
        let i = i as usize;
        let l = level[i];
        if l <= 1 {
            continue;
        }
        let (x, z, y) = ((i as i32) % SIDE, (i as i32 / SIDE) % SIDE, i as i32 / (SIDE * SIDE));
        for j in neighbours(x, y, z, top) {
            let c = cost[j];
            if c >= MAX {
                continue;
            }
            let nl = l.saturating_sub(1 + c);
            if nl > level[j] {
                level[j] = nl;
                queue.push(j as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    fn ground() -> World {
        let mut w = World::empty(48, 48);
        for x in 0..48 {
            for z in 0..48 {
                w.set(x, 0, z, Block::Stone);
            }
        }
        w
    }

    #[test]
    fn open_sky_is_bright_and_a_closed_box_is_dark() {
        let mut w = ground();
        // A hollow stone box in the middle chunk.
        for x in 20..27 {
            for y in 1..8 {
                for z in 20..27 {
                    let wall = x == 20 || x == 26 || y == 1 || y == 7 || z == 20 || z == 26;
                    w.set(x, y, z, if wall { Block::Stone } else { Block::Air });
                }
            }
        }
        let r = Region::new(&w.hood(1, 1));
        assert_eq!(r.get(2, 5, 2), (MAX, 0), "open air");
        assert_eq!(r.get(23 - 16, 4, 23 - 16), (0, 0), "inside the box");
        // A torch inside lights it, dimming with distance.
        w.set(23, 2, 23, Block::Torch);
        let r = Region::new(&w.hood(1, 1));
        assert_eq!(r.get(7, 2, 7).1, 14);
        assert_eq!(r.get(8, 2, 7).1, 13);
        assert_eq!(r.get(9, 3, 8).1, 10);
        assert_eq!(r.get(7, 5, 7).0, 0, "still no sky light");
    }

    #[test]
    fn sky_light_reaches_under_an_overhang_and_fades() {
        let mut w = ground();
        for x in 10..40 {
            for z in 10..40 {
                w.set(x, 4, z, Block::Stone);
            }
        }
        let r = Region::new(&w.hood(1, 1));
        // The roof edge is at x = 10 (local -6): a few blocks in is dimmer, far in is dark.
        let edge = r.get(-6, 2, 8).0;
        let deep = r.get(8, 2, 8).0;
        assert!(edge >= 13 && edge < MAX, "{edge}");
        assert_eq!(deep, 0);
        // Leaves and water dim the light falling through them.
        w.set(2, 10, 2, Block::Leaves);
        w.set(2, 9, 2, Block::Water);
        let r = Region::new(&w.hood(0, 0));
        assert_eq!(r.get(2, 9, 2).0, MAX - 3);
    }

    #[test]
    fn lava_glows_and_light_crosses_chunk_borders() {
        let mut w = ground();
        for x in 0..48 {
            for z in 0..48 {
                w.set(x, 6, z, Block::Stone);
            }
        }
        w.set(15, 1, 8, Block::Lava);
        // Measured from the next chunk over.
        let r = Region::new(&w.hood(1, 0));
        assert_eq!(r.get(0, 1, 8).1, 14);
        assert_eq!(r.get(4, 1, 8).1, 10);
        let packed = r.chunk();
        assert_eq!(packed[(8 * CHUNK as usize) * H as usize + 1] & 15, 14);
    }
}
