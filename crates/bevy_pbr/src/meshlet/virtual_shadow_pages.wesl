//! Virtual shadow maps: which pages the picture needs, and where they are kept (`virtual_shadows.rs`).

import package::render::virtual_shadow_types::{
    LEVELS, PAGES, PAGE, PAGE_TEXELS, HIDDEN, VirtualShadows, texel_size, level_at, page_tag, table_slot, hidden_start,
};
import bevy_render::view::View;

/// A place in the pool: whose it is (its slot in the table plus one, 0 nobody's; its tag), and the frames
/// it was last needed and last drawn in.
struct Place {
    slot: u32,
    tag: u32,
    used: u32,
    drawn: u32,
}

@group(0) @binding(0) var<storage, read_write> shadows: VirtualShadows;
/// Bits, a word for each row of each level's window: pages needed, then (`DRAW`) pages to be drawn.
@group(0) @binding(1) var<storage, read_write> masks: array<atomic<u32>>;
@group(0) @binding(2) var<storage, read_write> places: array<Place>;
/// Places that are free, places not needed now, places to be cleared: a third of it each.
@group(0) @binding(3) var<storage, read_write> lists: array<u32>;
@group(0) @binding(4) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> pool: array<atomic<u32>>;
@group(0) @binding(6) var depth: texture_depth_2d;
@group(0) @binding(7) var<uniform> view: View;
@group(0) @binding(8) var<storage, read_write> hidden: array<f32>;

const ROWS: u32 = LEVELS * PAGES;
const DRAW: u32 = ROWS;
const FREE: u32 = 0u;
const OLDER: u32 = 1u;
const TAKEN: u32 = 2u;
const CLEARED: u32 = 3u;
const AGAIN: u32 = 10u;
const FAILED: u32 = 11u;
const NEEDED: u32 = 12u;
/// Frames a page is kept after it was last needed.
const KEPT: u32 = 240u;

/// A new frame: nothing asked for yet.
@compute
@workgroup_size(64)
fn begin(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < 2u * ROWS { atomicStore(&masks[id.x], 0u); }
    if id.x < arrayLength(&counts) { atomicStore(&counts[id.x], 0u); }
}

fn need(level: u32, page: vec2<u32>) {
    let word = level * PAGES + page.y;
    let bit = 1u << page.x;
    // (looked at first: most pixels need what their neighbours do)
    if (atomicLoad(&masks[word]) & bit) == 0u { atomicOr(&masks[word], bit); }
}

/// The page of `first` or of the first coarser level whose window has `at` (in the light's space).
fn need_at(first: u32, at: vec2<f32>) {
    for (var level = first; level < LEVELS; level++) {
        let p = (at - shadows.params.windows[level].xy) / (texel_size(level) * f32(PAGE));
        if any(p < vec2<f32>(0.0)) || any(p >= vec2<f32>(f32(PAGES))) { continue; }
        let page = vec2<u32>(p);
        need(level, page);
        // (what its shade's soft edge reaches over into)
        let inside = fract(p);
        let margin = 0.07;
        let side = vec2<i32>(step(vec2<f32>(1.0 - margin), inside)) - vec2<i32>(step(inside, vec2<f32>(margin)));
        let beside = vec2<i32>(page) + side;
        let last = i32(PAGES) - 1;
        if side.x != 0 && beside.x >= 0 && beside.x <= last { need(level, vec2<u32>(u32(beside.x), page.y)); }
        if side.y != 0 && beside.y >= 0 && beside.y <= last { need(level, vec2<u32>(page.x, u32(beside.y))); }
        return;
    }
}

/// What each pixel of the picture needs: every other one, the rest the frame after.
@compute
@workgroup_size(8, 8)
fn mark(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = vec2<u32>(view.viewport.zw);
    let pixel = vec2<u32>(id.x * 2u + ((id.y + shadows.params.frame) & 1u), id.y);
    if any(pixel >= size) { return; }
    let d = textureLoad(depth, pixel, 0);
    if d <= 0.0 { return; }
    let uv = (vec2<f32>(pixel) + 0.5) / view.viewport.zw;
    let p = view.world_from_clip * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let world = p.xyz / p.w;
    let level = level_at(distance(world, shadows.params.eye.xyz), shadows.params.detail.x);
    let at = (shadows.params.light_from_world * vec4<f32>(world, 1.0)).xy;
    need_at(u32(level), at);
    // (from half way to the next on, some of the pixels are shaded by that one: `fetch_virtual_shadow`)
    if fract(level) > 0.5 { need_at(u32(level) + 1u, at); }
}

fn let_go(place: u32) {
    shadows.table[places[place].slot - 1u] = vec2<u32>(0u);
    places[place].slot = 0u;
}

/// What the pool holds: which of it is needed, which may be taken for something else.
@compute
@workgroup_size(64)
fn release(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = id.x;
    if n >= shadows.params.pool_pages { return; }
    let place = places[n];
    if place.slot != 0u {
        let level = (place.slot - 1u) / (PAGES * PAGES);
        // (how many pages from the window's corner, whatever the number wraps at)
        let corner = vec2<u32>(shadows.params.corners[level].xy);
        let apart = (vec2<u32>(place.tag & 0xffffu, place.tag >> 16u) - corner) & vec2<u32>(0xffffu);
        if shadows.params.reset != 0u || any(apart >= vec2<u32>(PAGES)) {
            let_go(n);
        } else if (atomicLoad(&masks[level * PAGES + apart.y]) & (1u << apart.x)) != 0u {
            places[n].used = shadows.params.frame;
            return;
        } else if shadows.params.frame - place.used > KEPT {
            let_go(n);
        } else {
            lists[shadows.params.pool_pages + atomicAdd(&counts[OLDER], 1u)] = n;
            return;
        }
    }
    lists[atomicAdd(&counts[FREE], 1u)] = n;
}

