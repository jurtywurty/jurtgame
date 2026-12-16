//! World rendering. Each chunk is uploaded to GPU memory once and only rebuilt when edited,
//! instead of being streamed through macroquad's batcher every frame.
//!
//! Only chunks near the camera have meshes. They are built on worker threads (see
//! `mesher`) as they come into range and dropped again far out of range, so even the
//! largest worlds cost no more GPU memory than the view distance needs.
//!
//! The outline around the targeted block and the sun and moon are drawn in the same pass,
//! so the depth buffer hides them behind terrain.

use crate::fx::{self, Effects, Fx, TerrainUniforms};
use crate::mesher::{Built, Job, Pool};
use crate::skin::Skin;
use crate::textures::{self, WHITE_UV};
use std::sync::Arc;
use crate::world::{World, CHUNK};
use macroquad::miniquad::*;
use macroquad::prelude::{get_internal_gl, vec2, vec3, Mat4, Vec2, Vec3};

/// Vertex colour alpha: 255 is a normal block that the day/night light darkens,
/// 0 is emissive (outline, sun, moon) and ignores the light.
pub const LIT: u8 = 255;
pub const EMISSIVE: u8 = 0;
/// `Vert::info` for things without a block face: pointing up, not swaying.
pub const FLAT: [u8; 4] = [1, 2, 1, 0];
/// `Vert::light` for things not lit by blocks: full sky light, no block light.
pub const BRIGHT: [u8; 4] = [255, 0, 0, 0];

#[repr(C)]
pub struct Vert {
    pub pos: [f32; 3],
    /// Light and tint; the texture supplies the block's own colours.
    pub colour: [u8; 4],
    /// Position in the block texture atlas; `textures::WHITE_UV` for plain colours.
    pub uv: [f32; 2],
    /// For the effect shaders: the face normal plus one on each axis, and 1 for leaves
    /// (which sway). See `FLAT`.
    pub info: [u8; 4],
    /// Sky and block light, 0 to 255 (light level times 17). See `light`.
    pub light: [u8; 4],
}

/// CPU side of a mesh. Indices are u16, so a chunk is split into several of these.
#[derive(Default)]
pub struct MeshData {
    pub vertices: Vec<Vert>,
    pub indices: Vec<u16>,
}

struct GpuMesh {
    vertices: BufferId,
    indices: BufferId,
    count: i32,
}

#[repr(C)]
struct Uniforms {
    mvp: Mat4,
    light: [f32; 4],
    fog_colour: [f32; 4],
    fog_range: [f32; 4],
    extra: [f32; 4],
}

/// Everything drawn besides the terrain.
pub struct Scene {
    pub light: [f32; 4],
    /// Block cell to outline, and whether it is a "ghost" (where a block would be placed).
    pub outline: Option<([i32; 3], bool)>,
    /// Model-view-projection for the sun and moon quads, if above the horizon.
    pub sun: Option<Mat4>,
    pub moon: Option<Mat4>,
    /// The block floating at the lower right of the view: its model-view-projection and block id.
    pub held: Option<(Mat4, usize)>,
    /// The player's own arm when their hand is empty, drawn the same way: its
    /// model-view-projection and their skin.
    pub arm: Option<(Mat4, Arc<Skin>)>,
    /// Fog start and end distance, and 1.0 to switch it on (0.0 for off).
    pub fog: [f32; 3],
    /// Experimental effects to draw with.
    pub fx: Effects,
    pub eye: Vec3,
    /// Same view as the world's, with a far plane far enough for clouds and the sky.
    pub far_mvp: Mat4,
    /// Unit vector towards the sun.
    pub sun_dir: Vec3,
    /// Seconds, for things that move by themselves.
    pub time: f32,
    /// Animals, monsters, dropped items and arrows.
    pub props: Vec<crate::mobs::Prop>,
    /// Sky and block light (0 to 1) where the player stands, for the held item.
    pub here: [f32; 2],
    /// Colour of the water or lava the camera is in: everything fades into it, close by.
    pub under: Option<[f32; 3]>,
    /// Cheats: every block as bright as under the open sky.
    pub fullbright: bool,
}

const VERTEX: &str = "#version 100
attribute vec3 pos;
attribute vec4 colour;
attribute vec2 uv;
attribute vec4 glow;
uniform mat4 mvp;
// The same precision as in the fragment shader: WebGL refuses to link otherwise.
uniform mediump vec4 extra;
varying lowp vec4 v_colour;
varying highp vec2 v_uv;
varying highp float v_depth;
varying mediump vec2 v_light;
void main() {
    gl_Position = mvp * vec4(pos, 1.0);
    v_light = extra.z > 0.5 ? extra.xy : glow.xy / 255.0;
    v_depth = gl_Position.w;
    v_colour = colour / 255.0;
    v_uv = uv;
}";

