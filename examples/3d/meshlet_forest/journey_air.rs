//! Rising air: the journey's terrain (design section 4, `docs/trade_wind/journey.md`).
//!
//! Nothing is simulated. The wind is fixed for a chapter; ridge lift is the wind's speed times
//! the slope facing it, read from the elevation model; thermals, the gust front and the valley
//! wind are placed volumes; wave lift holds a bird's height just over the open sea's swell.

use super::tahiti::Dem;
use bevy::prelude::*;

/// A column of rising air: a thermal under a cumulus, the air over a feeding ground, the
/// draught up a wall of waterfalls.
#[derive(Clone, Copy)]
pub struct Thermal {
    /// Map x, z of its foot.
    pub at: Vec2,
    pub radius: f32,
    /// Metres per second at its core.
    pub strength: f32,
    /// Altitudes between which it rises, metres.
    pub bottom: f32,
    pub top: f32,
}

/// The squall's gust front: a band of strong lift moving with the wall of rain behind it.
#[derive(Clone, Copy)]
pub struct GustFront {
    /// A point on the front's line and the unit direction it travels in (map x, z).
    pub at: Vec2,
    pub towards: Vec2,
}

/// The swell: one train of long waves running with the wind over the sea's own (design
/// section 4: "the swell is the sea's dunes"). The water's shader draws it (`bevy_fft`'s
/// `swell.wesl`, fed by `journey::swell_state`) and this works the same sum for
/// what flies over it and floats on it: the two must be changed together.
#[derive(Resource, Clone, Copy)]
pub struct Swell {
    /// The way it runs (unit, map x and z).
    pub to: Vec2,
    /// Half its height from trough to crest, metres, as it is now and as it is going to be.
    pub amplitude: f32,
    pub amplitude_to: f32,
    /// Metres from crest to crest, and metres a second the crests travel. (The design's first
    /// guess was 150 m at 45 km/h: a bird gliding at 70 km/h then met a crest every 20 seconds,
    /// and nothing happened in between. At 75 m and 36 km/h it meets one every 8 seconds at a
    /// glide and every 2 to 4 at surfing speeds.)
    pub length: f32,
    pub speed: f32,
    /// Its phase at the map's origin, and its groups', radians (they run down with time).
    pub phase: f32,
    pub group: f32,
    /// Where it is seen from (map x, z): far from there it is drawn lower.
    pub eye: Vec2,
    /// The waves breaking on the reefs ([`reef_wave`]): their amplitude out on the open water
    /// (metres), their phase (radians, growing: they run in) and their sets' phase.
    pub reef_amplitude: f32,
    pub reef_phase: f32,
    pub reef_sets: f32,
}

/// Metres from crest to crest of the waves breaking on the reefs, and metres a second they run
/// in at (the swell slowed and shortened as the reef shoals under it).
pub const REEF_WAVE_LENGTH: f32 = 42.0;
pub const REEF_WAVE_SPEED: f32 = 7.5;

impl Default for Swell {
    fn default() -> Self {
        Self {
            to: Vec2::new(-0.94, -0.34).normalize(),
            amplitude: 0.0,
            amplitude_to: 1.0,
            length: 75.0,
            speed: 10.0,
            phase: 0.0,
            group: 0.0,
            eye: Vec2::ZERO,
            reef_amplitude: 0.0,
            reef_phase: 0.0,
            reef_sets: 0.0,
        }
    }
}

