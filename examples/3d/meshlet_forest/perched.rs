//! A bird standing on a perch: the player's, in place of the flight model once its wings have folded,
//! and the flock's beside her (`docs/trade_wind/tropicbird_perched.py`).
//!
//! The flight model folded is a stack of thin sheets with its neck stretched out: good for the second
//! in which the wings close, not for the minutes she then sits a metre from the eye. This one is whole, and
//! alive by its shape keys: it comes in as the other stands when its wings have just shut and settles
//! from there; it breathes; its head turns, quickly and then still, as a bird's does, to whatever is
//! about, and to where the player looks.

use super::{Bird, Controls, Perch, RiggedBird};
use bevy::{mesh::morph::MorphWeights, prelude::*};

const MODEL: &str = "trade_wind/bird/tropicbird_perched.glb";

/// How high the body's centre is over the perch's top (the bird's own place is its body's centre).
pub const STANDS: f32 = 0.076;

/// The crouch before a takeoff from a perch, first with the neck going out and then the wings opening
/// (`TAKEOFF_CROUCH`).
pub const READY: f32 = 0.2;

#[derive(Component)]
pub struct Perched {
    weights: Option<Entity>,
    /// 1 as the flight model is when its wings have just folded, 0 stood up and settled.
    pub alight: f32,
    /// Where the head is turned and wants to be: left (1) to right (-1), and down (1).
    look: Vec2,
    want: Vec2,
    until: f32,
    seed: u32,
    /// What she is made to look at, the same way; or her own glances.
    pub gaze: Option<Vec2>,
}

