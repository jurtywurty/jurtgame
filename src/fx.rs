//! Experimental shader effects, switched on in the EXPERIMENTAL settings tab: sun shadows,
//! waving leaves, a gradient sky with stars, clouds, god rays, bloom and colour grading.
//! Smooth lighting is done by the mesher instead (see `mesher::SMOOTH`).
//!
//! The shaders are only compiled the first time an effect is switched on, so a GPU that
//! cannot run them still plays the game with the plain look. Everything sticks to
//! OpenGL ES 2 so it runs on phones too.

use macroquad::miniquad::*;
use macroquad::prelude::{Mat4, Vec3};

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Effects {
    /// 0 off, 1 low (smaller, closer shadows), 2 high.
    pub shadows: u8,
    pub smooth: bool,
    pub waving: bool,
    pub sky: bool,
    pub clouds: bool,
    pub rays: bool,
    pub bloom: bool,
    pub grade: bool,
}

impl Effects {
    /// Anything that needs the effect shaders. Smooth lighting alone does not.
    pub fn shaders(&self) -> bool {
        Effects { smooth: false, ..*self } != Effects::default()
    }

    /// Effects drawn over the finished picture, which then has to go through a texture.
    pub fn post(&self) -> bool {
        self.rays || self.bloom || self.grade
    }
}

/// Shadow map size in pixels and the distance it covers around the player, per quality.
pub const SHADOW_SIZES: [(u32, f32); 3] = [(0, 0.0), (1024, 40.0), (2048, 64.0)];
/// Depth range of the shadow map either side of the player, along the light.
pub const SHADOW_DEPTH: f32 = 160.0;
/// Height of the cloud layer, above the highest blocks.
pub const CLOUD_Y: f32 = 152.0;
const CLOUD_HALF: f32 = 640.0;

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Colour straight up and at the horizon, from the plain sky colour. The horizon is also
/// what distant terrain fades into.
pub fn sky_colours(sky: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let bright = sky[0] * 0.3 + sky[1] * 0.5 + sky[2] * 0.2;
    let zenith = [sky[0] * 0.58, sky[1] * 0.74, (sky[2] * 1.04).min(1.0)];
    let horizon = mix3(sky, [1.0, 0.97, 0.93], 0.4 * bright);
    (zenith, horizon)
}

/// Where light comes from: the sun by day, the moon (weaker, bluer) by night.
pub struct Light {
    /// Unit vector towards the light.
    pub dir: Vec3,
    /// 0 when the light is at or below the horizon, 1 for a high sun.
    pub strength: f32,
    /// Sunlit surfaces are multiplied by this, shadowed ones by `shade`.
    pub colour: [f32; 3],
    pub shade: [f32; 3],
    /// The moon, not the sun.
    pub night: bool,
}

pub fn light(sun: Vec3) -> Light {
    if sun.y >= 0.0 {
        // Low sun is warm, high sun nearly white.
        let low = 1.0 - smooth(0.05, 0.45, sun.y);
        Light {
            dir: sun,
            strength: smooth(0.0, 0.12, sun.y),
            colour: mix3([1.08, 1.02, 0.92], [1.18, 0.92, 0.7], low),
            shade: mix3([0.62, 0.68, 0.82], [0.6, 0.6, 0.75], low),
            night: false,
        }
    } else {
        Light { dir: -sun, strength: smooth(0.0, 0.12, -sun.y) * 0.45, colour: [1.0, 1.05, 1.18], shade: [0.84, 0.87, 0.97], night: true }
    }
}

/// Light-space matrix of a shadow map `size` pixels wide covering `radius` blocks around
/// `centre`. The centre snaps to whole shadow pixels so shadows do not crawl as you walk.
pub fn shadow_matrix(centre: Vec3, dir: Vec3, radius: f32, size: u32) -> Mat4 {
    let up = if dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let view = Mat4::look_at_rh(Vec3::ZERO, -dir, up);
    let c = view.transform_point3(centre);
    let texel = 2.0 * radius / size as f32;
    let (x, y) = ((c.x / texel).round() * texel, (c.y / texel).round() * texel);
    Mat4::orthographic_rh_gl(x - radius, x + radius, y - radius, y + radius, -c.z - SHADOW_DEPTH, -c.z + SHADOW_DEPTH) * view
}

const HIGH_PRECISION: &str = "#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
";

/// Brightness from sky and block light (0..1 each, from the vertex or a prop's cell): each
/// level down dims by a fifth, sky light takes the day's colour and block light is warm.
pub const LIGHT_CURVE: &str = "
vec3 world_light(vec2 l, vec3 day) {
    vec2 c = pow(vec2(0.8), (1.0 - l) * 15.0);
    return max(day * c.x, vec3(1.08, 0.88, 0.62) * c.y) + 0.025;
}
";