/// A place for each page that is needed and has none, and which pages are to be drawn: those, and what has
/// come of age.
@compute
@workgroup_size(32)
fn place_pages(@builtin(global_invocation_id) id: vec3<u32>) {
    let word = id.x;
    if word >= ROWS { return; }
    let level = word / PAGES;
    let y = word % PAGES;
    let total = shadows.params.pool_pages;
    let frame = shadows.params.frame;
    var bits = atomicLoad(&masks[word]);
    atomicAdd(&counts[NEEDED], countOneBits(bits));
    var draw = 0u;
    while bits != 0u {
        let x = firstTrailingBit(bits);
        bits &= bits - 1u;
        let page = shadows.params.corners[level].xy + vec2<i32>(i32(x), i32(y));
        let slot = table_slot(level, page);
        var n = shadows.table[slot].x;
        var due = false;
        if n == 0u {
            let i = atomicAdd(&counts[TAKEN], 1u);
            let free = atomicLoad(&counts[FREE]);
            if i < free {
                n = lists[i];
            } else if i - free < atomicLoad(&counts[OLDER]) {
                n = lists[total + i - free];
                let_go(n);
            } else {
                // (no room: a coarser level stands in)
                atomicAdd(&counts[FAILED], 1u);
                continue;
            }
            places[n] = Place(slot + 1u, page_tag(page), frame, frame);
            // (nothing in it yet for anything to be behind)
            for (var i = 0u; i < HIDDEN; i++) { hidden[n * HIDDEN + i] = 0.0; }
            n += 1u;
            shadows.table[slot] = vec2<u32>(n, page_tag(page));
            due = true;
        } else {
            // A near level all at once, another each frame: what lies across its pages is then drawn once
            // for all of them. Of a far one each page in its own turn, so that as many come up every frame
            let every = shadows.params.refresh[level].x;
            if every <= 16u {
                due = (frame + level) % every == 0u;
            } else {
                due = (frame + slot * 7u + (slot / 32u) * 13u) % every == 0u
                    && atomicAdd(&counts[AGAIN], 1u) < shadows.params.budget;
            }
        }
        if due {
            places[n - 1u].drawn = frame;
            draw |= 1u << x;
            lists[2u * total + atomicAdd(&counts[CLEARED], 1u)] = n - 1u;
        }
    }
    atomicStore(&masks[DRAW + word], draw);
}

/// Empties the pages that are drawn: 64 workgroups each.
@compute
@workgroup_size(256)
fn clear_pages(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) index: u32) {
    let place = lists[2u * shadows.params.pool_pages + group.y];
    atomicStore(&pool[place * PAGE_TEXELS + group.x * 256u + index], 0u);
}

var<workgroup> furthest: array<f32, 256>;

/// What lies furthest from the light in each part of a page just drawn, for the next time it is: what is
/// behind that need not be drawn (`virtual_shadow_cull.wesl`). A workgroup a page, a tile of 8 x 8 a thread.
@compute
@workgroup_size(256)
fn sum_up(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) index: u32) {
    let place = lists[2u * shadows.params.pool_pages + group.x];
    let tile = vec2<u32>(index & 15u, index >> 4u);
    // (four blocks of 16 texels, each together in memory: `texel_slot`)
    var least = 2.0;
    for (var b = 0u; b < 4u; b++) {
        let block = tile * 2u + vec2<u32>(b & 1u, b >> 1u);
        let start = place * PAGE_TEXELS + ((block.y * (PAGE / 4u) + block.x) << 4u);
        // (every fourth, one in each row and column)
        for (var i = 0u; i < 4u; i++) {
            least = min(least, bitcast<f32>(atomicLoad(&pool[start + i * 4u + ((i * 2u + (i >> 1u)) & 3u)])));
        }
    }
    furthest[index] = least;
    hidden[place * HIDDEN + index] = least;
    atomicAdd(&counts[15], 1u);
    if least > 0.0 { atomicAdd(&counts[13], 1u); }
    for (var step = 1u; step < 5u; step++) {
        workgroupBarrier();
        let side = 16u >> step;
        if tile.x < side && tile.y < side {
            // (written over in place: a tile's four were at twice its place in a square twice as wide, and
            // none of them is read by another thread after it)
            let wide = side * 2u;
            let a = tile.y * 2u * wide + tile.x * 2u;
            let least = min(min(furthest[a], furthest[a + 1u]), min(furthest[a + wide], furthest[a + wide + 1u]));
            hidden[place * HIDDEN + hidden_start(step) + tile.y * side + tile.x] = least;
            kept = least;
            if step == 2u && least > 0.0 { atomicAdd(&counts[14], 1u); }
        }
        workgroupBarrier();
        if tile.x < side && tile.y < side { furthest[tile.y * side + tile.x] = kept; }
    }
}

var<private> kept: f32;