impl Perched {
    fn new(seed: u32) -> Self {
        Self { weights: None, alight: 0.0, look: Vec2::ZERO, want: Vec2::ZERO, until: 0.0, seed: seed.wrapping_mul(7919) | 1, gaze: None }
    }

    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// The player's.
#[derive(Component)]
struct Hers;

/// A standing bird, a child of `parent`, hidden until it is wanted.
pub fn spawn(commands: &mut Commands, server: &AssetServer, parent: Entity, seed: u32) -> Entity {
    commands
        .spawn((
            Perched::new(seed),
            WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
            Transform::from_xyz(0.0, -STANDS, 0.0),
            Visibility::Hidden,
            ChildOf(parent),
        ))
        .id()
}

fn add_hers(mut commands: Commands, server: Res<AssetServer>, birds: Query<Entity, Added<Bird>>) {
    for bird in &birds {
        let stood = spawn(&mut commands, &server, bird, 1);
        commands.entity(stood).insert(Hers);
    }
}

/// Which of her two models is seen. On a perch, once the wings are shut, the standing one, upright
/// whatever the flight model's pitch was; before she goes it leans out again, then the wings open.
fn change(
    time: Res<Time>,
    controls: Res<Controls>,
    flight: Res<super::Flight>,
    birds: Query<(&Bird, &Transform), Without<Perched>>,
    mut flying: Query<&mut Visibility, (With<RiggedBird>, Without<Perched>)>,
    mut stood: Query<(&mut Perched, &mut Transform, &mut Visibility), (With<Hers>, Without<RiggedBird>)>,
    cameras: Query<&Transform, (With<Camera3d>, Without<Bird>, Without<Perched>)>,
) {
    let (Ok((bird, b)), Ok((mut perched, mut t, mut visible))) = (birds.single(), stood.single_mut()) else {
        return;
    };
    let dt = time.delta_secs().min(0.05);
    let was = *visible == Visibility::Inherited;
    let on = match bird.perch {
        Perch::Resting { .. } => bird.hold.is_some() && bird.fold > 0.985,
        Perch::TakingOff { t, .. } => was && t < -super::TAKEOFF_CROUCH,
        _ => false,
    } && perched.weights.is_some();
    let wanted = if on { Visibility::Inherited } else { Visibility::Hidden };
    visible.set_if_neq(wanted);
    // (neither of hers while the seaplane flies in her place: it carries her entity)
    let other = if on || super::seaplane::aboard(&flight) { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut flying {
        v.set_if_neq(other);
    }
    if !on {
        perched.alight = 1.0;
        return;
    }
    let leaving = matches!(bird.perch, Perch::TakingOff { .. });
    let (to, rate) = if leaving { (1.0, 16.0) } else { (0.0, 3.2) };
    perched.alight += (to - perched.alight) * (1.0 - (-rate * dt).exp());
    // Upright, facing as she faces
    let heading = b.forward().with_y(0.0).normalize_or(Vec3::NEG_Z);
    let upright = Transform::IDENTITY.looking_to(heading, Vec3::Y).rotation;
    let back = b.rotation.inverse();
    t.rotation = back * upright;
    t.translation = back * (Vec3::NEG_Y * STANDS);
    // Her head goes where the player looks (the right stick, the look button)
    perched.gaze = None;
    if (controls.look.length() > 0.2 || controls.goal)
        && let Ok(eye) = cameras.single()
    {
        let way = eye.forward();
        let side = heading.cross(Vec3::Y);
        let turn = (-way.dot(side)).atan2(way.dot(heading));
        perched.gaze = Some(Vec2::new((turn / 0.84).clamp(-1.0, 1.0), (-way.y * 1.6 - 0.2).clamp(0.0, 1.0)));
    }
}

/// The same for the flock's: where one has come down and shut its wings, the standing model.
fn change_flock(
    time: Res<Time>,
    flock: Query<(&super::journey_life::Rig, &super::journey_life::Creature)>,
    mut stood: Query<(&mut Perched, &mut Visibility), Without<Hers>>,
    mut flying: Query<&mut Visibility, Without<Perched>>,
) {
    let dt = time.delta_secs().min(0.05);
    for (rig, creature) in &flock {
        let (Some(model), Some(standing)) = (rig.model, rig.stood) else { continue };
        let Ok((mut perched, mut visible)) = stood.get_mut(standing) else { continue };
        let on = creature.effort < 0.0 && rig.shut() && perched.weights.is_some();
        visible.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if let Ok(mut v) = flying.get_mut(model) {
            v.set_if_neq(if on { Visibility::Hidden } else { Visibility::Inherited });
        }
        perched.alight = if on { perched.alight * (-3.2 * dt).exp() } else { 1.0 };
    }
}

/// Breathing, glancing about, settling.
fn live(
    time: Res<Time>,
    mut birds: Query<(Entity, &mut Perched, &InheritedVisibility)>,
    children: Query<&Children>,
    mut weights: Query<&mut MorphWeights>,
) {
    let dt = time.delta_secs().min(0.05);
    let now = time.elapsed_secs();
    for (entity, mut p, seen) in &mut birds {
        if p.weights.is_none() {
            p.weights = children.iter_descendants(entity).find(|e| weights.contains(*e));
            continue;
        }
        if !seen.get() {
            continue;
        }
        p.until -= dt;
        if let Some(gaze) = p.gaze {
            p.want = gaze;
            p.until = 1.2;
        } else if p.until <= 0.0 {
            // (a glance one way or the other, now and then down at what is under her; then ahead again)
            let (a, b, c) = (p.random(), p.random(), p.random());
            p.want = if a < 0.3 { Vec2::ZERO } else { Vec2::new((b * 2.0 - 1.0) * 0.95, if a > 0.75 { 0.35 + 0.5 * c } else { 0.1 * c }) };
            p.until = 0.7 + 3.2 * p.random();
        }
        // (quick, then still)
        let to = p.want;
        p.look = p.look.lerp(to, 1.0 - (-13.0 * dt).exp());
        let phase = (p.seed % 628) as f32 * 0.01;
        let breath = 0.5 + 0.5 * (now * 3.1 + phase * 0.0).sin();
        let settled = 1.0 - p.alight;
        let wanted = [p.alight, p.look.x.max(0.0) * settled, (-p.look.x).max(0.0) * settled, p.look.y * settled, breath * 0.7];
        if let Some(mut w) = p.weights.and_then(|e| weights.get_mut(e).ok()) {
            for (w, wanted) in w.weights_mut().iter_mut().zip(wanted) {
                *w = wanted;
            }
        }
    }
}

pub struct PerchedPlugin;

impl Plugin for PerchedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (add_hers, change.after(super::fly).before(super::chase_camera).run_if(in_state(super::Screen::Playing)), live.after(change), change_flock.before(live)));
    }
}
