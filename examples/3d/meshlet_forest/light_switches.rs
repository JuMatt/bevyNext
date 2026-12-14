//! Two ways of lighting the island, to be compared while flying: today's, and virtual shadow maps and
//! light from voxels in their place, each on its own.
//!
//! - In the options, under PICTURE: SHADOWS and BOUNCE LIGHT. They are kept with the other options.
//! - Keys, at any time: V the shadows, G the bounce light, T a line that says which are on and how long a
//!   frame takes. (A change shows that line for a few seconds.)
//! - `VSM=1`, `VOXELS=1` (or 0) for a run, whatever the options say; `LIGHT_LINE=1`: the line.

use super::*;
use crate::voxel_light::VoxelLight;
use bevy::pbr::VirtualShadowMaps;

#[derive(Component)]
pub(super) struct LightLine;

/// What the line is told by.
#[derive(Default)]
pub(super) struct Told {
    /// Seconds the line still stands after a change.
    left: f32,
    pinned: Option<bool>,
    /// Frame times of the last half second, and what was made of those before.
    sum: f32,
    frames: u32,
    shown: f32,
    worst: f32,
    worst_shown: f32,
}

/// The switches as a run's variables have them, over the options.
pub(super) fn from_variables(settings: &mut GameSettings) {
    let asked = |name: &str| std::env::var(name).ok().map(|value| value.trim() != "0");
    if let Some(on) = asked("VSM") {
        settings.virtual_shadows = on;
    }
    if let Some(on) = asked("VOXELS") {
        settings.voxel_light = on;
    }
}

/// Hands the options on to the renderer.
pub(super) fn apply(settings: Res<GameSettings>, mut shadows: ResMut<VirtualShadowMaps>, mut voxels: ResMut<VoxelLight>) {
    if shadows.enabled != settings.virtual_shadows {
        shadows.enabled = settings.virtual_shadows;
    }
    if voxels.enabled != settings.voxel_light {
        voxels.enabled = settings.voxel_light;
    }
}

/// The keys, and the line.
pub(super) fn switch(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time<Real>>,
    mut settings: ResMut<GameSettings>,
    mut told: Local<Told>,
    font: Option<Res<interface::UiFont>>,
    nav: Res<interface::MenuNav>,
    mut lines: Query<(Entity, &mut Text), With<LightLine>>,
) {
    let mut pinned = *told.pinned.get_or_insert_with(|| env_or("LIGHT_LINE", 0u8) != 0);
    // (not while a key is being chosen for an action)
    if !nav.waits_for_a_key() {
        if keys.just_pressed(KeyCode::KeyV) {
            settings.virtual_shadows = !settings.virtual_shadows;
            told.left = 5.0;
        }
        if keys.just_pressed(KeyCode::KeyG) {
            settings.voxel_light = !settings.voxel_light;
            told.left = 5.0;
        }
        if keys.just_pressed(KeyCode::KeyT) {
            pinned = !pinned;
            told.left = 0.0;
        }
    }
    told.pinned = Some(pinned);

    let dt = time.delta_secs();
    // (a test cannot press a key: `LIGHT_SWITCH=seconds` goes through the four ways, so long in each)
    let every = env_or("LIGHT_SWITCH", 0.0f32);
    if every > 0.0 {
        let step = (time.elapsed_secs() / every) as u32;
        let wanted = (step & 1 != 0, step & 2 != 0);
        if (settings.virtual_shadows, settings.voxel_light) != wanted {
            (settings.virtual_shadows, settings.voxel_light) = wanted;
            info!("Lighting: virtual shadows {}, voxels {}; {:.1} ms a frame before.", wanted.0, wanted.1, told.shown * 1000.0);
        }
    }
    told.sum += dt;
    told.frames += 1;
    told.worst = told.worst.max(dt);
    if told.sum >= 0.5 {
        told.shown = told.sum / told.frames as f32;
        told.worst_shown = told.worst;
        (told.sum, told.frames, told.worst) = (0.0, 0, 0.0);
    }
    told.left = (told.left - dt).max(0.0);

    let Some(font) = font else { return };
    if !pinned && told.left <= 0.0 {
        for (entity, _) in &lines {
            commands.entity(entity).despawn();
        }
        return;
    }
    let words = format!(
        "SHADOWS  {}      BOUNCE LIGHT  {}      {:.1} MS   {:.0} A SECOND   LONGEST {:.0}",
        if settings.virtual_shadows { "VIRTUAL" } else { "MAPS" },
        if settings.voxel_light { "VOXELS" } else { "BAKED" },
        told.shown * 1000.0,
        1.0 / told.shown.max(0.001),
        told.worst_shown * 1000.0,
    );
    match lines.iter_mut().next() {
        Some((_, mut text)) => {
            if text.0 != words {
                text.0 = words;
            }
        }
        None => {
            commands.spawn((
                LightLine,
                Node { position_type: PositionType::Absolute, right: Val::Px(24.0), top: Val::Px(18.0), ..default() },
                GlobalZIndex(60),
                Text::new(words),
                interface::spaced(&font, 20.0, 0.1),
                TextColor(interface::white(0.9)),
            ));
        }
    }
}