/// Leaves (flag 1) sway a little in the wind.
const SWAY: &str = "
vec3 sway(vec3 p, float flag, float on, float t) {
    if (on < 0.5 || abs(flag - 1.0) > 0.5) return p;
    float a = sin(t * 1.7 + p.x * 0.9 + p.z * 0.6) * 0.5 + sin(t * 2.9 + p.z * 1.3 - p.y) * 0.5;
    return p + vec3(a * 0.06, sin(t * 2.3 + p.x + p.z) * 0.025, a * 0.05);
}
";

pub fn terrain_vertex() -> String {
    format!(
        "#version 100
attribute vec3 pos;
attribute vec4 colour;
attribute vec2 uv;
attribute vec4 info;
attribute vec4 glow;
uniform mat4 mvp;
uniform mat4 shadow_mvp;
uniform vec4 sun;
uniform vec4 opts;
uniform vec4 extra;
varying lowp vec4 v_colour;
varying highp vec2 v_uv;
varying highp float v_depth;
varying highp vec3 v_shadow;
varying mediump float v_ndl;
varying mediump vec2 v_light;
{SWAY}
void main() {{
    vec3 p = sway(pos, info.w, opts.y, opts.z);
    v_light = extra.z > 0.5 ? extra.xy : glow.xy / 255.0;
    gl_Position = mvp * vec4(p, 1.0);
    v_depth = gl_Position.w;
    v_colour = colour / 255.0;
    v_uv = uv;
    vec3 n = info.xyz - 1.0;
    v_ndl = dot(n, sun.xyz);
    // Looked up a little off the surface, so a face does not shadow itself.
    vec4 s = shadow_mvp * vec4(p + n * opts.w, 1.0);
    v_shadow = s.xyz * 0.5 + 0.5;
}}"
    )
}

pub fn terrain_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying lowp vec4 v_colour;
varying highp vec2 v_uv;
varying highp float v_depth;
varying highp vec3 v_shadow;
varying mediump float v_ndl;
varying mediump vec2 v_light;
uniform sampler2D atlas;
uniform sampler2D shadow_map;
uniform vec4 extra;
uniform vec4 light;
uniform vec4 fog_colour;
uniform vec4 fog_range;
uniform vec4 sun_colour;
uniform vec4 shade;
uniform vec4 shadow_params;
{LIGHT_CURVE}
float unpack(vec4 c) {{
    return dot(c, vec4(1.0, 1.0 / 255.0, 1.0 / 65025.0, 1.0 / 16581375.0));
}}
float tap(vec2 at, float z) {{
    return unpack(texture2D(shadow_map, at)) < z ? 0.0 : 1.0;
}}
float sunlight() {{
    if (v_ndl <= 0.0) return 0.0;
    vec3 s = v_shadow;
    vec2 edge = abs(s.xy - 0.5) * 2.0;
    float outside = max(edge.x, edge.y);
    if (outside >= 1.0 || s.z >= 1.0) return 1.0;
    float z = s.z - shadow_params.y;
    float t = shadow_params.x;
    float v = tap(s.xy + vec2(-t, -t), z) + tap(s.xy + vec2(t, -t), z) + tap(s.xy + vec2(-t, t), z) + tap(s.xy + vec2(t, t), z);
    // Fade out towards the edge of the shadow map instead of a hard line.
    return mix(v * 0.25, 1.0, smoothstep(0.8, 1.0, outside));
}}
void main() {{
    vec4 tex = texture2D(atlas, v_uv);
    if (tex.a < 0.5) discard;
    vec3 base = v_colour.rgb * tex.rgb;
    vec3 lit = base * world_light(v_light, light.rgb);
    if (shadow_params.z > 0.5 && v_colour.a > 0.5) {{
        // Only where the sky reaches: deep in caves the torches light things alone.
        float direct = sunlight() * smoothstep(0.0, 0.3, v_ndl);
        float open = smoothstep(0.4, 1.0, v_light.x);
        lit *= mix(vec3(1.0), mix(shade.rgb, sun_colour.rgb, direct), sun_colour.w * open);
    }}
    float fog = clamp((v_depth - fog_range.x) / (fog_range.y - fog_range.x), 0.0, 1.0) * fog_range.z;
    lit = mix(lit, fog_colour.rgb, fog);
    // Alpha marks solid things (1) and sky (0), for the god rays; water keeps its own.
    if (v_colour.a > 0.5) {{
        gl_FragColor = vec4(lit, extra.w > 0.5 ? tex.a : 1.0);
    }} else {{
        gl_FragColor = vec4(mix(light.rgb, base, light.a), 0.0);
    }}
}}"
    )
}

