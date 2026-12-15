//! Turns chunks into triangle meshes, on a pool of worker threads.
//!
//! A job carries `Arc`s of the chunk and its four neighbours, so a worker never touches the
//! live world: the game keeps editing while meshes are built. Only uploading a finished
//! mesh to the GPU happens on the main thread, because OpenGL needs that.

use crate::light::Region;
use crate::render::{MeshData, Vert, LIT};
use crate::world::{Block, Hood, Liquid, Sign, CHUNK, H};
use crate::textures;
use crate::{FACES, MAX_QUADS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::VecDeque;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{channel, Receiver};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Condvar, Mutex};

/// Smooth lighting: corners next to other blocks get darker (ambient occlusion). Read by
/// every worker; meshes have to be rebuilt after it changes, see `Renderer::remesh_all`.
pub static SMOOTH: AtomicBool = AtomicBool::new(false);

/// Brightness of a vertex with 0 to 3 blocks around it: none of them, the side ones or the
/// corner one.
const AO: [f32; 4] = [0.5, 0.66, 0.82, 1.0];

/// Vertex light from sky and block light levels (0 to 15).
fn light_bytes((sky, block): (u8, u8)) -> [u8; 4] {
    [sky * 17, block * 17, 0, 0]
}

/// The two axes along a face and the corner's direction on them, as offsets.
fn corner_steps(n: [i32; 3], p: [f32; 3]) -> ([i32; 3], [i32; 3]) {
    let axes: Vec<usize> = (0..3).filter(|&a| n[a] == 0).collect();
    let step = |a: usize| if p[a] > 0.5 { 1 } else { -1 };
    let mut s1 = [0; 3];
    s1[axes[0]] = step(axes[0]);
    let mut s2 = [0; 3];
    s2[axes[1]] = step(axes[1]);
    (s1, s2)
}

/// How open a face's corner is, 3 for nothing near it down to 0 for a tight inside corner.
/// `n` is the face normal and `p` the corner on the unit cube.
fn openness(hood: &Hood, at: [i32; 3], n: [i32; 3], p: [f32; 3]) -> usize {
    let (s1, s2) = corner_steps(n, p);
    let solid = |d: [i32; 3]| hood.get(at[0] + n[0] + d[0], at[1] + n[1] + d[1], at[2] + n[2] + d[2]).opaque();
    let corner = [s1[0] + s2[0], s1[1] + s2[1], s1[2] + s2[2]];
    let (a, b, c) = (solid(s1), solid(s2), solid(corner));
    if a && b {
        0
    } else {
        3 - (a as usize + b as usize + c as usize)
    }
}

/// Light at a face corner: the cell in front of the face, and with smooth lighting the
/// average of the open cells around the corner.
fn corner_light(hood: &Hood, light: &Region, at: [i32; 3], n: [i32; 3], p: [f32; 3], smooth: bool) -> (u8, u8) {
    let front = [at[0] + n[0], at[1] + n[1], at[2] + n[2]];
    let mine = light.get(front[0], front[1], front[2]);
    if !smooth {
        return mine;
    }
    let (s1, s2) = corner_steps(n, p);
    let corner = [s1[0] + s2[0], s1[1] + s2[1], s1[2] + s2[2]];
    let (mut sky, mut block, mut count) = (mine.0 as u32, mine.1 as u32, 1);
    let open1 = !hood.get(front[0] + s1[0], front[1] + s1[1], front[2] + s1[2]).opaque();
    let open2 = !hood.get(front[0] + s2[0], front[1] + s2[1], front[2] + s2[2]).opaque();
    for (d, open) in [(s1, open1), (s2, open2), (corner, open1 || open2)] {
        let c = [front[0] + d[0], front[1] + d[1], front[2] + d[2]];
        if open && !hood.get(c[0], c[1], c[2]).opaque() {
            let l = light.get(c[0], c[1], c[2]);
            sky += l.0 as u32;
            block += l.1 as u32;
            count += 1;
        }
    }
    ((sky / count) as u8, (block / count) as u8)
}

/// What the mesh workers make of a chunk.
#[derive(Default)]
pub struct Built {
    /// Everything drawn solid (cut-outs included).
    pub solid: Vec<MeshData>,
    /// Water, drawn see-through after everything else.
    pub water: Vec<MeshData>,
    /// The chunk's light, packed sky * 16 + block, in chunk order.
    pub light: Vec<u8>,
}

