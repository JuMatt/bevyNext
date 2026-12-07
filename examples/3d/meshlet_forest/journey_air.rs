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
        // Wave lift: a few metres over the swell of the open sea, height held for nothing
        if env.waves && dem.coast_distance(p.x, p.z) > 400.0 {
            let above = p.y;
            if (2.0..17.0).contains(&above) {
                let band = ((above - 2.0) / 2.0).min(1.0) * ((17.0 - above) / 5.0).min(1.0);
                lift = lift.max(1.45 * (1.0 + 0.3 * env.rain) * band);
            }
        }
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