fn fragment() -> String {
    format!(
        "#version 100
precision mediump float;
varying lowp vec4 v_colour;
varying highp vec2 v_uv;
varying highp float v_depth;
varying mediump vec2 v_light;
uniform sampler2D atlas;
uniform mediump vec4 light;
uniform mediump vec4 fog_colour;
uniform mediump vec4 fog_range;
uniform mediump vec4 extra;
{}
void main() {{
    lowp vec4 tex = texture2D(atlas, v_uv);
    // See-through pixels of plants and glass.
    if (tex.a < 0.5) discard;
    lowp vec3 base = v_colour.rgb * tex.rgb;
    vec3 lit = base * world_light(v_light, light.rgb);
    // Only lit terrain is fogged; the sun, stars and outline stay crisp.
    float fog = clamp((v_depth - fog_range.x) / (fog_range.y - fog_range.x), 0.0, 1.0) * fog_range.z;
    lit = mix(lit, fog_colour.rgb, fog);
    // Emissive things mix towards `light.rgb` by `light.a`; only effects use a mix below 1.
    gl_FragColor = vec4(v_colour.a > 0.5 ? lit : mix(light.rgb, base, light.a), extra.w > 0.5 ? tex.a : 1.0);
}}",
        fx::LIGHT_CURVE
    )
}

/// Corners of each cube face, counter-clockwise seen from outside (-x, +x, +y, -y, -z, +z).
const CORNERS: [[[f32; 3]; 4]; 6] = [
    [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]],
    [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]],
    [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]],
    [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]],
    [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]],
    [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]],
];

fn cuboid(m: &mut MeshData, lo: [f32; 3], hi: [f32; 3], colour: [u8; 4]) {
    for face in CORNERS {
        let start = m.vertices.len() as u16;
        for c in face {
            m.vertices.push(Vert {
                pos: [0, 1, 2].map(|i| lo[i] + (hi[i] - lo[i]) * c[i]),
                colour,
                uv: WHITE_UV,
                info: FLAT,
                light: BRIGHT,
            });
        }
        m.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
    }
}

/// Twelve thin bars along the edges of a unit cube, a hair larger than the block.
fn outline_mesh(colour: [u8; 4]) -> MeshData {
    let (lo, hi, thick) = (-0.006f32, 1.006f32, 0.022f32);
    let mut m = MeshData::default();
    for axis in 0..3 {
        let (o1, o2) = ((axis + 1) % 3, (axis + 2) % 3);
        for a in [false, true] {
            for b in [false, true] {
                let (mut min, mut max) = ([lo; 3], [hi; 3]);
                min[o1] = if a { hi - thick } else { lo };
                max[o1] = min[o1] + thick;
                min[o2] = if b { hi - thick } else { lo };
                max[o2] = min[o2] + thick;
                cuboid(&mut m, min, max, colour);
            }
        }
    }
    m
}

/// A square in the XY plane facing +Z, from -1 to 1.
fn quad_mesh(colour: [u8; 4]) -> MeshData {
    let corners = [[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]];
    MeshData {
        vertices: corners.map(|pos| Vert { pos, colour, uv: WHITE_UV, info: FLAT, light: BRIGHT }).into(),
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn make_mesh(ctx: &mut dyn RenderingBackend, m: &MeshData) -> GpuMesh {
    GpuMesh {
        vertices: ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&m.vertices)),
        indices: ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&m.indices)),
        count: m.indices.len() as i32,
    }
}

/// `extra`: light to use instead of the vertices' (x sky, y block, z 1 to use it), and
/// w 1 to keep the texture's transparency.
fn draw_mesh(ctx: &mut dyn RenderingBackend, m: &GpuMesh, atlas: TextureId, mvp: Mat4, light: [f32; 4], fog: &[[f32; 4]; 2], extra: [f32; 4]) {
    ctx.apply_bindings_from_slice(&[m.vertices], m.indices, &[atlas]);
    ctx.apply_uniforms(UniformsSource::table(&Uniforms { mvp, light, fog_colour: fog[0], fog_range: fog[1], extra }));
    ctx.draw(0, m.count, 1);
}

/// Mesh bookkeeping for one chunk.
#[derive(Clone, Copy, Default)]
struct ChunkState {
    /// Goes up on every edit.
    version: u32,
    /// Version of the mesh on the GPU, if there is one.
    built: Option<u32>,
    /// Version of the newest job sent to the workers, if any.
    sent: Option<u32>,
}