/// The mesh to add to: a fresh one when the last is full (indices are u16).
fn room(meshes: &mut Vec<MeshData>) -> &mut MeshData {
    if meshes.last().map_or(true, |m| m.indices.len() >= MAX_QUADS * 6) {
        meshes.push(MeshData::default());
    }
    meshes.last_mut().unwrap()
}

/// One quad, `corners` in counter-clockwise order seen from the front, optionally also seen
/// from the back.
#[allow(clippy::too_many_arguments)]
fn quad(m: &mut MeshData, corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], shade: f32, light: [u8; 4], normal: [i32; 3], sway: bool, both: bool) {
    let start = m.vertices.len() as u16;
    let k = (shade * 255.0) as u8;
    for (p, uv) in corners.iter().zip(uvs) {
        m.vertices.push(Vert {
            pos: *p,
            colour: [k, k, k, LIT],
            uv,
            info: [(normal[0] + 1) as u8, (normal[1] + 1) as u8, (normal[2] + 1) as u8, sway as u8],
            light,
        });
    }
    m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    if both {
        m.indices.extend([0, 2, 1, 0, 3, 2].map(|i| start + i));
    }
}

/// A box from `lo` to `hi` inside the cell at `at`, textured with `look`'s tiles.
fn cell_box(m: &mut MeshData, look: Block, at: [f32; 3], lo: [f32; 3], hi: [f32; 3], light: [u8; 4]) {
    for (face, (n, shade, corners)) in FACES.iter().enumerate() {
        let ps = corners.map(|c| [0, 1, 2].map(|i| lo[i] + (hi[i] - lo[i]) * c[i]));
        let pos = ps.map(|p| [at[0] + p[0], at[1] + p[1], at[2] + p[2]]);
        let uvs = ps.map(|p| textures::uv(look, face, p));
        quad(m, pos, uvs, *shade, light, *n, false, false);
    }
}

/// Builds the meshes of the chunk at the middle of `hood`, and its light. Faces between
/// two solid blocks and the bottom of the world are skipped.
pub fn build(hood: &Hood) -> Built {
    let mut out = Built::default();
    let smooth = SMOOTH.load(Ordering::Relaxed);
    let light = Region::new(hood);
    let (ox, oz) = (hood.cx * CHUNK, hood.cz * CHUNK);
    for lx in 0..CHUNK {
        for lz in 0..CHUNK {
            for y in 0..H {
                let b = hood.get(lx, y, lz);
                if b == Block::Air {
                    continue;
                }
                let (x, z) = (ox + lx, oz + lz);
                let at = [x as f32, y as f32, z as f32];
                let own = light_bytes(light.get(lx, y, lz));
                if let Some((kind, level)) = b.liquid() {
                    let meshes = if kind == Liquid::Water { &mut out.water } else { &mut out.solid };
                    liquid(room(meshes), hood, &light, [lx, y, lz], at, kind, level);
                    continue;
                }
                let m = room(&mut out.solid);
                if b.plant() {
                    cross(m, b, at, own, None);
                    continue;
                }
                if let Some(side) = b.torch() {
                    cross(m, b, at, own, Some(side));
                    continue;
                }
                if let Some(side) = b.ladder() {
                    ladder(m, at, side, own);
                    continue;
                }
                if b.door().is_some() {
                    let [x0, y0, z0, x1, y1, z1] = b.collision_box().unwrap();
                    cell_box(m, b.look(), at, [x0, y0, z0], [x1, y1, z1], own);
                    continue;
                }
                if let Some(sign) = b.sign() {
                    for (lo, hi) in sign_boxes(sign) {
                        cell_box(m, Block::SignXn, at, lo, hi, own);
                    }
                    continue;
                }
                // Slight per-block variation so flat areas stay readable without textures.
                let tint = 1.0 - ((x * 7 + y * 13 + z * 11).rem_euclid(5)) as f32 * 0.025;
                for (face, (n, shade, corners)) in FACES.iter().enumerate() {
                    let next = hood.get(lx + n[0], y + n[1], lz + n[2]);
                    // Faces are hidden behind solid blocks, and between two panes of glass.
                    if next.opaque() || (next == b && b == Block::Glass) || (face == 3 && y == 0) {
                        continue;
                    }
                    let m = room(&mut out.solid);
                    let start = m.vertices.len() as u16;
                    let open = if smooth { corners.map(|p| openness(hood, [lx, y, lz], *n, p)) } else { [3; 4] };
                    // Face normal for the shaders, stored as 0..2, and whether it sways.
                    let info = [(n[0] + 1) as u8, (n[1] + 1) as u8, (n[2] + 1) as u8, (b == Block::Leaves) as u8];
                    for (p, o) in corners.iter().zip(open) {
                        // The texture brings the colour; the vertex only darkens it.
                        let k = (shade * tint * AO[o] * 255.0) as u8;
                        m.vertices.push(Vert {
                            pos: [x as f32 + p[0], y as f32 + p[1], z as f32 + p[2]],
                            colour: [k, k, k, LIT],
                            uv: textures::uv(b, face, *p),
                            info,
                            light: light_bytes(corner_light(hood, &light, [lx, y, lz], *n, *p, smooth)),
                        });
                    }
                    // Split the quad along the brighter diagonal, so shading stays smooth.
                    let order = if open[0] + open[2] < open[1] + open[3] { [1, 2, 3, 1, 3, 0] } else { [0, 1, 2, 0, 2, 3] };
                    m.indices.extend(order.map(|i| start + i));
                }
            }
        }
    }
    out.solid.retain(|m| !m.indices.is_empty());
    out.light = light.chunk();
    out
}

