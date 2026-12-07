//! A moving origin for a map too wide for single-precision positions.
//!
//! The map (`tahiti::Dem`) is 209 km across. In map coordinates (x east, z south, metres from
//! the centre of Tahiti) a point on Maiao sits 134 km out, where a 32-bit float steps by 15 mm:
//! a bird a few metres from the camera would shake by several pixels, and Bevy's atmosphere,
//! a sphere under the world's origin, would put that sea 1.4 km up in the air.
//!
//! So what is drawn is not in map coordinates. `render = map - MapOrigin::offset`:
//!
//! - Everything fixed to the map (terrain, trees, grass, rivers) is a child of
//!   [`MapOrigin::root`], whose translation is minus the offset. Their own transforms and
//!   their meshes stay in map coordinates, for good (a tree placed to within 15 mm does not
//!   shake, it stands 15 mm to one side).
//! - Everything that moves (the camera, the bird, what follows them) is a root entity in
//!   render coordinates, small numbers near the origin.
//! - Code that asks the map about a moving thing adds the offset first ([`MapOrigin::map`]).
//! - Shaders that look the map up by world position get the offset as a uniform; textures
//!   and other fine patterns stay in render coordinates, which keeps them sharp.
//!
//! The offset is one of a few anchors, one per island (Tahiti's is zero, so on Tahiti render
//! and map coordinates are the same numbers, as they always were). [`rebase`] switches to the
//! anchor of the nearest island with a margin of 2 km, which puts the switch in the channel
//! between two islands, kilometres from any land. A switch moves every transform by the
//! same whole number of [`STEP`]s in one frame, before anything else runs: nothing on screen
//! moves. `STEP` is a multiple of every period the sea's waves repeat over, so they do not
//! jump either.

use bevy::prelude::*;

/// Anchors are multiples of this many metres: 9 times 1024, a multiple of the FFT sea's four
/// tiles (1024, 256, 48 and 9 m) and of twice its coarsest texel (512 m).
pub const STEP: f32 = 9216.0;

/// An island's anchor: the offset used near it, and discs (centre, radius, in map coordinates)
/// that cover its land.
pub struct Anchor {
    pub offset: Vec2,
    pub discs: Vec<(Vec2, f32)>,
}

impl Anchor {
    /// Metres from `p` (map coordinates) to the island's discs, negative inside one.
    fn margin(&self, p: Vec2) -> f32 {
        self.discs.iter().map(|&(c, r)| c.distance(p) - r).fold(f32::INFINITY, f32::min)
    }
}

#[derive(Resource)]
pub struct MapOrigin {
    /// Map coordinates of the render origin (x, z).
    pub offset: Vec2,
    /// Parent of everything fixed to the map.
    pub root: Entity,
    pub anchors: Vec<Anchor>,
}

impl FromWorld for MapOrigin {
    fn from_world(world: &mut World) -> Self {
        let root = world.spawn((Transform::IDENTITY, Visibility::Inherited, MapRoot)).id();
        Self { offset: Vec2::ZERO, root, anchors: Vec::new() }
    }
}

impl MapOrigin {
    /// The offset as a translation.
    pub fn vec3(&self) -> Vec3 {
        Vec3::new(self.offset.x, 0.0, self.offset.y)
    }

    /// Map coordinates of a render position.
    pub fn map(&self, render: Vec3) -> Vec3 {
        render + self.vec3()
    }

    /// Render position of map coordinates.
    pub fn render(&self, map: Vec3) -> Vec3 {
        map - self.vec3()
    }
}

/// Marks [`MapOrigin::root`].
#[derive(Component)]
pub struct MapRoot;

/// Marks a root entity whose transform is not a place in the world: [`rebase`] leaves it.
#[derive(Component)]
pub struct Unplaced;

/// Sent when the origin moved: every render position is now `0` less than it was (x, z).
#[derive(Message, Clone, Copy)]
pub struct OriginShifted(pub Vec2);

/// Switches the origin to the nearest island's anchor (`ORIGIN=0`: never).
///
/// Runs in `PostUpdate` before the transforms are propagated: this frame's systems have all
/// run in the old coordinates, the frame is drawn in the new ones, and what Bevy keeps of the
/// last frame for motion vectors (transforms and view) is all in the old ones, consistently.
pub fn rebase(
    mut origin: ResMut<MapOrigin>,
    mut roots: Query<(&mut Transform, Has<Camera3d>), (Without<ChildOf>, Without<Unplaced>, Without<MapRoot>)>,
    mut map_root: Query<&mut Transform, With<MapRoot>>,
    mut shifted: MessageWriter<OriginShifted>,
    mut enabled: Local<Option<bool>>,
    mut frames: Local<u32>,
) {
    let enabled = *enabled.get_or_insert_with(|| !std::env::var("ORIGIN").is_ok_and(|v| v == "0"));
    if !enabled || origin.anchors.is_empty() {
        return;
    }
    let Some(camera) = roots.iter().find(|(_, camera)| *camera).map(|(t, _)| t.translation) else {
        return;
    };
    let eye = (camera + origin.vec3()).xz();
    let current = origin
        .anchors
        .iter()
        .find(|a| a.offset == origin.offset)
        .map_or(f32::INFINITY, |a| a.margin(eye));
    let Some((best, margin)) = origin
        .anchors
        .iter()
        .map(|a| (a.offset, a.margin(eye)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
    else {
        return;
    };
    // `ORIGIN_FLIP=n` (a test): every n frames, to and fro between the nearest anchor and the
    // one before, whatever the distances. With a still camera, no frame may differ from the last
    *frames += 1;
    let flip: u32 = std::env::var("ORIGIN_FLIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let best = if flip > 0 {
        if *frames % flip != 0 {
            return;
        }
        let other = origin.anchors.iter().map(|a| a.offset).find(|&o| o != best).unwrap_or(best);
        if origin.offset == best { other } else { best }
    } else if best == origin.offset || margin + 2000.0 > current {
        return;
    } else {
        best
    };
    let delta = best - origin.offset;
    let delta3 = Vec3::new(delta.x, 0.0, delta.y);
    origin.offset = best;
    for (mut transform, _) in &mut roots {
        transform.translation -= delta3;
    }
    for mut transform in &mut map_root {
        transform.translation = -origin.vec3();
    }
    shifted.write(OriginShifted(delta));
    info!("Origin moved to {best} (map coordinates).");
}

/// Keeps the planet under the camera. Bevy's atmosphere is a sphere round its entity's
/// position, and the world here is flat: 134 km from the planet's axis a point at sea level
/// would be 1.4 km up in the air, with a thinner sky and a lower horizon. Under the camera,
/// altitude is height above the sea, wherever the camera and the origin are.
pub fn planet_under_camera(
    cameras: Query<&Transform, With<Camera3d>>,
    mut planets: Query<&mut GlobalTransform, (With<bevy::light::Atmosphere>, Without<Transform>)>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // (the planet has a global transform only: Bevy puts it a radius under the origin)
    for mut planet in &mut planets {
        let mut affine = planet.affine();
        let at = bevy::math::Vec3A::new(camera.translation.x, affine.translation.y, camera.translation.z);
        if affine.translation != at {
            affine.translation = at;
            *planet = GlobalTransform::from(affine);
        }
    }
}
