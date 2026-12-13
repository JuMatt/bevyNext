// How the seabirds fly (`meshlet_forest/seabirds.rs`), for their picture
// (`trade_wind_seabirds.wesl`) and their depth and motion (`trade_wind_seabirds_prepass.wesl`).
//
// Each has a round of its own about the colony, a curve that never quite repeats; it faces along it,
// leans into its turns, and beats its wings as its kind does.

/// Time now, time at the last frame, how far the rounds go, how high what stands there is.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> clock: vec4<f32>;
/// Where the player's bird is, and how near it may come.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> visitor: vec4<f32>;

fn own(number: f32, k: f32) -> f32 {
    return fract(sin(number * 12.9898 + k * 78.233 + 3.7) * 43758.5453);
}

/// Where bird `number` of `kind` is at `time`, from the colony's middle.
fn round_at(number: f32, kind: i32, time: f32) -> vec3<f32> {
    // (white terns fly in pairs, the second where the first was a moment ago, a little aside)
    let second = kind == 0 && fract(number * 0.5) > 0.25;
    let bird = select(number, number - 1.0, second);
    let t = select(time, time - 0.55, second);
    let h = vec4<f32>(own(bird, 1.0), own(bird, 2.0), own(bird, 3.0), own(bird, 4.0));
    // How fast, how wide, how high: over the trees, along the water, at middling height, far up
    let speed = array<f32, 4>(9.5, 10.5, 13.0, 8.5)[kind];
    let wide = mix(array<f32, 4>(14.0, 45.0, 55.0, 26.0)[kind], array<f32, 4>(75.0, 170.0, 190.0, 62.0)[kind], h.x * h.x);
    let low = array<f32, 4>(clock.w + 2.0, 2.2, clock.w + 4.0, 70.0)[kind];
    let high = array<f32, 4>(clock.w + 26.0, 9.0, clock.w + 38.0, 185.0)[kind];
    let way = select(-1.0, 1.0, h.y > 0.5);
    let a = way * speed / wide * t + h.z * 6.2832;
    // The round's own middle: anywhere in reach, and wandering
    let home = (vec2<f32>(own(bird, 5.0), own(bird, 6.0)) - 0.5) * 2.0;
    // (thickest over the middle)
    let out = normalize(home + 1e-3) * max(abs(home.x), abs(home.y)) * max(clock.z - wide * 0.6, 30.0) * select(1.0, 0.7, kind == 0);
    let wander = vec2<f32>(sin(t * 0.021 + h.w * 6.2832), cos(t * 0.017 + h.x * 6.2832)) * 0.18 * clock.z;
    let stretch = 1.0 + 0.34 * sin(a * 2.0 + h.w * 6.2832) + 0.12 * sin(a * 3.0 + h.x * 9.0);
    var p = vec3<f32>(out.x + wander.x + cos(a) * wide * stretch, 0.0, out.y + wander.y + sin(a) * wide * stretch * mix(0.6, 1.0, h.w));
    p.y = mix(low, high, h.z * (0.35 + 0.65 * h.y)) + (high - low) * 0.12 * sin(a * 1.7 + h.x * 6.2832) + 0.25 * sin(t * 1.9 + h.w * 20.0);
    p.y = max(p.y, 1.2);
    if second {
        p += vec3<f32>(0.5, 0.35, -0.4) * (1.0 + 0.5 * sin(t * 1.3));
    }
    // Out of the visitor's way
    let away = p - visitor.xyz;
    let d = length(away);
    let near = saturate(1.0 - d / visitor.w);
    return p + away / max(d, 0.5) * near * near * (3.0 - 2.0 * near) * visitor.w * 0.62;
}

struct Flying {
    position: vec3<f32>,
    normal: vec3<f32>,
}

/// A point of a bird's model (`local`, and how far along a wing it is, `along`, below 0 on the
/// left) where it is at `time`.
fn flying(local: vec3<f32>, normal: vec3<f32>, number: f32, along: f32, kind: i32, shoulder: f32, time: f32) -> Flying {
    let e = 0.12;
    let here = round_at(number, kind, time);
    let ahead = round_at(number, kind, time + e);
    let behind = round_at(number, kind, time - e);
    let velocity = (ahead - behind) / (2.0 * e);
    let pull = (ahead - 2.0 * here + behind) / (e * e);
    let forward = normalize(velocity + vec3<f32>(1e-4, 0.0, 0.0));
    let level = normalize(cross(forward, vec3<f32>(0.0, 1.0, 0.0)));
    // It leans until what it feels is under its feet
    let lean = atan(clamp(dot(pull, level) / 9.8, -2.2, 2.2));
    let up0 = cross(level, forward);
    let right = level * cos(lean) - up0 * sin(lean);
    let up = cross(right, forward);

    // Its wings: beats and glides, by its kind; frigatebirds hardly ever beat
    let h = own(number, 7.0);
    let rate = array<f32, 4>(3.6, 4.1, 2.9, 1.7)[kind] * mix(0.9, 1.1, h);
    let resting = array<f32, 4>(0.25, 0.2, 0.55, 0.93)[kind];
    let burst = sin(time * mix(0.5, 0.9, h) + h * 40.0) * 0.5 + 0.5;
    let climbing = saturate(velocity.y * 0.5);
    let effort = max(smoothstep(resting - 0.12, resting + 0.12, burst), climbing * select(1.0, 0.3, kind == 3));
    let beat = time * rate * 6.2832 + h * 50.0;
    let reach = array<f32, 4>(0.62, 0.6, 0.5, 0.4)[kind] * effort;
    let held = array<f32, 4>(0.1, 0.08, 0.06, 0.2)[kind];
    let arm = held + reach * sin(beat);
    let hand = array<f32, 4>(0.0, 0.0, -0.05, -0.24)[kind] + arm * 0.35 + reach * 0.8 * sin(beat - 0.9);
    var p = local;
    var n = normal;
    if abs(along) > 0.0005 {
        let side = sign(along);
        let out = abs(local.x) - shoulder;
        let wrist = (abs(local.x) - shoulder) / abs(along) * 0.42;
        let on_arm = min(out, wrist);
        let on_hand = max(out - wrist, 0.0);
        let bend = select(arm, hand, out > wrist);
        p.x = side * (shoulder + on_arm * cos(arm) + on_hand * cos(hand));
        p.y = local.y + on_arm * sin(arm) + on_hand * sin(hand);
        n = vec3<f32>(-side * sin(bend) * normal.y, cos(bend) * normal.y, normal.z);
    }
    // (the body rises as the wings press down)
    p.y -= sin(beat) * effort * 0.05 * array<f32, 4>(0.4, 0.45, 0.7, 0.8)[kind];
    var out_: Flying;
    out_.position = here + right * p.x + up * p.y - forward * p.z;
    out_.normal = normalize(right * n.x + up * n.y - forward * n.z);
    return out_;
}