/// Height of a liquid's surface in its cell.
pub fn liquid_height(kind: Liquid, level: u8, covered: bool) -> f32 {
    if covered {
        return 1.0;
    }
    match kind {
        Liquid::Water => (8.0 - level as f32) / 9.0,
        Liquid::Lava => 0.89 - level as f32 * 0.2,
    }
}

/// The faces of a liquid that touch something else: open air, or a block it does not fill.
fn liquid(m: &mut MeshData, hood: &Hood, light: &Region, [lx, y, lz]: [i32; 3], at: [f32; 3], kind: Liquid, level: u8) {
    let same = |b: Block| matches!(b.liquid(), Some((k, _)) if k == kind);
    let covered = same(hood.get(lx, y + 1, lz));
    let h = liquid_height(kind, level, covered);
    let look = kind.block(0);
    for (face, (n, shade, corners)) in FACES.iter().enumerate() {
        let (nx, ny, nz) = (lx + n[0], y + n[1], lz + n[2]);
        let next = hood.get(nx, ny, nz);
        if next.opaque() || (face == 3 && y == 0) {
            continue;
        }
        // Beside more of the same liquid, only the part of the side above the neighbour's
        // surface shows (a source next to lower, flowing liquid); none if it is as high.
        let mut bottom = 0.0;
        if same(next) {
            let Some((_, nl)) = next.liquid() else { continue };
            bottom = liquid_height(kind, nl, same(hood.get(nx, ny + 1, nz)));
            if n[1] != 0 || bottom >= h - 0.001 {
                continue;
            }
        }
        let ps = corners.map(|c| [c[0], if c[1] > 0.5 { h } else { bottom }, c[2]]);
        let pos = ps.map(|p| [at[0] + p[0], at[1] + p[1], at[2] + p[2]]);
        let uvs = ps.map(|p| textures::uv(look, face, p));
        let l = light_bytes(light.get(lx + n[0], y + n[1], lz + n[2]).max(light.get(lx, y, lz)));
        // The surface is seen from below too, when swimming.
        quad(m, pos, uvs, *shade, l, *n, false, face == 2);
    }
}

/// Two crossed pictures, seen from both sides. Plant tops sway with waving leaves on;
/// a torch on a wall (`Some(Some(side))`) leans out from it.
fn cross(m: &mut MeshData, b: Block, at: [f32; 3], light: [u8; 4], torch: Option<Option<usize>>) {
    let look = b.look();
    let (half, lean, lift) = match torch {
        Some(Some(side)) => {
            let d = crate::world::SIDES[side];
            ([d[0] as f32 * 0.32, d[2] as f32 * 0.32], [-d[0] as f32 * 0.22, -d[2] as f32 * 0.22], 0.2)
        }
        _ => ([0.0, 0.0], [0.0, 0.0], 0.0),
    };
    let width = if torch.is_some() { 0.32 } else { 0.4 };
    for (a, c) in [([-1.0, -1.0], [1.0, 1.0]), ([1.0, -1.0], [-1.0, 1.0])] {
        let corner = |s: [f32; 2], top: f32| {
            [
                at[0] + 0.5 + s[0] * width + half[0] + lean[0] * top,
                at[1] + lift + top,
                at[2] + 0.5 + s[1] * width + half[1] + lean[1] * top,
            ]
        };
        let pos = [corner(a, 0.0), corner(c, 0.0), corner(c, 1.0), corner(a, 1.0)];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].map(|[u, v]| textures::uv(look, 4, [u, 1.0 - v, 0.0]));
        let start = m.vertices.len() as u16;
        let k = (0.92 * 255.0) as u8;
        for (i, (p, uv)) in pos.iter().zip(uvs).enumerate() {
            m.vertices.push(Vert {
                pos: *p,
                colour: [k, k, k, LIT],
                uv,
                info: [1, 2, 1, (b.plant() && i >= 2) as u8],
                light,
            });
        }
        m.indices.extend([0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2].map(|i| start + i));
    }
}