/// Chunks this far past the view distance lose their meshes.
const UNLOAD_MARGIN: f32 = 64.0;

pub struct Renderer {
    pipeline: Pipeline,
    /// The same with blending, for water.
    water_pipeline: Pipeline,
    /// Every block texture, see `textures`.
    atlas: TextureId,
    chunks: Vec<Vec<GpuMesh>>,
    /// Each chunk's water, drawn after everything solid.
    water: Vec<Vec<GpuMesh>>,
    /// Each chunk's light as the mesher worked it out (sky * 16 + block), while it has a
    /// mesh. See `light_at`.
    light: Vec<Option<Vec<u8>>>,
    state: Vec<ChunkState>,
    pool: Pool,
    /// Bumped for every new world, so meshes of the old one are not uploaded.
    epoch: u64,
    /// Jobs sent to the pool and not yet returned, any epoch.
    in_flight: usize,
    /// Edited chunks to send to the workers ahead of everything else.
    urgent: std::collections::BTreeSet<usize>,
    /// Outline bars: [black for the targeted block, white for the placement ghost].
    outline: [GpuMesh; 2],
    sun: GpuMesh,
    moon: GpuMesh,
    /// One small cube per block id, shaded per face; index 0 (air) is unused.
    held: Vec<GpuMesh>,
    /// Body parts of animals and monsters, see `mobs::part_meshes`.
    parts: Vec<GpuMesh>,
    /// A texture for each skin drawn so far, by `Skin::key`.
    skins: std::collections::HashMap<u64, TextureId>,
    /// Effect shaders, made the first time an effect is on.
    fx: Option<Fx>,
    /// They would not compile here: stay with the plain look.
    fx_failed: bool,
    /// Chunks across the world, for finding the ones near the player.
    cw: i32,
}

impl Renderer {
    pub fn new(chunk_count: usize) -> Self {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        let shader = ctx
            .new_shader(
                ShaderSource::Glsl { vertex: VERTEX, fragment: &fragment() },
                ShaderMeta {
                    images: vec!["atlas".to_string()],
                    uniforms: UniformBlockLayout {
                        uniforms: vec![
                            UniformDesc::new("mvp", UniformType::Mat4),
                            UniformDesc::new("light", UniformType::Float4),
                            UniformDesc::new("fog_colour", UniformType::Float4),
                            UniformDesc::new("fog_range", UniformType::Float4),
                            UniformDesc::new("extra", UniformType::Float4),
                        ],
                    },
                },
            )
            .unwrap_or_else(|e| panic!("shader failed to compile: {e:?}"));
        let attrs = [
            VertexAttribute::new("pos", VertexFormat::Float3),
            VertexAttribute::new("colour", VertexFormat::Byte4),
            VertexAttribute::new("uv", VertexFormat::Float2),
            VertexAttribute::new("info", VertexFormat::Byte4),
            VertexAttribute::new("glow", VertexFormat::Byte4),
        ];
        let solid = PipelineParams {
            depth_test: Comparison::LessOrEqual,
            depth_write: true,
            // Faces pointing away from the camera are never visible, so skip them.
            cull_face: CullFace::Back,
            ..Default::default()
        };
        let pipeline = ctx.new_pipeline(&[BufferLayout::default()], &attrs, shader, solid);
        let water_pipeline = ctx.new_pipeline(&[BufferLayout::default()], &attrs, shader, fx::see_through(solid));
        let outline = [
            make_mesh(ctx, &outline_mesh([0, 0, 0, EMISSIVE])),
            make_mesh(ctx, &outline_mesh([255, 255, 255, EMISSIVE])),
        ];
        let atlas = ctx.new_texture_from_rgba8(textures::ATLAS_W as u16, textures::ATLAS_H as u16, &textures::atlas());
        // Crisp pixels up close instead of a blur.
        ctx.texture_set_filter(atlas, FilterMode::Nearest, MipmapFilterMode::None);
        let sun = make_mesh(ctx, &quad_mesh([255, 244, 176, EMISSIVE]));
        let moon = make_mesh(ctx, &quad_mesh([222, 228, 244, EMISSIVE]));
        Renderer {
            pipeline,
            water_pipeline,
            atlas,
            chunks: (0..chunk_count).map(|_| vec![]).collect(),
            water: (0..chunk_count).map(|_| vec![]).collect(),
            light: vec![None; chunk_count],
            state: vec![ChunkState::default(); chunk_count],
            pool: Pool::new(),
            epoch: 0,
            in_flight: 0,
            urgent: Default::default(),
            outline,
            sun,
            moon,
            held: vec![],
            parts: vec![],
            skins: Default::default(),
            fx: None,
            fx_failed: false,
            cw: 1,
        }
    }

