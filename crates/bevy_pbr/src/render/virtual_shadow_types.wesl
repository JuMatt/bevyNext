//! Virtual shadow maps: what their own passes (`meshlet/virtual_shadow_*.wesl`) share with the materials
//! that read them (`shadows.wesl`). What they are: `meshlet/virtual_shadows.rs`.

/// Levels, the texels of each twice as large as those of the one before it.
const LEVELS: u32 = 9u;
/// Pages along a level's side: the window of it round the camera. (32: a row of them is a word of bits)
const PAGES: u32 = 32u;
/// Texels along a page's side, along a level's, and in a page.
const PAGE: u32 = 128u;
const SIDE: u32 = 4096u;
const PAGE_TEXELS: u32 = 16384u;
/// Metres a texel of the finest level.
const FINEST: f32 = 0.015625;

struct VirtualShadowParams {
    /// From the world to the light's own space: x and y across it, z towards it, in metres.
    light_from_world: mat4x4<f32>,
    /// Where each level's window has its corner there (xy).
    windows: array<vec4<f32>, LEVELS>,
    /// And the number of the page in that corner, counted from a point fixed to the map (xy).
    corners: array<vec4<i32>, LEVELS>,
    /// The light's z to a depth between 0 and 1, the larger the nearer to the light: times x, plus y. z: how far
    /// off what casts shade is looked for, in metres; w: how far behind something a thing must be to be left out
    /// (what stood there when the page was drawn last has swayed since).
    depth: vec4<f32>,
    /// The camera's place.
    eye: vec4<f32>,
    /// x: how wide the texels wanted are a metre from the camera; y: the error casters may be drawn with, in
    /// texels; z: the sun's radius, as its tangent; w: 1 while they are in use.
    detail: vec4<f32>,
    /// Of each level, how many frames a page is kept before it is drawn again (x).
    refresh: array<vec4<u32>, LEVELS>,
    frame: u32,
    /// 1: nothing of what there is holds any longer (the light has turned).
    reset: u32,
    /// Pages there is memory for.
    pool_pages: u32,
    /// How many pages at most are drawn again in a frame for their age.
    budget: u32,
}

/// `table`: for each page of each level's window, wrapped round as the window moves, where it is kept: the
/// number of its place in the pool plus one (0: nowhere), and which page it is (`page_tag`).
struct VirtualShadows {
    params: VirtualShadowParams,
    table: array<vec2<u32>>,
}

fn texel_size(level: u32) -> f32 {
    return FINEST * f32(1u << level);
}

/// The level whose texels are as large as wanted at `range` metres from the camera: between two of them, how
/// far from the one to the other.
fn level_at(range: f32, texel_at_a_metre: f32) -> f32 {
    return clamp(log2(max(range * texel_at_a_metre, 1e-4) / FINEST), 0.0, f32(LEVELS - 1u));
}

/// Which page of all there are `page` is, its number each way wrapped at 65536.
fn page_tag(page: vec2<i32>) -> u32 {
    let p = vec2<u32>(page) & vec2<u32>(0xffffu);
    return p.x | (p.y << 16u);
}

/// Where a page stands in the table.
fn table_slot(level: u32, page: vec2<i32>) -> u32 {
    let p = vec2<u32>(page) & vec2<u32>(PAGES - 1u);
    return (level * PAGES + p.y) * PAGES + p.x;
}

/// What lies furthest from the light in each tile of a page, 8 texels across, then 16, 32... to all of it: what is
/// behind that all over is behind something else. So many numbers a page (`hidden_start`).
const HIDDEN: u32 = 344u;

/// Where the tiles of `8 << step` texels begin among those.
fn hidden_start(step: u32) -> u32 {
    // (256 of the first, 64 of the second, 16, 4 and 1)
    return (1024u - (1024u >> (2u * step))) / 3u;
}

/// Where in its page a texel is kept: by blocks of 4 x 4, which lie together in memory.
fn texel_slot(at: vec2<u32>) -> u32 {
    let block = at >> vec2<u32>(2u);
    let inner = at & vec2<u32>(3u);
    return ((block.y * (PAGE / 4u) + block.x) << 4u) | (inner.y << 2u) | inner.x;
}