/// A ladder flat against the wall on `side` of its cell, seen from both sides.
fn ladder(m: &mut MeshData, at: [f32; 3], side: usize, light: [u8; 4]) {
    let e = 0.06;
    let (face, ps): (usize, [[f32; 3]; 4]) = match side {
        0 => (1, [[e, 0.0, 0.0], [e, 1.0, 0.0], [e, 1.0, 1.0], [e, 0.0, 1.0]]),
        1 => (0, [[1.0 - e, 0.0, 0.0], [1.0 - e, 0.0, 1.0], [1.0 - e, 1.0, 1.0], [1.0 - e, 1.0, 0.0]]),
        2 => (5, [[0.0, 0.0, e], [1.0, 0.0, e], [1.0, 1.0, e], [0.0, 1.0, e]]),
        _ => (4, [[0.0, 0.0, 1.0 - e], [0.0, 1.0, 1.0 - e], [1.0, 1.0, 1.0 - e], [1.0, 0.0, 1.0 - e]]),
    };
    let pos = ps.map(|p| [at[0] + p[0], at[1] + p[1], at[2] + p[2]]);
    let uvs = ps.map(|p| textures::uv(Block::Ladder, face, p));
    quad(m, pos, uvs, 0.9, light, FACES[face].0, false, true);
}

/// The boxes of a sign: a board on the wall, or a board on a post.
pub fn sign_boxes(sign: Sign) -> Vec<([f32; 3], [f32; 3])> {
    let t = 0.08;
    match sign {
        Sign::Wall(side) => {
            let (lo, hi) = match side {
                0 => ([0.0, 0.25, 0.0], [t, 0.75, 1.0]),
                1 => ([1.0 - t, 0.25, 0.0], [1.0, 0.75, 1.0]),
                2 => ([0.0, 0.25, 0.0], [1.0, 0.75, t]),
                _ => ([0.0, 0.25, 1.0 - t], [1.0, 0.75, 1.0]),
            };
            vec![(lo, hi)]
        }
        Sign::Post(facing) => {
            let across_x = facing >= 2;
            let board = if across_x {
                ([0.0, 0.5, 0.5 - t / 2.0], [1.0, 1.0, 0.5 + t / 2.0])
            } else {
                ([0.5 - t / 2.0, 0.5, 0.0], [0.5 + t / 2.0, 1.0, 1.0])
            };
            vec![board, ([0.46, 0.0, 0.46], [0.54, 0.5, 0.54])]
        }
    }
}

pub struct Job {
    /// Which world the job belongs to; results for an older world are thrown away.
    pub epoch: u64,
    pub chunk: usize,
    /// Edit count of the chunk when the job was sent; a stale result is thrown away.
    pub version: u32,
    pub hood: Hood,
}

pub struct Done {
    pub epoch: u64,
    pub chunk: usize,
    pub version: u32,
    pub built: Built,
}

/// Jobs waiting for a worker: edits first, then chunks coming into view.
#[derive(Default)]
struct Queue {
    urgent: VecDeque<Job>,
    normal: VecDeque<Job>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    closed: bool,
}

/// Worker threads waiting for chunks to mesh.
#[cfg(not(target_arch = "wasm32"))]
pub struct Pool {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<Done>,
    pub workers: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl Pool {
    /// One worker per core, minus one for the main thread.
    pub fn new() -> Self {
        let workers = crate::par::threads().saturating_sub(1).max(1);
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (done_tx, done) = channel();
        for i in 0..workers {
            let (queue, done_tx) = (queue.clone(), done_tx.clone());
            std::thread::Builder::new()
                .name(format!("mesher-{i}"))
                .spawn(move || loop {
                    let job = {
                        let (lock, ready) = &*queue;
                        let Ok(mut q) = lock.lock() else { return };
                        loop {
                            if q.closed {
                                return;
                            }
                            if let Some(job) = q.urgent.pop_front().or_else(|| q.normal.pop_front()) {
                                break job;
                            }
                            q = match ready.wait(q) {
                                Ok(q) => q,
                                Err(_) => return,
                            };
                        }
                    };
                    let built = build(&job.hood);
                    let done = Done { epoch: job.epoch, chunk: job.chunk, version: job.version, built };
                    if done_tx.send(done).is_err() {
                        return;
                    }
                })
                .expect("could not start a mesh thread");
        }
        Pool { queue, done, workers }
    }

    /// Queues a chunk; `urgent` ones (edits) go ahead of everything else.
    pub fn send(&self, job: Job, urgent: bool) {
        let (lock, ready) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            if urgent { q.urgent.push_back(job) } else { q.normal.push_back(job) }
            ready.notify_one();
        }
    }