    /// Makes every chunk mesh again (keeping the old ones on screen until then), after
    /// something the mesher bakes in changed.
    pub fn remesh_all(&mut self) {
        for s in &mut self.state {
            if s.built.is_some() || s.sent.is_some() {
                s.version += 1;
            }
        }
    }

    /// Compiles the effect shaders if that has not been tried yet. False if they are unusable.
    fn fx_ready(&mut self, ctx: &mut dyn RenderingBackend) -> bool {
        if self.fx.is_none() && !self.fx_failed {
            match Fx::new(ctx) {
                Ok(f) => self.fx = Some(f),
                Err(e) => {
                    macroquad::miniquad::error!("effect shaders failed, using the plain look: {:?}", e);
                    self.fx_failed = true;
                }
            }
        }
        self.fx.is_some()
    }

    /// Where to draw the world when effects go over the finished picture, at `size` pixels.
    /// `None` if the effect shaders cannot run.
    pub fn post_pass(&mut self, size: (u32, u32)) -> Option<RenderPass> {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        if !self.fx_ready(ctx) {
            return None;
        }
        Some(self.fx.as_mut().unwrap().scene_pass(ctx, size))
    }

    /// Puts the world drawn into `post_pass` on the screen, with the scene's effects.
    pub fn composite(&mut self, scene: &Scene) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let Some(f) = self.fx.as_mut() else { return };
        let light = fx::light(scene.sun_dir);
        let at = fx::light_on_screen(scene.far_mvp, scene.eye, &light);
        let ray = if light.night { [0.55, 0.65, 1.0] } else { [1.0, 0.86, 0.62] };
        f.composite(gl.quad_context, &scene.fx, at, ray);
    }

    /// Forgets every chunk mesh, for a new world of `chunk_count` chunks, and the skins'
    /// textures, which belonged to whoever was there.
    pub fn reset(&mut self, chunk_count: usize) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        for (_, t) in self.skins.drain() {
            ctx.delete_texture(t);
        }
        for chunk in 0..self.chunks.len() {
            self.upload(chunk, Built::default());
        }
        self.chunks = (0..chunk_count).map(|_| vec![]).collect();
        self.water = (0..chunk_count).map(|_| vec![]).collect();
        self.light = vec![None; chunk_count];
        self.state = vec![ChunkState::default(); chunk_count];
        self.urgent.clear();
        self.epoch += 1;
    }

    /// Marks chunks as changed by an edit. They are sent to the workers once per frame (in
    /// `stream`) ahead of chunks coming into view, and the old mesh stays on screen until
    /// the new one is back, usually the next frame. Editing never waits for meshing.
    pub fn rebuild(&mut self, chunks: &[usize]) {
        for &c in chunks {
            let Some(s) = self.state.get_mut(c) else { continue };
            // A chunk that was never meshed gets the latest world when it is streamed in.
            if s.built.is_some() || s.sent.is_some() {
                s.version += 1;
                self.urgent.insert(c);
            }
        }
    }

    /// Sky and block light (0 to 15) at a cell, from the meshed chunks. Chunks without a
    /// mesh count as open sky.
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        if x < 0 || z < 0 || y < 0 {
            return (15, 0);
        }
        if y >= crate::world::H {
            return (15, 0);
        }
        let (cx, cz) = (x / CHUNK, z / CHUNK);
        let i = (cz * self.cw.max(1) + cx) as usize;
        if cx >= self.cw {
            return (15, 0);
        }
        match self.light.get(i) {
            Some(Some(l)) => {
                let v = l[crate::world::column_index(x % CHUNK, z % CHUNK) + y as usize];
                (v >> 4, v & 15)
            }
            _ => (15, 0),
        }
    }

    /// Uploads finished meshes, asks the workers for chunks within `radius` blocks of
    /// `centre` (x, z), nearest first, and drops meshes far outside it.
    pub fn stream(&mut self, world: &World, centre: Vec2, radius: f32) {
        while let Some(done) = self.pool.poll() {
            self.in_flight -= 1;
            if done.epoch != self.epoch {
                continue;
            }
            let s = &mut self.state[done.chunk];
            if s.sent == Some(done.version) {
                s.sent = None;
            }
            // Anything newer than what is on screen goes up, even if a later edit is already
            // being meshed, so a chunk that keeps changing (flowing water) still updates.
            if s.built.map_or(true, |b| done.version > b) {
                s.built = Some(done.version);
                self.upload(done.chunk, done.built);
            }
        }
        let (cw, cd) = world.chunks_wide();
        self.cw = cw;
        // Edits first, nearest first, each chunk once however many edits it had this frame.
        let mut urgent: Vec<usize> = std::mem::take(&mut self.urgent).into_iter().collect();
        let near = |i: &usize| {
            let (cx, cz) = ((*i as i32 % cw) * CHUNK + CHUNK / 2, (*i as i32 / cw) * CHUNK + CHUNK / 2);
            (vec2(cx as f32, cz as f32) - centre).length_squared() as i64
        };
        urgent.sort_by_key(near);
        for i in urgent {
            let s = &mut self.state[i];
            if s.sent == Some(s.version) {
                continue;
            }
            s.sent = Some(s.version);
            self.in_flight += 1;
            let hood = world.hood(i as i32 % cw, i as i32 / cw);
            self.pool.send(Job { epoch: self.epoch, chunk: i, version: s.version, hood }, true);
        }
        let dist = |i: usize| {
            let (cx, cz) = ((i as i32 % cw) * CHUNK, (i as i32 / cw) * CHUNK);
            (vec2(cx as f32, cz as f32) + vec2(CHUNK as f32 / 2.0, CHUNK as f32 / 2.0) - centre).length()
        };
        // A chunk's mesh is wanted a little before it enters the view.
        let reach = radius + CHUNK as f32;
        let r = (reach / CHUNK as f32).ceil() as i32 + 1;
        let (ccx, ccz) = ((centre.x / CHUNK as f32).floor() as i32, (centre.y / CHUNK as f32).floor() as i32);
        let mut wanted = vec![];
        for cz in (ccz - r).max(0)..=(ccz + r).min(cd - 1) {
            for cx in (ccx - r).max(0)..=(ccx + r).min(cw - 1) {
                let i = (cz * cw + cx) as usize;
                let s = self.state[i];
                let d = dist(i);
                if d <= reach && s.sent.is_none() && s.built != Some(s.version) {
                    wanted.push((d, i));
                }
            }
        }
        wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A few jobs per worker keeps every core busy without queueing stale work.
        let room = (self.pool.workers * 4).saturating_sub(self.in_flight);
        for (_, i) in wanted.into_iter().take(room) {
            let s = &mut self.state[i];
            s.sent = Some(s.version);
            self.in_flight += 1;
            let hood = world.hood(i as i32 % cw, i as i32 / cw);
            self.pool.send(Job { epoch: self.epoch, chunk: i, version: s.version, hood }, false);
        }
        for i in 0..self.state.len() {
            if self.state[i].built.is_some() && dist(i) > reach + UNLOAD_MARGIN {
                self.state[i].built = None;
                self.upload(i, Built::default());
            }
        }
    }

    /// Chunks that currently have a mesh on the GPU.
    pub fn loaded(&self) -> usize {
        self.state.iter().filter(|s| s.built.is_some()).count()
    }

    /// Uploads the meshes drawn for the held block, indexed by block id.
    pub fn set_held_meshes(&mut self, meshes: &[MeshData]) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        self.held = meshes.iter().map(|m| make_mesh(&mut *ctx, m)).collect();
    }

    fn ensure_parts(&mut self, ctx: &mut dyn RenderingBackend) {
        if self.parts.is_empty() {
            self.parts = crate::mobs::part_meshes().iter().map(|m| make_mesh(ctx, m)).collect();
        }
    }

    fn upload(&mut self, chunk: usize, built: Built) {
        let ctx = unsafe { get_internal_gl() }.quad_context;
        for old in self.chunks[chunk].drain(..).chain(self.water[chunk].drain(..)) {
            ctx.delete_buffer(old.vertices);
            ctx.delete_buffer(old.indices);
        }
        let make = |ctx: &mut dyn RenderingBackend, ms: &[MeshData]| {
            ms.iter().filter(|m| !m.indices.is_empty()).map(|m| make_mesh(ctx, m)).collect::<Vec<_>>()
        };
        self.chunks[chunk] = make(ctx, &built.solid);
        self.water[chunk] = make(ctx, &built.water);
        self.light[chunk] = (!built.light.is_empty()).then_some(built.light);
    }

    /// Draw calls and triangles the listed chunks cost per frame.
    pub fn stats(&self, visible: &[usize]) -> (usize, usize) {
        let meshes = visible.iter().flat_map(|&c| self.chunks[c].iter().chain(&self.water[c]));
        meshes.fold((0, 0), |(n, tris), m| (n + 1, tris + m.count as usize / 3))
    }

    /// Draws the listed chunks into `target`, or straight to the screen.
    pub fn draw(&mut self, target: Option<RenderPass>, visible: &[usize], mvp: Mat4, sky: (f32, f32, f32), scene: &Scene) {
        let mut gl = unsafe { get_internal_gl() };
        gl.flush();
        let ctx = gl.quad_context;
        self.ensure_parts(ctx);
        for skin in scene.props.iter().filter_map(|p| p.skin.as_ref()).chain(scene.arm.as_ref().map(|a| &a.1)) {
            self.skins.entry(skin.key).or_insert_with(|| {
                let t = ctx.new_texture_from_rgba8(crate::skin::SIZE as u16, crate::skin::SIZE as u16, &skin.rgba);
                ctx.texture_set_filter(t, FilterMode::Nearest, MipmapFilterMode::None);
                t
            });
        }
        if scene.fx.shaders() && self.fx_ready(ctx) {
            self.draw_fx(ctx, target, visible, mvp, sky, scene);
            return;
        }
        let sky = scene.under.map_or(sky, |c| (c[0], c[1], c[2]));
        let action = PassAction::clear_color(sky.0, sky.1, sky.2, 1.0);
        match target {
            Some(pass) => ctx.begin_pass(Some(pass), action),
            None => ctx.begin_default_pass(action),
        }
        ctx.apply_pipeline(&self.pipeline);
        let fog = [[sky.0, sky.1, sky.2, 1.0], [scene.fog[0], scene.fog[1].max(scene.fog[0] + 1.0), scene.fog[2], 0.0]];
        let none = [0.0; 4];
        let terrain = if scene.fullbright { [1.0, 0.0, 1.0, 0.0] } else { none };
        for &chunk in visible {
            for m in &self.chunks[chunk] {
                draw_mesh(&mut *ctx, m, self.atlas, mvp, scene.light, &fog, terrain);
            }
        }
        for p in &scene.props {
            if let Some(m) = prop_mesh(&self.parts, &self.held, p) {
                let l = scene.light;
                let light = [l[0] * p.tint[0], l[1] * p.tint[1], l[2] * p.tint[2], l[3]];
                draw_mesh(&mut *ctx, m, texture(&self.skins, self.atlas, p.skin.as_ref()), mvp * p.model, light, &fog, [p.light[0], p.light[1], 1.0, 0.0]);
            }
        }
        if let Some(m) = scene.sun {
            draw_mesh(&mut *ctx, &self.sun, self.atlas, m, scene.light, &fog, none);
        }
        if let Some(m) = scene.moon {
            draw_mesh(&mut *ctx, &self.moon, self.atlas, m, scene.light, &fog, none);
        }
        // Water last, over everything behind it.
        ctx.apply_pipeline(&self.water_pipeline);
        for &chunk in visible {
            for m in &self.water[chunk] {
                draw_mesh(&mut *ctx, m, self.atlas, mvp, scene.light, &fog, [terrain[0], terrain[1], terrain[2], 1.0]);
            }
        }
        ctx.apply_pipeline(&self.pipeline);
        if let Some((cell, ghost)) = scene.outline {
            let at = Mat4::from_translation(vec3(cell[0] as f32, cell[1] as f32, cell[2] as f32));
            draw_mesh(&mut *ctx, &self.outline[ghost as usize], self.atlas, mvp * at, scene.light, &fog, none);
        }
        if let Some((m, id)) = scene.held {
            if let Some(mesh) = self.held.get(id) {
                // Drawn last with a fresh depth buffer so it never sinks into terrain.
                ctx.clear(None, Some(1.0), None);
                let no_fog = [fog[0], [0.0, 1.0, 0.0, 0.0]];
                draw_mesh(&mut *ctx, mesh, self.atlas, m, scene.light, &no_fog, [scene.here[0], scene.here[1], 1.0, 0.0]);
            }
        }
        if let Some((m, skin)) = &scene.arm {
            if let Some(mesh) = self.parts.get(crate::mobs::arm_mesh(skin.slim)) {
                ctx.clear(None, Some(1.0), None);
                let no_fog = [fog[0], [0.0, 1.0, 0.0, 0.0]];
                draw_mesh(&mut *ctx, mesh, texture(&self.skins, self.atlas, Some(skin)), *m, scene.light, &no_fog, [scene.here[0], scene.here[1], 1.0, 0.0]);
            }
        }
        ctx.end_render_pass();
    }
}