pub fn shadow_vertex() -> String {
    format!(
        "#version 100
attribute vec3 pos;
attribute vec2 uv;
attribute vec4 info;
uniform mat4 mvp;
uniform vec4 opts;
varying highp float v_z;
varying highp vec2 v_uv;
{SWAY}
void main() {{
    gl_Position = mvp * vec4(sway(pos, info.w, opts.y, opts.z), 1.0);
    v_z = gl_Position.z * 0.5 + 0.5;
    v_uv = uv;
}}"
    )
}

/// Depth packed into all four colour channels, as plain ES 2 has no depth textures to read.
pub fn shadow_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp float v_z;
varying highp vec2 v_uv;
uniform sampler2D atlas;
void main() {{
    // Plants cast the shape of their picture, not a square.
    if (texture2D(atlas, v_uv).a < 0.5) discard;
    float d = clamp(v_z, 0.0, 0.99999);
    vec4 e = fract(vec4(1.0, 255.0, 65025.0, 16581375.0) * d);
    gl_FragColor = e - e.yzww * vec4(1.0 / 255.0, 1.0 / 255.0, 1.0 / 255.0, 0.0);
}}"
    )
}

/// A square covering the screen; `v_uv` runs 0..1 across it.
pub const QUAD_VERTEX: &str = "#version 100
attribute vec2 pos;
varying highp vec2 v_uv;
void main() {
    gl_Position = vec4(pos, 0.0, 1.0);
    v_uv = pos * 0.5 + 0.5;
}";

pub fn sky_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp vec2 v_uv;
uniform mat4 inv_mvp;
uniform vec4 eye;
uniform vec4 zenith;
uniform vec4 horizon;
uniform vec4 sun;
uniform vec4 stars;
void main() {{
    vec4 far = inv_mvp * vec4(v_uv * 2.0 - 1.0, 1.0, 1.0);
    vec3 dir = normalize(far.xyz / far.w - eye.xyz);
    float up = dir.y;
    vec3 col = mix(horizon.rgb, zenith.rgb, pow(clamp(up, 0.0, 1.0), 0.55));
    float sd = max(dot(dir, sun.xyz), 0.0);
    col += vec3(1.0, 0.8, 0.55) * (pow(sd, 6.0) * 0.22 + pow(sd, 48.0) * 0.45) * sun.w;
    float md = max(dot(dir, -sun.xyz), 0.0);
    col += vec3(0.45, 0.55, 0.85) * pow(md, 24.0) * 0.3 * stars.x;
    if (stars.x > 0.01 && up > 0.0) {{
        vec3 q = floor(dir * 160.0);
        float h = fract(sin(dot(q, vec3(12.9898, 78.233, 45.164))) * 43758.5453);
        col += vec3(smoothstep(0.996, 1.0, h) * stars.x * smoothstep(0.0, 0.25, up));
    }}
    gl_FragColor = vec4(col, 0.0);
}}"
    )
}

pub const CLOUD_VERTEX: &str = "#version 100
attribute vec2 pos;
uniform mat4 mvp;
uniform vec4 area;
varying highp vec2 v_world;
void main() {
    vec3 w = vec3(area.x + pos.x * area.z, area.w, area.y + pos.y * area.z);
    gl_Position = mvp * vec4(w, 1.0);
    v_world = w.xz;
}";

pub fn cloud_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp vec2 v_world;
uniform sampler2D noise;
uniform vec4 light;
uniform vec4 horizon;
uniform vec4 cloud;
uniform vec4 extent;
void main() {{
    vec2 p = v_world / 256.0 + vec2(cloud.x * 0.004, cloud.x * 0.0013);
    float n = texture2D(noise, p).r * 0.55 + texture2D(noise, p * 2.7 + 0.37).r * 0.3 + texture2D(noise, p * 6.3 + 0.71).r * 0.15;
    float a = smoothstep(cloud.y, cloud.y + 0.2, n);
    float dist = length(v_world - cloud.zw);
    a *= 1.0 - smoothstep(extent.x * 0.45, extent.x * 0.9, dist);
    // Thick parts are darker underneath.
    vec3 col = mix(vec3(1.0), vec3(0.7, 0.73, 0.8), smoothstep(cloud.y + 0.08, cloud.y + 0.4, n)) * light.rgb;
    col = mix(col, horizon.rgb, smoothstep(extent.x * 0.12, extent.x * 0.8, dist) * 0.8);
    gl_FragColor = vec4(col, a * 0.92);
}}"
    )
}