impl Swell {
    pub fn k(&self) -> f32 {
        std::f32::consts::TAU / self.length
    }
    pub fn reef_k(&self) -> f32 {
        std::f32::consts::TAU / REEF_WAVE_LENGTH
    }
    /// Where `p` (map x, z) is in the wave: 0 (and every whole turn) on a crest. (Its crests bend
    /// along their length, as no sea's are straight.)
    pub fn theta(&self, p: Vec2) -> f32 {
        let (along, across) = (p.dot(self.to), p.dot(Vec2::new(-self.to.y, self.to.x)));
        let a = 0.0083 * across + 0.35 * (0.0031 * along).sin() + 0.7;
        let b = 0.0197 * across - 0.0043 * along + 2.1;
        self.k() * along + self.phase + 0.9 * a.sin() + 0.55 * b.sin()
    }
    /// Its amplitude at `p`: higher and lower in groups, and less of it far from the eye, where it is
    /// the many waves of the wind's sea that are seen.
    fn groups(&self, p: Vec2) -> f32 {
        let (along, across) = (p.dot(self.to), p.dot(Vec2::new(-self.to.y, self.to.x)));
        let t = ((p.distance(self.eye) - 260.0) / 840.0).clamp(0.0, 1.0);
        let fade = 1.0 - 0.8 * t * t * (3.0 - 2.0 * t);
        (0.72 + 0.28 * (0.011 * along + 1.1 * (0.0061 * across).sin() + self.group).sin()) * fade
    }
    /// The swell's height at `p` on the open sea, metres above the still water.
    pub fn height(&self, p: Vec2) -> f32 {
        let theta = self.theta(p);
        self.amplitude * self.groups(p) * (theta.cos() + 0.28 * (2.0 * theta).cos() + 0.08 * (3.0 * theta).cos())
    }
    /// The swell's height where the land may be near: none in the last few metres of depth,
    /// a third in a lagoon (as the water's calm map has the sea's own waves).
    pub fn height_at(&self, dem: Option<&Dem>, p: Vec2) -> f32 {
        let Some(dem) = dem else {
            return self.height(p);
        };
        self.height(p) * calm(dem, p) + reef_wave(self, dem, p)
    }
}

/// The height of the waves breaking on a reef at `p` (map x, z), metres: small waves of the
/// swell rising as the reef shoals in its last couple of hundred metres, steepening at their
/// front, breaking just outside the crest and rolling on over the reef flat as a low bore; in
/// sets. The water's shader draws them (`water_reef_wave` in `bevy_fft`'s `surface.wesl`, the
/// reef read from the calm map, see `tahiti::reef_surf`): change them together.
pub fn reef_wave(swell: &Swell, dem: &Dem, p: Vec2) -> f32 {
    if swell.reef_amplitude <= 0.0 {
        return 0.0;
    }
    let (r, exposure) = super::tahiti::reef_surf(dem, p.x, p.y);
    if exposure <= 0.0 || !(-150.0..=260.0).contains(&r) {
        return 0.0;
    }
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let sets = 0.55 + 0.45 * (0.0017 * p.x - 0.0013 * p.y + swell.reef_sets).sin();
    let rise = 1.0 - smooth(20.0, 240.0, r);
    let broken = 1.0 - smooth(-6.0, 14.0, r);
    let amplitude = swell.reef_amplitude * exposure * sets * (0.3 + 0.7 * rise)
        * (1.0 + (0.2 * (r.min(0.0) / 70.0).exp() - 1.0) * broken);
    let theta = swell.reef_k() * r + swell.reef_phase + 0.9 * (0.0105 * p.x + 0.4).sin() + 0.7 * (0.0153 * p.y - 1.3).sin();
    let lean = theta - 0.75 * rise * (1.0 - theta.cos());
    amplitude * (lean.cos() + 0.3 * (2.0 * lean).cos()) / 1.3
}

/// How much of the open sea's waves the water at `p` keeps (see `tahiti::calm_texture`).
pub fn calm(dem: &Dem, p: Vec2) -> f32 {
    if dem.model(p.x, p.y) > 0.5 {
        return 0.0;
    }
    let shore = dem.coast_distance(p.x, p.y);
    if shore > 4000.0 {
        return 1.0;
    }
    let shallow = ((dem.sea_depth(p.x, p.y) - 0.3) / 6.0).clamp(0.0, 1.0);
    let shallow = shallow * shallow * (3.0 - 2.0 * shallow);
    shallow * if dem.reef_offset(p.x, p.y) < 0.0 { 0.35 } else { 1.0 }
}

/// The air of the chapter under way.
#[derive(Clone, Default)]
pub struct AirEnv {
    /// Where the wind blows to (unit, map x and z) and how hard, metres per second.
    pub wind_to: Vec2,
    pub wind_speed: f32,
    /// How much of the wind carries the bird along (0 in fair weather: the flight model's
    /// speeds are over the ground; 1 in the squall, which shoves her off her line).
    pub drift: f32,
    pub thermals: Vec<Thermal>,
    /// Swell to ride low over the open sea.
    pub waves: bool,
    pub gust: Option<GustFront>,
    /// 0 to 1: adds 30 % to sink at 1.
    pub rain: f32,
    /// Gusts that shove the bird about, metres per second.
    pub gusts: f32,
}

