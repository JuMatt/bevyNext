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
//! The offset is the point of a grid of [`STEP`]s nearest the camera, with a margin, so that
//! nothing near the eye is more than some 8 km from the origin, where a float steps by half a
//! millimetre. (It was one anchor an island, and Tahiti is 60 km long: on its coasts the bird,
//! a metre from the camera, was drawn to the nearest 2 mm, three pixels. Its wings' edges were
//! torn and what it handed the temporal scaler as its motion was noise.) A switch moves every
//! transform by the same whole number of steps in one frame, before anything else runs: nothing
//! on screen moves. `STEP` is a multiple of every period the sea's waves repeat over, so they do
//! not jump either, and patterns on the land are laid in map coordinates, or repeat in a whole
//! part of it.

use bevy::prelude::*;

/// Anchors are multiples of this many metres: 9 times 1024, a multiple of the FFT sea's four
/// tiles (1024, 256, 48 and 9 m) and of twice its coarsest texel (512 m).
pub const STEP: f32 = 9216.0;

/// How far the camera goes from the origin, along either axis, before the origin follows it: a
/// little more than half a step, so that a bird flying along the middle does not move it twice.
const REACH: f32 = STEP * 0.65;

#[derive(Resource)]
pub struct MapOrigin {
    /// Map coordinates of the render origin (x, z).
    pub offset: Vec2,
    /// Parent of everything fixed to the map.
    pub root: Entity,
    /// Whether there is a map to be anywhere on.
    pub ready: bool,
}

impl FromWorld for MapOrigin {
    fn from_world(world: &mut World) -> Self {
        let root = world.spawn((Transform::IDENTITY, Visibility::Inherited, MapRoot)).id();
        Self { offset: Vec2::ZERO, root, ready: false }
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

/// Moves the origin after the camera (`ORIGIN=0`: never).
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
    if !enabled || !origin.ready {
        return;
    }
    let Some(camera) = roots.iter().find(|(_, camera)| *camera).map(|(t, _)| t.translation) else {
        return;
    };
    let eye = (camera + origin.vec3()).xz();
    // `ORIGIN_BESIDE=x,z` (a test): that many steps beside the nearest point. The same view from
    // two origins may not differ. `ORIGIN_FLIP=n`: every n frames, to and fro between the two.
    let beside = beside();
    let nearest = (eye / STEP).round() * STEP;
    *frames += 1;
    let flip: u32 = crate::env_or("ORIGIN_FLIP", 0);
    let best = if flip > 0 {
        if *frames % flip != 0 {
            return;
        }
        let other = nearest + if beside == Vec2::ZERO { Vec2::X * STEP } else { beside };
        if origin.offset == nearest { other } else { nearest }
    } else if (eye + beside - origin.offset).abs().max_element() < REACH {
        return;
    } else {
        nearest + beside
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

/// The shadow maps kept from frame to frame come along: each holds the place it was drawn for. (In the old
/// coordinates those that are drawn every few frames were nowhere near for the frames in between, and the
/// crowns round the camera stood in the sun for one; the far ones were all drawn again at once)
pub fn shift_cascades(mut shifted: MessageReader<OriginShifted>, mut lights: Query<&mut bevy::light::Cascades>) {
    for OriginShifted(delta) in shifted.read() {
        let delta = Vec3::new(delta.x, 0.0, delta.y);
        for cascade in lights.iter_mut().flat_map(|cascades| cascades.into_inner().cascades.values_mut().flatten()) {
            cascade.world_from_cascade.w_axis -= delta.extend(0.0);
            cascade.clip_from_world *= Mat4::from_translation(delta);
        }
    }
}

fn beside() -> Vec2 {
    static STEPS: std::sync::OnceLock<Vec2> = std::sync::OnceLock::new();
    *STEPS.get_or_init(|| {
        let text = std::env::var("ORIGIN_BESIDE").unwrap_or_default();
        let mut parts = text.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
        Vec2::new(parts.next().unwrap_or(0.0), parts.next().unwrap_or(0.0)) * STEP
    })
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