/// The bright parts of the picture, at a quarter of its size, for bloom.
pub fn bright_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp vec2 v_uv;
uniform sampler2D tex;
uniform vec4 params;
void main() {{
    vec2 t = params.yz;
    vec3 c = (texture2D(tex, v_uv - t).rgb + texture2D(tex, v_uv + vec2(t.x, -t.y)).rgb
        + texture2D(tex, v_uv + vec2(-t.x, t.y)).rgb + texture2D(tex, v_uv + t).rgb) * 0.25;
    // By brightness, not the strongest channel: a plain blue sky does not glow, the sun does.
    float l = dot(c, vec3(0.3, 0.5, 0.2));
    gl_FragColor = vec4(c * smoothstep(params.x, 1.0, l), 1.0);
}}"
    )
}

/// One direction of a 9-tap Gaussian blur, in five texture reads.
pub fn blur_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp vec2 v_uv;
uniform sampler2D tex;
uniform vec4 dir;
void main() {{
    vec2 d = dir.xy;
    vec3 c = texture2D(tex, v_uv).rgb * 0.227027;
    c += (texture2D(tex, v_uv + d * 1.3846).rgb + texture2D(tex, v_uv - d * 1.3846).rgb) * 0.3162162;
    c += (texture2D(tex, v_uv + d * 3.2308).rgb + texture2D(tex, v_uv - d * 3.2308).rgb) * 0.0702703;
    gl_FragColor = vec4(c, 1.0);
}}"
    )
}

/// The finished picture to the screen, with bloom, god rays and colour grading.
pub fn composite_fragment() -> String {
    format!(
        "#version 100
{HIGH_PRECISION}
varying highp vec2 v_uv;
uniform sampler2D scene;
uniform sampler2D bloom;
uniform vec4 params;
uniform vec4 sun_pos;
uniform vec4 ray_colour;
void main() {{
    vec3 c = texture2D(scene, v_uv).rgb;
    if (params.x > 0.0) {{
        c += texture2D(bloom, v_uv).rgb * params.x;
    }}
    if (params.y > 0.0) {{
        // March towards the sun, adding up bright sky that is not blocked by anything.
        vec2 d = (sun_pos.xy - v_uv) / 32.0;
        vec2 at = v_uv;
        float w = 1.0;
        float acc = 0.0;
        for (int i = 0; i < 32; i++) {{
            at += d;
            vec4 q = texture2D(scene, at);
            acc += (1.0 - q.a) * max(dot(q.rgb, vec3(0.3, 0.5, 0.2)) - 0.75, 0.0) * w;
            w *= 0.965;
        }}
        vec2 off = (v_uv - sun_pos.xy) * vec2(params.w, 1.0);
        float near = 1.0 / (1.0 + dot(off, off) * 5.0);
        c += ray_colour.rgb * acc * (5.0 / 32.0) * params.y * near;
    }}
    if (params.z > 0.5) {{
        // A gentle film look: more contrast, a little more colour in bright parts (not in
        // the dark, where it turns night green), warm highlights, dark corners.
        c = clamp(c, 0.0, 1.0);
        c = mix(c, c * c * (3.0 - 2.0 * c), 0.25);
        float l = dot(c, vec3(0.299, 0.587, 0.114));
        c = mix(vec3(l), c, 1.0 + 0.12 * smoothstep(0.15, 0.5, l)) * vec3(1.03, 1.0, 0.96);
        float vig = smoothstep(1.25, 0.4, length((v_uv - 0.5) * 2.0 * vec2(1.0, 0.85)));
        c *= mix(0.7, 1.0, vig);
    }}
    gl_FragColor = vec4(c, 1.0);
}}"
    )
}

#[repr(C)]
pub struct TerrainUniforms {
    pub mvp: Mat4,
    pub shadow_mvp: Mat4,
    pub sun: [f32; 4],
    pub opts: [f32; 4],
    pub light: [f32; 4],
    pub fog_colour: [f32; 4],
    pub fog_range: [f32; 4],
    pub sun_colour: [f32; 4],
    pub shade: [f32; 4],
    pub shadow_params: [f32; 4],
    /// Light to use instead of the vertices' (x sky, y block, z 1 to use it), and w 1 for
    /// see-through water.
    pub extra: [f32; 4],
}

#[repr(C)]
struct ShadowUniforms {
    mvp: Mat4,
    opts: [f32; 4],
}

#[repr(C)]
struct SkyUniforms {
    inv_mvp: Mat4,
    eye: [f32; 4],
    zenith: [f32; 4],
    horizon: [f32; 4],
    sun: [f32; 4],
    stars: [f32; 4],
}

#[repr(C)]
struct CloudUniforms {
    mvp: Mat4,
    area: [f32; 4],
    light: [f32; 4],
    horizon: [f32; 4],
    cloud: [f32; 4],
    extent: [f32; 4],
}

#[repr(C)]
struct CompositeUniforms {
    params: [f32; 4],
    sun_pos: [f32; 4],
    ray_colour: [f32; 4],
}