/// The wind of a chapter (design section 4: "one wind, and it blows along the route"): to
/// where the chapter is going, at `speed` metres per second.
pub fn toward(to: Vec2, speed: f32) -> AirEnv {
    AirEnv { wind_to: to.normalize_or(Vec2::X), wind_speed: speed, waves: true, ..default() }
}

/// The trade wind: from the east-south-east at `speed` metres per second.
pub fn trade(speed: f32) -> AirEnv {
    AirEnv { wind_to: Vec2::new(-0.94, -0.34), wind_speed: speed, waves: true, ..default() }
}

/// What the air does at `p` (map coordinates): how fast it rises, and whether a bird in it is
/// in lift worth circling in.
pub fn lift_at(dem: Option<&Dem>, env: &AirEnv, p: Vec3) -> f32 {
    let mut lift = 0.0f32;
    for t in &env.thermals {
        if p.y < t.bottom || p.y > t.top {
            continue;
        }
        let d = (p.xz() - t.at).length() / t.radius;
        if d < 1.0 {
            // (strongest at the core, easing out at its top)
            let cap = ((t.top - p.y) / 120.0).clamp(0.0, 1.0);
            lift = lift.max(t.strength * (1.0 - d * d) * cap);
        }
    }
    if let Some(g) = env.gust {
        // Ahead of the wall: a kilometre of air thrown upwards; behind it, sink
        let ahead = (p.xz() - g.at).dot(g.towards);
        if (0.0..1200.0).contains(&ahead) {
            let band = (1.0 - ((ahead - 500.0) / 700.0).powi(2)).max(0.0);
            lift = lift.max(6.5 * band);
        } else if (-6000.0..0.0).contains(&ahead) {
            lift -= 1.2;
        }
    }
    let Some(dem) = dem else {
        return lift;
    };
    let ground = dem.ground(p.x, p.z);
    if ground <= 0.0 {
        // (nothing for nothing over the sea: the first build held the bird's height there,
        // and the sea asked nothing of the player. Its energy is in the swell now: `game::surf`)
        return lift;
    }
    // Ridge lift: the wind climbing the slope it meets, sinking down the lee
    let reach = 150.0;
    let slope = Vec2::new(
        dem.model(p.x + reach, p.z) - dem.model(p.x - reach, p.z),
        dem.model(p.x, p.z + reach) - dem.model(p.x, p.z - reach),
    ) / (2.0 * reach);
    let climb = env.wind_speed * slope.dot(env.wind_to);
    let above = (p.y - ground).max(0.0);
    // (strongest some tens of metres over the slope, gone a few hundred above it)
    let layer = (above / 25.0).min(1.0) * (-above / 260.0).exp();
    lift + climb.clamp(-1.8, 4.0) * layer
}

/// The wind's push on the bird at `p`, map axes, metres per second: its steady drift in a
/// squall and its gusts, which come and go by the second.
pub fn push_at(env: &AirEnv, p: Vec3, time: f32) -> Vec3 {
    let steady = env.wind_to * env.wind_speed * env.drift;
    let gust = if env.gusts > 0.0 {
        let a = (time * 0.7 + p.x * 0.004).sin() * (time * 1.9).cos();
        let b = (time * 1.1 + p.z * 0.003).cos() * (time * 0.43).sin();
        Vec2::new(a, b) * env.gusts
    } else {
        Vec2::ZERO
    };
    Vec3::new(steady.x + gust.x, 0.0, steady.y + gust.y)
}

/// The strongest marked lift within `reach` of `p`: where the flock goes to circle.
pub fn marked_lift(env: &AirEnv, p: Vec3, reach: f32) -> Option<Thermal> {
    env.thermals
        .iter()
        .filter(|t| (t.at - p.xz()).length() < reach + t.radius && t.strength >= 1.5)
        .max_by(|a, b| a.strength.total_cmp(&b.strength))
        .copied()
}