impl Renderer {
    /// `draw` with the experimental effects.
    fn draw_fx(&mut self, ctx: &mut dyn RenderingBackend, target: Option<RenderPass>, visible: &[usize], mvp: Mat4, sky: (f32, f32, f32), scene: &Scene) {
        let set = scene.fx;
        let f = self.fx.as_mut().unwrap();
        let light = fx::light(scene.sun_dir);
        let plain = [sky.0, sky.1, sky.2];
        let (zenith, horizon) = fx::sky_colours(plain);
        let back = scene.under.unwrap_or(if set.sky { horizon } else { plain });
        let wave = [0.0, set.waving as i32 as f32, scene.time, 0.0];

        // Shadow map: the world seen from the sun, nearest surface per pixel.
        let mut shadow: Option<(Mat4, TextureId, u32, f32)> = None;
        if set.shadows > 0 && light.strength > 0.0 {
            let (size, radius) = fx::SHADOW_SIZES[set.shadows.min(2) as usize];
            let smvp = fx::shadow_matrix(scene.eye, light.dir, radius, size);
            let map = f.begin_shadows(ctx, size);
            // Casters a little outside the map can still throw shadows into it.
            let reach = radius * 1.5 + CHUNK as f32;
            let cw = self.cw.max(1);
            for (i, meshes) in self.chunks.iter().enumerate() {
                let i = i as i32;
                let centre = vec2(((i % cw) * CHUNK + CHUNK / 2) as f32, ((i / cw) * CHUNK + CHUNK / 2) as f32);
                if meshes.is_empty() || (centre - vec2(scene.eye.x, scene.eye.z)).length() > reach {
                    continue;
                }
                for m in meshes {
                    f.draw_shadow(ctx, m.vertices, m.indices, m.count, self.atlas, smvp, wave);
                }
            }
            for p in &scene.props {
                if let Some(m) = prop_mesh(&self.parts, &self.held, p) {
                    f.draw_shadow(ctx, m.vertices, m.indices, m.count, texture(&self.skins, self.atlas, p.skin.as_ref()), smvp * p.model, [0.0; 4]);
                }
            }
            ctx.end_render_pass();
            shadow = Some((smvp, map, size, 2.0 * radius / size as f32));
        }

        let action = PassAction::clear_color(back[0], back[1], back[2], 0.0);
        match target {
            Some(pass) => ctx.begin_pass(Some(pass), action),
            None => ctx.begin_default_pass(action),
        }
        let up = scene.sun_dir.y;
        if set.sky && scene.under.is_none() {
            let day = 1.0 - (-up / 0.2).clamp(0.0, 1.0);
            let night = (-up / 0.25).clamp(0.0, 1.0);
            f.draw_sky(ctx, scene.far_mvp.inverse(), scene.eye, zenith, horizon, scene.sun_dir, day, night);
        }
        let fog_range = [scene.fog[0], scene.fog[1].max(scene.fog[0] + 1.0), scene.fog[2], 0.0];
        let uniforms = |mvp: Mat4, lit: bool, fog: bool| TerrainUniforms {
            mvp,
            shadow_mvp: shadow.map_or(Mat4::IDENTITY, |s| s.0),
            sun: [light.dir.x, light.dir.y, light.dir.z, 0.0],
            opts: [0.0, wave[1], wave[2], shadow.map_or(0.0, |s| s.3 * 1.5)],
            light: scene.light,
            fog_colour: [back[0], back[1], back[2], 1.0],
            fog_range: if fog { fog_range } else { [0.0, 1.0, 0.0, 0.0] },
            sun_colour: [light.colour[0], light.colour[1], light.colour[2], light.strength],
            shade: [light.shade[0], light.shade[1], light.shade[2], 1.0],
            shadow_params: [
                shadow.map_or(0.0, |s| 0.75 / s.2 as f32),
                0.2 / (2.0 * fx::SHADOW_DEPTH),
                (lit && shadow.is_some()) as i32 as f32,
                0.0,
            ],
            extra: [0.0; 4],
        };
        let shadow_tex = shadow.map_or(self.atlas, |s| s.1);
        let mut world = uniforms(mvp, true, true);
        if scene.fullbright {
            world.extra = [1.0, 0.0, 1.0, 0.0];
        }
        // A prop's mesh is in its own space: carry the matrices and the sun into it.
        let prop_uniforms = |p: &crate::mobs::Prop| {
            let mut u = uniforms(mvp * p.model, true, true);
            u.shadow_mvp = shadow.map_or(Mat4::IDENTITY, |s| s.0 * p.model);
            let sun = p.model.inverse().transform_vector3(light.dir).normalize_or_zero();
            u.sun = [sun.x, sun.y, sun.z, 0.0];
            u.opts[1] = 0.0;
            for i in 0..3 {
                u.light[i] *= p.tint[i];
            }
            u.extra = [p.light[0], p.light[1], 1.0, 0.0];
            u
        };
        let draw_with = |ctx: &mut dyn RenderingBackend, m: &GpuMesh, u: &TerrainUniforms, picture: TextureId| {
            ctx.apply_bindings_from_slice(&[m.vertices], m.indices, &[picture, shadow_tex]);
            ctx.apply_uniforms(UniformsSource::table(u));
            ctx.draw(0, m.count, 1);
        };
        let draw = |ctx: &mut dyn RenderingBackend, m: &GpuMesh, u: &TerrainUniforms| draw_with(ctx, m, u, self.atlas);

        // Sun and moon first: everything else is in front of them.
        ctx.apply_pipeline(&f.terrain);
        for body in [scene.sun, scene.moon].into_iter().flatten() {
            draw(ctx, if Some(body) == scene.sun { &self.sun } else { &self.moon }, &uniforms(body, false, false));
        }
        // Below the clouds every block is in front of them, so they go under the terrain;
        // from above they cover it.
        let rgb = [scene.light[0], scene.light[1], scene.light[2]];
        let above = scene.eye.y > fx::CLOUD_Y;
        if set.clouds && !above {
            f.draw_clouds(ctx, scene.far_mvp, scene.eye, rgb, horizon, scene.time);
            ctx.apply_pipeline(&f.terrain);
        }
        for &chunk in visible {
            for m in &self.chunks[chunk] {
                draw(ctx, m, &world);
            }
        }
        for p in &scene.props {
            if let Some(m) = prop_mesh(&self.parts, &self.held, p) {
                draw_with(ctx, m, &prop_uniforms(p), texture(&self.skins, self.atlas, p.skin.as_ref()));
            }
        }
        if let Some((cell, ghost)) = scene.outline {
            let at = Mat4::from_translation(vec3(cell[0] as f32, cell[1] as f32, cell[2] as f32));
            draw(ctx, &self.outline[ghost as usize], &uniforms(mvp * at, false, true));
        }
        ctx.apply_pipeline(&f.water);
        let mut water = uniforms(mvp, true, true);
        water.extra = world.extra;
        water.extra[3] = 1.0;
        for &chunk in visible {
            for m in &self.water[chunk] {
                draw(ctx, m, &water);
            }
        }
        ctx.apply_pipeline(&f.terrain);
        if set.clouds && above {
            f.draw_clouds(ctx, scene.far_mvp, scene.eye, rgb, horizon, scene.time);
            ctx.apply_pipeline(&f.terrain);
        }
        if let Some((m, id)) = scene.held {
            if let Some(mesh) = self.held.get(id) {
                ctx.clear(None, Some(1.0), None);
                let mut u = uniforms(m, false, false);
                u.extra = [scene.here[0], scene.here[1], 1.0, 0.0];
                draw(ctx, mesh, &u);
            }
        }
        if let Some((m, skin)) = &scene.arm {
            if let Some(mesh) = self.parts.get(crate::mobs::arm_mesh(skin.slim)) {
                ctx.clear(None, Some(1.0), None);
                let mut u = uniforms(*m, false, false);
                u.extra = [scene.here[0], scene.here[1], 1.0, 0.0];
                draw_with(ctx, mesh, &u, texture(&self.skins, self.atlas, Some(skin)));
            }
        }
        ctx.end_render_pass();
    }
}

/// What a mesh shows: a skin's picture, or the block textures.
fn texture(skins: &std::collections::HashMap<u64, TextureId>, atlas: TextureId, skin: Option<&Arc<Skin>>) -> TextureId {
    skin.and_then(|s| skins.get(&s.key)).copied().unwrap_or(atlas)
}

/// The GPU mesh a prop is drawn with.
fn prop_mesh<'a>(parts: &'a [GpuMesh], held: &'a [GpuMesh], p: &crate::mobs::Prop) -> Option<&'a GpuMesh> {
    match p.mesh {
        crate::mobs::PropMesh::Part(i) => parts.get(i),
        crate::mobs::PropMesh::Held(i) => held.get(i),
    }
}

pub fn view_matrix(eye: Vec3, look: Vec3, size: Vec2, far: f32, fov_degrees: f32) -> Mat4 {
    let size = size.max(vec2(1.0, 1.0));
    Mat4::perspective_rh_gl(fov_degrees.to_radians(), size.x / size.y, 0.1, far)
        * Mat4::look_at_rh(eye, eye + look, Vec3::Y)
}