/// `solid` made see-through: blended by the source alpha. The colour target's alpha (solid
/// or sky, for god rays) is kept. It still writes depth, because miniquad only tests depth
/// for pipelines that write it; see-through things are drawn after everything solid.
pub fn see_through(solid: PipelineParams) -> PipelineParams {
    PipelineParams {
        color_blend: Some(BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha))),
        alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::Zero, BlendFactor::One)),
        ..solid
    }
}

/// A texture to draw into, with a depth buffer if asked for.
pub struct Target {
    pub colour: TextureId,
    pub pass: RenderPass,
    pub size: (u32, u32),
}

impl Target {
    fn new(ctx: &mut dyn RenderingBackend, (w, h): (u32, u32), depth: bool, filter: FilterMode) -> Target {
        let params = TextureParams { width: w, height: h, min_filter: filter, mag_filter: filter, ..Default::default() };
        let colour = ctx.new_render_texture(params);
        let depth = depth.then(|| {
            ctx.new_render_texture(TextureParams { format: TextureFormat::Depth, width: w, height: h, ..Default::default() })
        });
        Target { colour, pass: ctx.new_render_pass(colour, depth), size: (w, h) }
    }

    /// Keeps `slot` at the given size, replacing it when the size changed.
    fn ensure(ctx: &mut dyn RenderingBackend, slot: &mut Option<Target>, size: (u32, u32), depth: bool, filter: FilterMode) -> RenderPass {
        if slot.as_ref().map_or(true, |t| t.size != size) {
            if let Some(old) = slot.take() {
                ctx.delete_render_pass(old.pass);
            }
            *slot = Some(Target::new(ctx, size, depth, filter));
        }
        slot.as_ref().unwrap().pass
    }
}

fn shader(ctx: &mut dyn RenderingBackend, vertex: &str, fragment: &str, images: &[&str], uniforms: &[(&str, UniformType)]) -> Result<ShaderId, ShaderError> {
    ctx.new_shader(
        ShaderSource::Glsl { vertex, fragment },
        ShaderMeta {
            images: images.iter().map(|s| s.to_string()).collect(),
            uniforms: UniformBlockLayout { uniforms: uniforms.iter().map(|(n, t)| UniformDesc::new(n, *t)).collect() },
        },
    )
}

/// Seamless smooth noise for the clouds, 64 x 64.
fn noise_texture() -> Vec<u8> {
    const N: usize = 64;
    let hash = |x: i32, y: i32, seed: u32| {
        let mut n = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed.wrapping_mul(2_654_435_761);
        n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
        ((n ^ (n >> 16)) & 0xffff) as f32 / 65535.0
    };
    let value = |x: usize, y: usize, cells: i32, seed: u32| {
        let (fx, fy) = (x as f32 * cells as f32 / N as f32, y as f32 * cells as f32 / N as f32);
        let (gx, gy) = (fx.floor() as i32, fy.floor() as i32);
        let s = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (s(fx - gx as f32), s(fy - gy as f32));
        let at = |x: i32, y: i32| hash(x.rem_euclid(cells), y.rem_euclid(cells), seed);
        let top = at(gx, gy) + (at(gx + 1, gy) - at(gx, gy)) * tx;
        let bottom = at(gx, gy + 1) + (at(gx + 1, gy + 1) - at(gx, gy + 1)) * tx;
        top + (bottom - top) * ty
    };
    let mut img = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let v = value(x, y, 4, 1) * 0.5 + value(x, y, 8, 2) * 0.3 + value(x, y, 16, 3) * 0.2;
            let b = (v.clamp(0.0, 1.0) * 255.0) as u8;
            img.extend([b, b, b, 255]);
        }
    }
    img
}

pub struct Fx {
    pub terrain: Pipeline,
    shadow: Pipeline,
    /// The terrain shader with blending, for water.
    pub water: Pipeline,
    sky: Pipeline,
    clouds: Pipeline,
    bright: Pipeline,
    blur: Pipeline,
    composite: Pipeline,
    quad: (BufferId, BufferId),
    noise: TextureId,
    shadow_map: Option<Target>,
    scene: Option<Target>,
    bloom: [Option<Target>; 2],
}