    /// A finished mesh, if one is waiting.
    pub fn poll(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Pool {
    fn drop(&mut self) {
        let (lock, ready) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            q.closed = true;
        }
        ready.notify_all();
    }
}

/// In a browser there are no threads: chunks are meshed on the main thread, as many as fit
/// in a few milliseconds each frame (at least one), edits first.
#[cfg(target_arch = "wasm32")]
pub struct Pool {
    queue: std::cell::RefCell<Queue>,
    /// When this frame's meshing has to stop; 0 between frames.
    deadline: std::cell::Cell<f64>,
    pub workers: usize,
}

#[cfg(target_arch = "wasm32")]
impl Pool {
    const BUDGET: f64 = 0.006;

    pub fn new() -> Self {
        Pool { queue: Default::default(), deadline: Default::default(), workers: 1 }
    }

    pub fn send(&self, job: Job, urgent: bool) {
        let mut q = self.queue.borrow_mut();
        if urgent { q.urgent.push_back(job) } else { q.normal.push_back(job) }
    }

    /// Meshes the next chunk, while this frame has time left. `None` ends the frame's work.
    pub fn poll(&self) -> Option<Done> {
        let now = macroquad::miniquad::date::now();
        if self.deadline.get() == 0.0 {
            self.deadline.set(now + Self::BUDGET);
        } else if now > self.deadline.get() {
            self.deadline.set(0.0);
            return None;
        }
        let job = {
            let mut q = self.queue.borrow_mut();
            q.urgent.pop_front().or_else(|| q.normal.pop_front())
        };
        let Some(job) = job else {
            self.deadline.set(0.0);
            return None;
        };
        let built = build(&job.hood);
        Some(Done { epoch: job.epoch, chunk: job.chunk, version: job.version, built })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, WorldType};

    #[test]
    fn chunks_mesh_with_light_quickly() {
        let w = World::generate(7, WorldType::Inland, 128, 128);
        let start = std::time::Instant::now();
        let mut faces = 0;
        for cz in 2..5 {
            for cx in 2..5 {
                let b = build(&w.hood(cx, cz));
                assert_eq!(b.light.len(), (CHUNK * CHUNK * H) as usize);
                faces += b.solid.iter().map(|m| m.indices.len() / 6).sum::<usize>();
            }
        }
        let each = start.elapsed().as_secs_f64() * 1000.0 / 9.0;
        eprintln!("{each:.1} ms per chunk, {faces} faces");
        assert!(faces > 1000);
        // Generous, for slow test machines; a chunk takes a few milliseconds here.
        assert!(each < 200.0, "{each} ms per chunk");
    }

    #[test]
    fn lava_beside_lower_lava_has_a_side() {
        let mut w = World::empty(32, 32);
        for x in 0..16 {
            for z in 0..16 {
                w.set(x, 0, z, Block::Stone);
            }
        }
        // A source, and lava that has flowed two steps from it, one block over in +x.
        w.set(5, 1, 5, Block::Lava);
        w.set(6, 1, 5, Block::Lava2);
        let b = build(&w.hood(0, 0));
        let low = 1.0 + liquid_height(Liquid::Lava, 2, false);
        let high = 1.0 + liquid_height(Liquid::Lava, 0, false);
        // The source's +x side, from the flowing lava's surface up to its own.
        let side: Vec<_> = b.solid.iter().flat_map(|m| &m.vertices).filter(|v| v.pos[0] == 6.0 && v.info[0] == 2 && v.pos[2] >= 5.0 && v.pos[2] <= 6.0).map(|v| v.pos[1]).collect();
        assert_eq!(side.len(), 4, "{side:?}");
        assert!(side.iter().all(|y| (y - low).abs() < 1e-4 || (y - high).abs() < 1e-4), "{side:?}");
        // Two sources side by side still hide the face between them.
        w.set(6, 1, 5, Block::Lava);
        let b = build(&w.hood(0, 0));
        assert!(!b.solid.iter().flat_map(|m| &m.vertices).any(|v| v.pos[0] == 6.0 && v.info[0] == 2 && v.pos[2] >= 5.0 && v.pos[2] <= 6.0));
    }
}