impl Fx {
    pub fn new(ctx: &mut dyn RenderingBackend) -> Result<Fx, ShaderError> {
        use UniformType::{Float4, Mat4 as M4};
        let terrain_shader = shader(
            ctx,
            &terrain_vertex(),
            &terrain_fragment(),
            &["atlas", "shadow_map"],
            &[
                ("mvp", M4),
                ("shadow_mvp", M4),
                ("sun", Float4),
                ("opts", Float4),
                ("light", Float4),
                ("fog_colour", Float4),
                ("fog_range", Float4),
                ("sun_colour", Float4),
                ("shade", Float4),
                ("shadow_params", Float4),
                ("extra", Float4),
            ],
        )?;
        let shadow_shader = shader(ctx, &shadow_vertex(), &shadow_fragment(), &["atlas"], &[("mvp", M4), ("opts", Float4)])?;
        let sky_shader = shader(
            ctx,
            QUAD_VERTEX,
            &sky_fragment(),
            &[],
            &[("inv_mvp", M4), ("eye", Float4), ("zenith", Float4), ("horizon", Float4), ("sun", Float4), ("stars", Float4)],
        )?;
        let cloud_shader = shader(
            ctx,
            CLOUD_VERTEX,
            &cloud_fragment(),
            &["noise"],
            &[("mvp", M4), ("area", Float4), ("light", Float4), ("horizon", Float4), ("cloud", Float4), ("extent", Float4)],
        )?;
        let bright_shader = shader(ctx, QUAD_VERTEX, &bright_fragment(), &["tex"], &[("params", Float4)])?;
        let blur_shader = shader(ctx, QUAD_VERTEX, &blur_fragment(), &["tex"], &[("dir", Float4)])?;
        let composite_shader = shader(
            ctx,
            QUAD_VERTEX,
            &composite_fragment(),
            &["scene", "bloom"],
            &[("params", Float4), ("sun_pos", Float4), ("ray_colour", Float4)],
        )?;

        let block_attrs = [
            VertexAttribute::new("pos", VertexFormat::Float3),
            VertexAttribute::new("colour", VertexFormat::Byte4),
            VertexAttribute::new("uv", VertexFormat::Float2),
            VertexAttribute::new("info", VertexFormat::Byte4),
            VertexAttribute::new("glow", VertexFormat::Byte4),
        ];
        let quad_attrs = [VertexAttribute::new("pos", VertexFormat::Float2)];
        let layout = [BufferLayout::default()];
        let solid = PipelineParams {
            depth_test: Comparison::LessOrEqual,
            depth_write: true,
            cull_face: CullFace::Back,
            ..Default::default()
        };
        let flat = PipelineParams { depth_test: Comparison::Always, depth_write: false, ..Default::default() };
        let terrain = ctx.new_pipeline(&layout, &block_attrs, terrain_shader, solid);
        let water = ctx.new_pipeline(&layout, &block_attrs, terrain_shader, see_through(solid));
        // Both sides of every face cast shadows, so thin things like a single layer still do.
        let shadow = ctx.new_pipeline(&layout, &block_attrs, shadow_shader, PipelineParams { cull_face: CullFace::Nothing, ..solid });
        let sky = ctx.new_pipeline(&layout, &quad_attrs, sky_shader, flat);
        let clouds = ctx.new_pipeline(
            &layout,
            &quad_attrs,
            cloud_shader,
            PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                // Clouds count as solid for the god rays as far as they are thick.
                alpha_blend: Some(BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::OneMinusValue(BlendValue::SourceAlpha))),
                ..flat
            },
        );
        let bright = ctx.new_pipeline(&layout, &quad_attrs, bright_shader, flat);
        let blur = ctx.new_pipeline(&layout, &quad_attrs, blur_shader, flat);
        let composite = ctx.new_pipeline(&layout, &quad_attrs, composite_shader, flat);

        let corners: [[f32; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let quad = (
            ctx.new_buffer(BufferType::VertexBuffer, BufferUsage::Immutable, BufferSource::slice(&corners)),
            ctx.new_buffer(BufferType::IndexBuffer, BufferUsage::Immutable, BufferSource::slice(&indices)),
        );
        let noise = ctx.new_texture_from_rgba8(64, 64, &noise_texture());
        ctx.texture_set_wrap(noise, TextureWrap::Repeat, TextureWrap::Repeat);

        Ok(Fx {
            terrain,
            water,
            shadow,
            sky,
            clouds,
            bright,
            blur,
            composite,
            quad,
            noise,
            shadow_map: None,
            scene: None,
            bloom: [None, None],
        })
    }

    /// Starts the shadow map pass; draw the casters with `draw_shadow` and end the pass.
    /// Returns the shadow map.
    pub fn begin_shadows(&mut self, ctx: &mut dyn RenderingBackend, size: u32) -> TextureId {
        let pass = Target::ensure(ctx, &mut self.shadow_map, (size, size), true, FilterMode::Nearest);
        ctx.begin_pass(Some(pass), PassAction::clear_color(1.0, 1.0, 1.0, 1.0));
        ctx.apply_pipeline(&self.shadow);
        self.shadow_map.as_ref().unwrap().colour
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_shadow(&self, ctx: &mut dyn RenderingBackend, vertices: BufferId, indices: BufferId, count: i32, atlas: TextureId, mvp: Mat4, opts: [f32; 4]) {
        ctx.apply_bindings_from_slice(&[vertices], indices, &[atlas]);
        ctx.apply_uniforms(UniformsSource::table(&ShadowUniforms { mvp, opts }));
        ctx.draw(0, count, 1);
    }

    pub fn draw_sky(&self, ctx: &mut dyn RenderingBackend, inv_mvp: Mat4, eye: Vec3, zenith: [f32; 3], horizon: [f32; 3], sun: Vec3, day: f32, night: f32) {
        ctx.apply_pipeline(&self.sky);
        ctx.apply_bindings_from_slice(&[self.quad.0], self.quad.1, &[]);
        let four = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        ctx.apply_uniforms(UniformsSource::table(&SkyUniforms {
            inv_mvp,
            eye: [eye.x, eye.y, eye.z, 1.0],
            zenith: four(zenith),
            horizon: four(horizon),
            sun: [sun.x, sun.y, sun.z, day],
            stars: [night, 0.0, 0.0, 0.0],
        }));
        ctx.draw(0, 6, 1);
    }

    pub fn draw_clouds(&self, ctx: &mut dyn RenderingBackend, mvp: Mat4, eye: Vec3, light: [f32; 3], horizon: [f32; 3], time: f32) {
        ctx.apply_pipeline(&self.clouds);
        ctx.apply_bindings_from_slice(&[self.quad.0], self.quad.1, &[self.noise]);
        // The layer follows the player in whole steps of the noise, so it does not slide.
        let snap = |v: f32| (v / 256.0).round() * 256.0;
        ctx.apply_uniforms(UniformsSource::table(&CloudUniforms {
            mvp,
            area: [snap(eye.x), snap(eye.z), CLOUD_HALF, CLOUD_Y],
            light: [light[0], light[1], light[2], 1.0],
            horizon: [horizon[0], horizon[1], horizon[2], 1.0],
            cloud: [time, 0.5, eye.x, eye.z],
            extent: [CLOUD_HALF - 256.0, 0.0, 0.0, 0.0],
        }));
        ctx.draw(0, 6, 1);
    }

    /// The pass to draw the world into when effects go over the finished picture.
    pub fn scene_pass(&mut self, ctx: &mut dyn RenderingBackend, size: (u32, u32)) -> RenderPass {
        Target::ensure(ctx, &mut self.scene, size, true, FilterMode::Nearest)
    }

    /// Bloom, god rays and grading, from the scene pass to the screen. `sun_pos` is the sun
    /// (or moon) in 0..1 screen coordinates and how strong its rays are.
    pub fn composite(&mut self, ctx: &mut dyn RenderingBackend, fx: &Effects, sun_pos: [f32; 3], ray_colour: [f32; 3]) {
        let Some(scene) = &self.scene else { return };
        let (w, h) = scene.size;
        let scene_tex = scene.colour;
        let mut bloom_tex = scene_tex;
        if fx.bloom {
            let small = ((w / 4).max(1), (h / 4).max(1));
            let a = Target::ensure(ctx, &mut self.bloom[0], small, false, FilterMode::Linear);
            let b = Target::ensure(ctx, &mut self.bloom[1], small, false, FilterMode::Linear);
            let (ta, tb) = (self.bloom[0].as_ref().unwrap().colour, self.bloom[1].as_ref().unwrap().colour);
            ctx.begin_pass(Some(a), PassAction::Nothing);
            ctx.apply_pipeline(&self.bright);
            ctx.apply_bindings_from_slice(&[self.quad.0], self.quad.1, &[scene_tex]);
            ctx.apply_uniforms(UniformsSource::table(&[0.8f32, 1.0 / w as f32, 1.0 / h as f32, 0.0]));
            ctx.draw(0, 6, 1);
            ctx.end_render_pass();
            let texel = (1.0 / small.0 as f32, 1.0 / small.1 as f32);
            // Two rounds of horizontal then vertical blur, the second one wider.
            for spread in [1.0f32, 2.0] {
                for (pass, from, dir) in [(b, ta, [texel.0 * spread, 0.0]), (a, tb, [0.0, texel.1 * spread])] {
                    ctx.begin_pass(Some(pass), PassAction::Nothing);
                    ctx.apply_pipeline(&self.blur);
                    ctx.apply_bindings_from_slice(&[self.quad.0], self.quad.1, &[from]);
                    ctx.apply_uniforms(UniformsSource::table(&[dir[0], dir[1], 0.0f32, 0.0]));
                    ctx.draw(0, 6, 1);
                    ctx.end_render_pass();
                }
            }
            bloom_tex = ta;
        }
        let (sw, sh) = macroquad::miniquad::window::screen_size();
        ctx.begin_default_pass(PassAction::Nothing);
        ctx.apply_pipeline(&self.composite);
        ctx.apply_bindings_from_slice(&[self.quad.0], self.quad.1, &[scene_tex, bloom_tex]);
        ctx.apply_uniforms(UniformsSource::table(&CompositeUniforms {
            params: [
                if fx.bloom { 0.55 } else { 0.0 },
                if fx.rays { sun_pos[2] } else { 0.0 },
                fx.grade as i32 as f32,
                sw / sh.max(1.0),
            ],
            sun_pos: [sun_pos[0], sun_pos[1], 0.0, 0.0],
            ray_colour: [ray_colour[0], ray_colour[1], ray_colour[2], 1.0],
        }));
        ctx.draw(0, 6, 1);
        ctx.end_render_pass();
    }
}

/// Where the light sits on screen (0..1 on both axes) and how strong its rays should be:
/// zero when it is behind the camera, fading out as it leaves the screen.
pub fn light_on_screen(mvp: Mat4, eye: Vec3, light: &Light) -> [f32; 3] {
    let clip = mvp * (eye + light.dir * 100.0).extend(1.0);
    if clip.w <= 0.0 || light.strength <= 0.0 {
        return [0.5, 0.5, 0.0];
    }
    let (x, y) = (clip.x / clip.w * 0.5 + 0.5, clip.y / clip.w * 0.5 + 0.5);
    let outside = (x - x.clamp(0.0, 1.0)).abs().max((y - y.clamp(0.0, 1.0)).abs());
    let moon = if light.night { 0.5 } else { 1.0 };
    [x, y, light.strength * moon * (1.0 - smooth(0.0, 0.4, outside))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use macroquad::prelude::vec3;

    /// Writes every shader for an outside checker:
    /// `SHADER_OUT=/some/dir cargo test -- --ignored dump_shaders`.
    #[test]
    #[ignore]
    fn dump_shaders() {
        let Ok(dir) = std::env::var("SHADER_OUT") else { return };
        let all = [
            ("terrain.vert", terrain_vertex()),
            ("terrain.frag", terrain_fragment()),
            ("shadow.vert", shadow_vertex()),
            ("shadow.frag", shadow_fragment()),
            ("quad.vert", QUAD_VERTEX.to_string()),
            ("sky.frag", sky_fragment()),
            ("cloud.vert", CLOUD_VERTEX.to_string()),
            ("cloud.frag", cloud_fragment()),
            ("bright.frag", bright_fragment()),
            ("blur.frag", blur_fragment()),
            ("composite.frag", composite_fragment()),
        ];
        for (name, src) in all {
            std::fs::write(format!("{dir}/{name}"), src).unwrap();
        }
    }

    #[test]
    fn effects_groups() {
        assert!(!Effects::default().shaders() && !Effects::default().post());
        assert!(!Effects { smooth: true, ..Default::default() }.shaders());
        assert!(Effects { clouds: true, ..Default::default() }.shaders());
        assert!(Effects { bloom: true, ..Default::default() }.post());
    }

    #[test]
    fn shadow_map_covers_the_player() {
        let dir = vec3(0.4, 0.8, 0.35).normalize();
        for eye in [vec3(10.0, 60.0, 10.0), vec3(900.5, 120.0, 333.3)] {
            let m = shadow_matrix(eye, dir, 40.0, 1024);
            for p in [eye, eye + vec3(20.0, -20.0, 0.0), eye + dir * 100.0] {
                let s = m.project_point3(p);
                assert!(s.x.abs() < 1.0 && s.y.abs() < 1.0 && s.z.abs() < 1.0, "{p} -> {s}");
            }
            // Towards the light means closer to it: a smaller depth.
            assert!(m.project_point3(eye + dir * 10.0).z < m.project_point3(eye).z);
        }
    }

    #[test]
    fn light_follows_the_sun_and_moon() {
        let noon = light(vec3(0.0, 1.0, 0.0));
        assert!(noon.strength > 0.99 && noon.dir.y > 0.9);
        let night = light(vec3(0.0, -1.0, 0.2).normalize());
        assert!(night.dir.y > 0.9 && night.strength < 0.5);
        assert_eq!(light(vec3(1.0, 0.0, 0.0)).strength, 0.0);
        let (zenith, horizon) = sky_colours([0.55, 0.75, 0.94]);
        assert!(zenith[2] > zenith[0] && horizon[0] > zenith[0]);
    }

    #[test]
    fn noise_tiles() {
        let img = noise_texture();
        assert_eq!(img.len(), 64 * 64 * 4);
        let (lo, hi) = (img.iter().step_by(4).min().unwrap(), img.iter().step_by(4).max().unwrap());
        assert!(hi - lo > 80);
    }
}
