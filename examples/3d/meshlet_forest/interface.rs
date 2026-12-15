//! The interface (design section 16): the type, the title and the other menus, the pause's arc
//! of the day, the options and their file, the bindings and their screen, and what may be
//! drawn over a flight when asked for (the stamina arc, captions and their ticks), and the
//! photo mode. A child of `game.rs`, whose `Screen`, `Controls` and `GameSettings` it works on.

use super::*;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::text::{FontSize, FontWeight, LetterSpacing};
use bevy::ui::{UiTransform, widget::TextShadow};

// ---------------------------------------------------------------------------------------------
// Type: one light sans-serif, capitals, wide spacing, white with a soft shadow.

/// The interface's one font (Mona Sans, a variable font, drawn at its light weight).
#[derive(Resource, Clone)]
pub(super) struct UiFont(pub Handle<Font>);

/// Letter spacing, as a share of the size.
const TRACK: f32 = 0.2;
/// Sizes for a screen 1440 high (the design's limit is 4 % of it: 57).
const SIZE_TITLE: f32 = 56.0;
const SIZE_HEAD: f32 = 34.0;
const SIZE_ITEM: f32 = 30.0;
const SIZE_ROW: f32 = 24.0;
const SIZE_SMALL: f32 = 20.0;
/// What is not chosen, and what cannot be.
const DIM: f32 = 0.55;
const OFF: f32 = 0.22;

pub(super) fn white(alpha: f32) -> Color {
    Color::srgba(1.0, 1.0, 1.0, alpha)
}

/// The type at a size, with spacing `track` times the size.
pub(super) fn spaced(font: &UiFont, size: f32, track: f32) -> (TextFont, LetterSpacing, TextShadow) {
    (
        TextFont { font: font.0.clone().into(), font_size: FontSize::Px(size), weight: FontWeight::LIGHT, ..default() },
        LetterSpacing::Px(size * track),
        TextShadow { offset: Vec2::splat((size * 0.045).max(1.5)), color: Color::srgba(0.0, 0.02, 0.05, 0.5) },
    )
}

/// A line that fades: its shadow goes with it (a shadow is drawn whatever the text's alpha).
pub(super) fn fade(colour: &mut TextColor, shadow: &mut TextShadow, alpha: f32) {
    let to = white(alpha);
    if colour.0 != to {
        colour.0 = to;
        shadow.color = Color::srgba(0.0, 0.02, 0.05, 0.5 * alpha);
    }
}

pub(super) fn thin(font: &UiFont, size: f32) -> (TextFont, LetterSpacing, TextShadow) {
    spaced(font, size, TRACK)
}

/// A line of it. (The spacing follows every letter, the last too: a margin before the first
/// keeps a centred line centred.)
fn words(font: &UiFont, text: impl Into<String>, size: f32, alpha: f32) -> impl Bundle {
    (Text::new(text), thin(font, size), TextColor(white(alpha)), Node { margin: UiRect::left(Val::Px(size * TRACK)), ..default() })
}

// ---------------------------------------------------------------------------------------------
// Bindings.

/// A gamepad's buttons, as the bindings name them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Pad {
    A,
    B,
    X,
    Y,
    L1,
    R1,
    L2,
    R2,
    Up,
    Down,
    Left,
    Right,
    Menu,
}

pub(super) const PADS: [Pad; 13] = [Pad::A, Pad::B, Pad::X, Pad::Y, Pad::L1, Pad::R1, Pad::L2, Pad::R2, Pad::Up, Pad::Down, Pad::Left, Pad::Right, Pad::Menu];

impl Pad {
    fn code(self) -> &'static str {
        ["a", "b", "x", "y", "l1", "r1", "l2", "r2", "up", "down", "left", "right", "menu"][self as usize]
    }

    /// As printed on the pad: a DualSense's shapes, or the letters of the design's table.
    pub(super) fn name(self, playstation: bool) -> &'static str {
        if playstation {
            ["CROSS", "CIRCLE", "SQUARE", "TRIANGLE", "L1", "R1", "L2", "R2", "D-PAD UP", "D-PAD DOWN", "D-PAD LEFT", "D-PAD RIGHT", "OPTIONS"][self as usize]
        } else {
            ["A", "B", "X", "Y", "LB", "RB", "LEFT TRIGGER", "RIGHT TRIGGER", "D-PAD UP", "D-PAD DOWN", "D-PAD LEFT", "D-PAD RIGHT", "MENU"][self as usize]
        }
    }
}

/// The actions that can be bound (the design's controls table, less the two sticks).
pub(super) const FLAP: usize = 0;
pub(super) const DIVE: usize = 1;
pub(super) const BRAKE: usize = 2;
pub(super) const CALL: usize = 3;
pub(super) const PERCH: usize = 4;
pub(super) const ASK: usize = 5;
pub(super) const PHOTO: usize = 6;
pub(super) const PAUSE: usize = 7;
pub(super) const CAMERA: usize = 8;
const ACTIONS: [(&str, &str); 9] = [
    ("flap", "FLAP, HOLD TO CLIMB"),
    ("dive", "TUCK AND DIVE"),
    ("brake", "FLARE AND BRAKE"),
    ("call", "CALL, HOLD FOR A LONG CALL"),
    ("perch", "PERCH"),
    ("ask", "ASK THE WIND, HOLD"),
    ("photo", "PHOTO MODE"),
    ("pause", "PAUSE"),
    ("camera", "CAMERA NEAR OR FAR, FREE FLIGHT"),
];
const LAYOUTS: [&str; 4] = ["STANDARD", "ONE HAND, RIGHT", "ONE HAND, LEFT", "YOUR OWN"];

/// The keys that can be bound, and their names. (The arrows and W, A, S, D bank and pitch.)
pub(super) const KEYS: [(KeyCode, &str); 50] = [
    (KeyCode::Space, "SPACE"),
    (KeyCode::ShiftLeft, "SHIFT"),
    (KeyCode::ControlLeft, "CTRL"),
    (KeyCode::AltLeft, "ALT"),
    (KeyCode::Tab, "TAB"),
    (KeyCode::Enter, "ENTER"),
    (KeyCode::Backspace, "BACKSPACE"),
    (KeyCode::Escape, "ESC"),
    (KeyCode::KeyB, "B"),
    (KeyCode::KeyC, "C"),
    (KeyCode::KeyE, "E"),
    (KeyCode::KeyF, "F"),
    (KeyCode::KeyG, "G"),
    (KeyCode::KeyH, "H"),
    (KeyCode::KeyI, "I"),
    (KeyCode::KeyJ, "J"),
    (KeyCode::KeyK, "K"),
    (KeyCode::KeyL, "L"),
    (KeyCode::KeyM, "M"),
    (KeyCode::KeyN, "N"),
    (KeyCode::KeyO, "O"),
    (KeyCode::KeyP, "P"),
    (KeyCode::KeyQ, "Q"),
    (KeyCode::KeyR, "R"),
    (KeyCode::KeyT, "T"),
    (KeyCode::KeyU, "U"),
    (KeyCode::KeyV, "V"),
    (KeyCode::KeyX, "X"),
    (KeyCode::KeyY, "Y"),
    (KeyCode::KeyZ, "Z"),
    (KeyCode::Digit0, "0"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
    (KeyCode::Comma, "COMMA"),
    (KeyCode::Period, "FULL STOP"),
    (KeyCode::Slash, "SLASH"),
    (KeyCode::Semicolon, "SEMICOLON"),
    (KeyCode::Quote, "QUOTE"),
    (KeyCode::BracketLeft, "LEFT BRACKET"),
    (KeyCode::BracketRight, "RIGHT BRACKET"),
    (KeyCode::Minus, "MINUS"),
    (KeyCode::Equal, "EQUALS"),
    (KeyCode::Backquote, "BACKQUOTE"),
];

fn key_name(key: KeyCode) -> &'static str {
    KEYS.iter().find(|k| k.0 == key).map_or("?", |k| k.1)
}

/// Either Shift for Shift, either Ctrl for Ctrl, either Alt for Alt.
fn same_key(key: KeyCode) -> KeyCode {
    match key {
        KeyCode::ShiftRight => KeyCode::ShiftLeft,
        KeyCode::ControlRight => KeyCode::ControlLeft,
        KeyCode::AltRight => KeyCode::AltLeft,
        k => k,
    }
}

pub(super) fn key_down(keys: &ButtonInput<KeyCode>, key: KeyCode) -> bool {
    match key {
        KeyCode::ShiftLeft => keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        KeyCode::ControlLeft => keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        KeyCode::AltLeft => keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        k => keys.pressed(k),
    }
}

/// What each action is on: one button of the pad (and for the standard layout's flap and
/// brake a second, the bumpers), one key. `read_controls` reads it.
#[derive(Resource, Clone, PartialEq)]
pub(super) struct Bindings {
    pub pad: [Pad; 9],
    pub pad_also: [Option<Pad>; 9],
    pub key: [KeyCode; 9],
    /// Bank and pitch on the right stick, the look on the left.
    pub swap_sticks: bool,
    /// Which of [`LAYOUTS`] this is.
    pub layout: u8,
}

impl Bindings {
    /// The design's table (0), or a layout for one hand: the right (1: everything on the right
    /// stick, the right shoulder and the face buttons; keys round the arrows) or the left (2:
    /// the left stick, the left shoulder and the D-pad; the keys round W, A, S, D).
    pub(super) fn layout(layout: u8) -> Self {
        use KeyCode::*;
        let standard = [Space, ShiftLeft, ControlLeft, KeyE, KeyF, KeyQ, KeyP, Escape, KeyC];
        match layout {
            1 => Self {
                pad: [Pad::R2, Pad::R1, Pad::B, Pad::A, Pad::X, Pad::Y, Pad::Up, Pad::Menu, Pad::Down],
                pad_also: [None; 9],
                key: [ShiftLeft, Slash, Period, Enter, Quote, Comma, KeyP, Escape, KeyC],
                swap_sticks: true,
                layout: 1,
            },
            2 => Self {
                pad: [Pad::L2, Pad::L1, Pad::Right, Pad::Down, Pad::Left, Pad::Up, Pad::Y, Pad::Menu, Pad::X],
                pad_also: [None; 9],
                key: standard,
                swap_sticks: false,
                layout: 2,
            },
            _ => Self {
                pad: [Pad::R2, Pad::L2, Pad::B, Pad::A, Pad::X, Pad::Y, Pad::Up, Pad::Menu, Pad::Down],
                pad_also: [Some(Pad::R1), None, Some(Pad::L1), None, None, None, None, None, None],
                key: standard,
                swap_sticks: false,
                layout: 0,
            },
        }
    }

    /// The action is put on this button; what was on it takes the action's old one.
    fn bind_pad(&mut self, action: usize, button: Pad) {
        let old = self.pad[action];
        for other in 0..ACTIONS.len() {
            if other != action && self.pad[other] == button {
                self.pad[other] = old;
            }
            if self.pad_also[other] == Some(button) || other == action {
                self.pad_also[other] = None;
            }
        }
        self.pad[action] = button;
        self.layout = 3;
    }

    fn bind_key(&mut self, action: usize, key: KeyCode) {
        let old = self.key[action];
        for other in 0..ACTIONS.len() {
            if other != action && self.key[other] == key {
                self.key[other] = old;
            }
        }
        self.key[action] = key;
        self.layout = 3;
    }

    fn pad_name(&self, action: usize, playstation: bool) -> String {
        match self.pad_also[action] {
            Some(also) => format!("{}, {}", self.pad[action].name(playstation), also.name(playstation)),
            None => self.pad[action].name(playstation).to_string(),
        }
    }
}

impl Default for Bindings {
    fn default() -> Self {
        Self::layout(0)
    }
}

/// What an action is on, on the pad and on the keyboard ("D-PAD DOWN, C").
pub(super) fn on_both(bindings: &Bindings, action: usize, playstation: bool) -> String {
    format!("{}, {}", bindings.pad_name(action, playstation), key_name(bindings.key[action]))
}

/// A first-use prompt of the journey ("RIGHT TRIGGER   FLAP"), with the button or key the
/// action is on now, whichever of pad and keyboard was touched last.
pub(super) fn prompt_words(text: &str, bindings: &Bindings, controls: &Controls) -> String {
    let Some((glyph, word)) = text.split_once("   ") else {
        return text.to_string();
    };
    let action = match word.split_whitespace().next().unwrap_or("") {
        "FLAP" => FLAP,
        "DIVE" => DIVE,
        "PERCH" => PERCH,
        "CALL" => CALL,
        "ASK" => ASK,
        _ => return text.to_string(),
    };
    let on = if controls.pad_last { bindings.pad[action].name(controls.playstation) } else { key_name(bindings.key[action]) };
    format!("{on}{}   {word}", if glyph.contains("HOLD") { " (HOLD)" } else { "" })
}

// ---------------------------------------------------------------------------------------------
// The options' file.

fn options_path() -> std::path::PathBuf {
    let root = std::env::var("BEVY_ASSET_ROOT").unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(root).join("assets/trade_wind/cache/options.txt")
}

/// The options and bindings as kept in `assets/trade_wind/cache/options.txt`, one `name value`
/// to a line; what the file does not say is as built. (`GAME_BLUR`, `GAME_FULLSCREEN` and
/// `HEIGHT` still say theirs.)
pub(super) fn load_options() -> (GameSettings, Bindings) {
    let mut s = GameSettings::default();
    let mut b = Bindings::default();
    let text = std::fs::read_to_string(options_path()).unwrap_or_default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once(' ') else {
            continue;
        };
        let value = value.trim();
        let on = value == "1";
        let number = value.parse::<u32>().ok();
        match name {
            "motion_blur" => s.motion_blur = on,
            "fullscreen" => s.fullscreen = on,
            "invert_pitch" => s.invert_pitch = on,
            "music" => s.music = number.unwrap_or(2).min(3) as u8,
            "music_level" => s.music_level = number.unwrap_or(7).min(10) as u8,
            "sfx_level" => s.sfx_level = number.unwrap_or(10).min(10) as u8,
            "render_height" => s.render_height = number.filter(|h| [720, 900, 1080].contains(h)).unwrap_or(720),
            "start_virtual_shadows" => s.lights_at_start.0 = on,
            "start_voxel_light" => s.lights_at_start.1 = on,
            "aid_stamina" => s.aid_stamina = on,
            "aid_lift" => s.aid_lift = on,
            "aid_answers" => s.aid_answers = on,
            "prompts_always" => s.prompts_always = on,
            "captions" => s.captions = on,
            "flap_toggle" => s.flap_toggle = on,
            "assist_level" => s.assist_level = on,
            "calm_camera" => s.calm_camera = on,
            "camera_near" => s.camera_near = on,
            "calm_passes" => s.calm_passes = on,
            "mouse_flight" => s.mouse_flight = on,
            "layout" => b = Bindings::layout(number.unwrap_or(0).min(2) as u8),
            "swap_sticks" => b.swap_sticks = on,
            "own_layout" => b.layout = if on { 3 } else { b.layout },
            _ => {
                // `pad_flap r2 r1`, `key_flap SPACE`
                if let Some(action) = name.strip_prefix("pad_").and_then(|a| ACTIONS.iter().position(|x| x.0 == a)) {
                    let mut buttons = value.split_whitespace().filter_map(|v| PADS.iter().copied().find(|p| p.code() == v));
                    if let Some(first) = buttons.next() {
                        b.pad[action] = first;
                        b.pad_also[action] = buttons.next();
                    }
                } else if let Some(action) = name.strip_prefix("key_").and_then(|a| ACTIONS.iter().position(|x| x.0 == a))
                    && let Some(key) = KEYS.iter().find(|k| k.1 == value)
                {
                    b.key[action] = key.0;
                }
            }
        }
    }
    // (`GAME_AIDS=1`: the stamina arc, captions, answer ticks and lift streaks on for this run,
    // to look at them; `GAME_LEVEL=1`, `GAME_CALM=1`: hold height, calm reef passes;
    // `GAME_NEAR=1`: free flight's near camera)
    if env_or("GAME_AIDS", 0u8) != 0 {
        (s.aid_stamina, s.captions, s.aid_answers, s.aid_lift) = (true, true, true, true);
    }
    if env_or("GAME_LEVEL", 0u8) != 0 {
        s.assist_level = true;
    }
    if env_or("GAME_CALM", 0u8) != 0 {
        s.calm_passes = true;
    }
    if let Ok(near) = std::env::var("GAME_NEAR") {
        s.camera_near = near.trim() != "0";
    }
    if let Ok(blur) = std::env::var("GAME_BLUR") {
        s.motion_blur = blur.trim() != "0";
    }
    if let Ok(full) = std::env::var("GAME_FULLSCREEN") {
        s.fullscreen = full.trim() != "0";
    }
    if let Ok(height) = std::env::var("HEIGHT")
        && let Ok(height) = height.trim().parse()
    {
        s.render_height = height;
    }
    (s.virtual_shadows, s.voxel_light) = s.lights_at_start;
    light_switches::from_variables(&mut s);
    (s, b)
}

fn options_text(s: &GameSettings, b: &Bindings) -> String {
    let mut text = String::new();
    let mut put = |name: &str, value: String| text.push_str(&format!("{name} {value}\n"));
    let flag = |v: bool| if v { "1" } else { "0" }.to_string();
    put("motion_blur", flag(s.motion_blur));
    put("fullscreen", flag(s.fullscreen));
    put("invert_pitch", flag(s.invert_pitch));
    put("music", s.music.to_string());
    put("music_level", s.music_level.to_string());
    put("sfx_level", s.sfx_level.to_string());
    put("render_height", s.render_height.to_string());
    put("start_virtual_shadows", flag(s.lights_at_start.0));
    put("start_voxel_light", flag(s.lights_at_start.1));
    put("aid_stamina", flag(s.aid_stamina));
    put("aid_lift", flag(s.aid_lift));
    put("aid_answers", flag(s.aid_answers));
    put("prompts_always", flag(s.prompts_always));
    put("captions", flag(s.captions));
    put("flap_toggle", flag(s.flap_toggle));
    put("assist_level", flag(s.assist_level));
    put("calm_camera", flag(s.calm_camera));
    put("camera_near", flag(s.camera_near));
    put("calm_passes", flag(s.calm_passes));
    put("mouse_flight", flag(s.mouse_flight));
    put("layout", b.layout.min(2).to_string());
    put("swap_sticks", flag(b.swap_sticks));
    put("own_layout", flag(b.layout == 3));
    for (i, (code, _)) in ACTIONS.iter().enumerate() {
        let also = b.pad_also[i].map_or(String::new(), |p| format!(" {}", p.code()));
        put(&format!("pad_{code}"), format!("{}{also}", b.pad[i].code()));
        put(&format!("key_{code}"), key_name(b.key[i]).to_string());
    }
    text
}

/// Written when an option or a binding has changed. (Not in a run whose switches change them:
/// `GAME_AIDS`, `RENDER_SWITCH`.)
pub(super) fn save_options(settings: Res<GameSettings>, bindings: Res<Bindings>, mut last: Local<Option<String>>) {
    if !(settings.is_changed() || bindings.is_changed()) {
        return;
    }
    let text = options_text(&settings, &bindings);
    let Some(before) = last.as_ref() else {
        *last = Some(text);
        return;
    };
    if *before == text {
        return;
    }
    // (a test leaves the player's options as they are)
    if !["SCREENSHOT", "FILM", "KEYS", "GAME_AIDS", "RENDER_SWITCH", "LIGHT_SWITCH"].iter().any(|name| std::env::var_os(name).is_some()) {
        let path = options_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&path, &text) {
            warn!("Options not saved to {}: {e}", path.display());
        }
    }
    *last = Some(text);
}

// ---------------------------------------------------------------------------------------------
// Menus.

#[derive(Component)]
pub(super) struct MenuRoot;
/// An item's words (by its index in the screen's list).
#[derive(Component)]
pub(super) struct MenuItem(usize);
/// An item's value, in the first or second column.
#[derive(Component)]
pub(super) struct MenuValue(usize, u8);
/// The small dot before the chosen item of a plain list.
#[derive(Component)]
pub(super) struct MenuDot(usize);
/// The thin line under the chosen row of a table.
#[derive(Component)]
pub(super) struct MenuLine(usize);
/// The filled part of a level's bar.
#[derive(Component)]
pub(super) struct MenuFill(usize);
#[derive(Component)]
pub(super) struct SpotMarker(usize);
/// The pause's arc: a chapter's mark, and the words under the arc.
#[derive(Component)]
pub(super) struct ArcMark(usize);
#[derive(Component)]
pub(super) struct ArcName;
#[derive(Component)]
pub(super) struct ArcHint;

#[derive(Resource, Default)]
pub(super) struct Selected(pub usize);

/// Where the menus came from and go back to, and the binding being asked for.
#[derive(Resource)]
pub(super) struct MenuNav {
    /// The screen the options were opened from (the title or the pause).
    options_from: Screen,
    /// The screen before this one.
    from: Screen,
    /// The controls screen waits for a button or a key for this action, once all are let go.
    listening: Option<usize>,
    armed: bool,
}

impl MenuNav {
    /// Whether the next key pressed is for a binding.
    pub(super) fn waits_for_a_key(&self) -> bool {
        self.listening.is_some()
    }
}

impl Default for MenuNav {
    fn default() -> Self {
        Self { options_from: Screen::Menu, from: Screen::Menu, listening: None, armed: false }
    }
}

#[derive(Default, Clone)]
struct Item {
    label: String,
    value: String,
    value2: String,
    level: Option<u8>,
    /// Shown, but cannot be chosen (a chapter not yet reached).
    off: bool,
}

fn item(label: &str) -> Item {
    Item { label: label.to_string(), ..default() }
}

fn valued(label: &str, value: impl Into<String>) -> Item {
    Item { label: label.to_string(), value: value.into(), ..default() }
}

/// What the menus are drawn from.
struct Ctx<'a> {
    flight: &'a Flight,
    settings: &'a GameSettings,
    course: Option<&'a Course>,
    bindings: &'a Bindings,
    journey: &'a journey::Journey,
    controls: &'a Controls,
    nav: &'a MenuNav,
}

/// The same, for a system that only reads them.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct MenuWorld<'w> {
    flight: Res<'w, Flight>,
    settings: Res<'w, GameSettings>,
    course: Option<Res<'w, Course>>,
    bindings: Res<'w, Bindings>,
    journey: Res<'w, journey::Journey>,
    controls: Res<'w, Controls>,
    nav: Res<'w, MenuNav>,
}

const NUMERALS: [&str; 6] = ["I", "II", "III", "IV", "V", "VI"];
/// The options: where the right column starts, and the rows before which a heading stands.
const OPTIONS_RIGHT: usize = 11;
const OPTIONS_HEADS: [(usize, &str); 5] = [(0, "PICTURE"), (5, "SOUND"), (8, "CONTROLS"), (11, "FLIGHT AIDS"), (15, "ACCESSIBILITY")];
const OPTIONS_CONTROLS: usize = 10;
/// The controls screen: its first rows are the two sticks, then the actions.
const CONTROLS_ACTIONS: usize = 2;

/// How many of the pause's items are the arc's chapter marks.
fn arc_marks(screen: Screen, flight: &Flight, j: &journey::Journey) -> usize {
    if screen == Screen::Pause && flight.active == Some(Mode::Journey) && j.chapter != journey::FREE { 6 } else { 0 }
}

/// The furthest of the six chapters the journey has come to, ever or now.
fn chapters_reached(j: &journey::Journey) -> usize {
    // (`GAME_REACHED=n`: as if the journey had come that far, to look at the arc)
    env_or("GAME_REACHED", journey::reached().max(j.chapter)).min(6)
}

fn menu_items(screen: Screen, c: &Ctx) -> Vec<Item> {
    let on = |b: bool| if b { "ON" } else { "OFF" };
    let s = c.settings;
    match screen {
        Screen::Options => vec![
            valued("MOTION BLUR", on(s.motion_blur)),
            valued("DISPLAY", if s.fullscreen { "FULL SCREEN" } else { "WINDOW" }),
            valued("RENDERED AT", format!("{} P", s.render_height)),
            valued("SHADOWS", if s.virtual_shadows { "VIRTUAL" } else { "MAPS" }),
            valued("BOUNCE LIGHT", if s.voxel_light { "VOXELS" } else { "BAKED" }),
            valued("MUSIC", ["OFF", "ISLAND STRUM", "LAGOON", "DRIFT"][s.music as usize % 4]),
            Item { label: "MUSIC VOLUME".into(), level: Some(s.music_level), ..default() },
            Item { label: "EFFECTS VOLUME".into(), level: Some(s.sfx_level), ..default() },
            valued("INVERT PITCH", on(s.invert_pitch)),
            valued("FLY WITH THE MOUSE", on(s.mouse_flight)),
            valued("BUTTONS AND KEYS", ""),
            valued("STAMINA ARC", on(s.aid_stamina)),
            valued("LIFT STREAKS", on(s.aid_lift)),
            valued("ANSWER TICKS", on(s.aid_answers)),
            valued("PROMPTS ALWAYS", on(s.prompts_always)),
            valued("CAPTIONS FOR SOUNDS", on(s.captions)),
            valued("FLAP AS A TOGGLE", on(s.flap_toggle)),
            valued("HOLD HEIGHT", on(s.assist_level)),
            valued("CALM REEF PASSES", on(s.calm_passes)),
            valued("LESS CAMERA MOTION", on(s.calm_camera)),
            valued("CAMERA IN FREE FLIGHT", if s.camera_near { "NEAR" } else { "FAR" }),
            item("BACK"),
        ],
        Screen::Controls => {
            let b = c.bindings;
            let (bank, look) = if b.swap_sticks { ("RIGHT STICK", "LEFT STICK") } else { ("LEFT STICK", "RIGHT STICK") };
            let mouse = if s.mouse_flight { "ARROWS, WASD, MOUSE" } else { "ARROWS, WASD" };
            let mut items = vec![
                Item { label: "BANK AND PITCH".into(), value: bank.into(), value2: mouse.into(), ..default() },
                Item { label: "LOOK AROUND".into(), value: look.into(), value2: "RIGHT MOUSE BUTTON".into(), ..default() },
            ];
            for (i, (_, name)) in ACTIONS.iter().enumerate() {
                let waiting = c.nav.listening == Some(i);
                items.push(Item {
                    label: name.to_string(),
                    value: if waiting { "PRESS A BUTTON".into() } else { b.pad_name(i, c.controls.playstation) },
                    value2: if waiting { "OR A KEY".into() } else { key_name(b.key[i]).into() },
                    ..default()
                });
            }
            items.push(valued("LAYOUT", LAYOUTS[b.layout as usize % 4]));
            items.push(item("RESET TO DEFAULTS"));
            items.push(item("BACK"));
            items
        }
        Screen::Tracks => {
            let mut items: Vec<Item> = c
                .course
                .map(|c| {
                    c.tracks
                        .iter()
                        .map(|t| match t.best {
                            Some(b) => item(&format!("{}   {}", t.name.to_uppercase(), clock(b))),
                            None => item(&t.name.to_uppercase()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            items.push(item("BACK"));
            items
        }
        Screen::Results => vec![item("FLY AGAIN"), item("MAIN MENU")],
        Screen::Chapters => {
            let mut items: Vec<Item> = journey::CHAPTERS.iter().map(|c| item(&c.to_uppercase())).collect();
            items.push(item("BACK"));
            items
        }
        Screen::Spots => {
            let on_foot = c.flight.on_foot;
            let mut items: Vec<Item> = c.course.map(|c| c.starts(on_foot).iter().map(|s| item(&s.0.to_uppercase())).collect()).unwrap_or_default();
            // (the hour free flight is flown at, each with its own light: picked here, it stays)
            items.push(item(if journey::free_midday() { "TIME OF DAY   MIDDAY" } else { "TIME OF DAY   SUNSET" }));
            // (and what flies it: the bird, or the seaplane)
            if !on_foot {
                items.push(item(if super::seaplane::chosen() { "FLYING   THE SEAPLANE" } else { "FLYING   THE BIRD" }));
            }
            items.push(item("BACK"));
            items
        }
        Screen::Pause => {
            let mut items = Vec::new();
            let reached = chapters_reached(c.journey);
            for (i, numeral) in NUMERALS.iter().enumerate().take(arc_marks(screen, c.flight, c.journey)) {
                items.push(Item { label: numeral.to_string(), off: i >= reached, ..default() });
            }
            items.extend([item("RESUME"), item("OPTIONS"), item("MAIN MENU")]);
            items
        }
        _ => {
            let mut items = Vec::new();
            if journey::saved_chapter() > 0 {
                items.extend([item("CONTINUE"), item("BEGIN AGAIN")]);
            } else {
                items.push(item("BEGIN"));
            }
            items.extend(["CHAPTERS", "FREE FLIGHT", "ON FOOT", "TIME ATTACK", "OPTIONS", "QUIT"].map(item));
            items
        }
    }
}

/// One item of a plain list: a dot (shown when it is the chosen one) and its words.
fn list_row(m: &mut ChildSpawnerCommands, font: &UiFont, i: usize, text: &str, size: f32) {
    m.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(18.0), height: Val::Px(size * 1.8), ..default() }).with_children(|r| {
        r.spawn((MenuDot(i), Node { width: Val::Px(7.0), height: Val::Px(7.0), border_radius: BorderRadius::MAX, ..default() }, BackgroundColor(Color::NONE)));
        r.spawn((MenuItem(i), words(font, text, size, DIM)));
        r.spawn(Node { width: Val::Px(7.0), ..default() });
    });
}

/// One row of a table: its words on the left, its value (or a level's bar, or two values) on
/// the right, a thin line under it when it is the chosen one.
fn table_row(m: &mut ChildSpawnerCommands, font: &UiFont, i: usize, it: &Item, width: f32, columns: Option<[f32; 2]>) {
    m.spawn((
        MenuLine(i),
        Node {
            width: Val::Px(width),
            height: Val::Px(48.0),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            border: UiRect::bottom(Val::Px(2.0)),
            ..default()
        },
        BorderColor::all(Color::NONE),
    ))
    .with_children(|r| {
        r.spawn((MenuItem(i), Text::new(it.label.clone()), thin(font, SIZE_ROW), TextColor(white(DIM))));
        if let Some(cols) = columns {
            r.spawn(Node { flex_direction: FlexDirection::Row, ..default() }).with_children(|v| {
                for (k, w) in cols.iter().enumerate() {
                    let words = if k == 0 { &it.value } else { &it.value2 };
                    v.spawn(Node { width: Val::Px(*w), ..default() }).with_children(|cell| {
                        cell.spawn((MenuValue(i, k as u8), Text::new(words.clone()), thin(font, SIZE_ROW), TextColor(white(DIM))));
                    });
                }
            });
        } else if it.level.is_some() {
            r.spawn((Node { width: Val::Px(180.0), height: Val::Px(3.0), ..default() }, BackgroundColor(white(0.2)))).with_children(|bar| {
                bar.spawn((MenuFill(i), Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(white(DIM))));
            });
        } else {
            // (no spacing after the value's last letter: it ends on the row's edge)
            r.spawn((MenuValue(i, 0), Text::new(it.value.clone()), thin(font, SIZE_ROW), TextColor(white(DIM)), Node { margin: UiRect::right(Val::Px(-SIZE_ROW * TRACK)), ..default() }));
        }
    });
}

fn heading(m: &mut ChildSpawnerCommands, font: &UiFont, text: &str, first: bool) {
    m.spawn((
        Text::new(text),
        thin(font, SIZE_SMALL),
        TextColor(white(0.4)),
        Node { margin: UiRect { top: Val::Px(if first { 0.0 } else { 34.0 }), bottom: Val::Px(8.0), ..default() }, ..default() },
    ));
}

/// A point of the pause's arc, `f` of the way from dawn to dusk, in its box.
fn arc_point(f: f32) -> Vec2 {
    let a = f.clamp(0.0, 1.0) * std::f32::consts::PI;
    Vec2::new(ARC_BOX.x / 2.0 - ARC_RADII.x * a.cos(), ARC_BASE - ARC_RADII.y * a.sin())
}

const ARC_BOX: Vec2 = Vec2::new(1240.0, 440.0);
const ARC_RADII: Vec2 = Vec2::new(520.0, 300.0);
const ARC_BASE: f32 = 372.0;

/// How far along the arc of the six days the journey's sun stands: each chapter's dawn is its
/// mark, its dusk the next one's.
fn arc_sun(j: &journey::Journey) -> f32 {
    match j.chapter {
        0 => 0.0,
        c if c > 6 => 1.0,
        c => ((c - 1) as f32 + ((j.clock - 6.0) / 12.0).clamp(0.0, 1.0)) / 6.0,
    }
}

/// A box of `size` centred on a point of its parent.
fn centred(at: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(at.x - size.x / 2.0),
        top: Val::Px(at.y - size.y / 2.0),
        width: Val::Px(size.x),
        height: Val::Px(size.y),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn disc(at: Vec2, size: f32) -> Node {
    Node { border_radius: BorderRadius::MAX, ..centred(at, Vec2::splat(size)) }
}

/// The pause's arc (design: "one arc runs from dawn on the left to dusk on the right, with the
/// sun where the chapter's clock stands and six marks for the chapters").
fn spawn_arc(m: &mut ChildSpawnerCommands, font: &UiFont, j: &journey::Journey, items: &[Item]) {
    let sun = arc_sun(j);
    m.spawn(Node { width: Val::Px(ARC_BOX.x), height: Val::Px(ARC_BOX.y), margin: UiRect::bottom(Val::Px(26.0)), ..default() }).with_children(|a| {
        // The horizon, and the arc: brighter where the sun has been
        a.spawn((
            Node { position_type: PositionType::Absolute, left: Val::Px(ARC_BOX.x / 2.0 - ARC_RADII.x), top: Val::Px(ARC_BASE), width: Val::Px(ARC_RADII.x * 2.0), height: Val::Px(2.0), ..default() },
            BackgroundColor(white(0.16)),
        ));
        const DOTS: usize = 121;
        for d in 0..DOTS {
            let f = d as f32 / (DOTS - 1) as f32;
            a.spawn((disc(arc_point(f), 3.0), BackgroundColor(white(if f <= sun { 0.62 } else { 0.24 }))));
        }
        // The sun, in a little of its own light
        let at = arc_point(sun);
        a.spawn((disc(at, 76.0), BackgroundColor(Color::srgba(1.0, 0.9, 0.7, 0.07))));
        a.spawn((disc(at, 46.0), BackgroundColor(Color::srgba(1.0, 0.9, 0.7, 0.12))));
        a.spawn((disc(at, 24.0), BackgroundColor(Color::srgb(1.0, 0.95, 0.84))));
        // The chapters' marks at their dawns, their numerals outside the arc
        let centre = Vec2::new(ARC_BOX.x / 2.0, ARC_BASE);
        for (i, it) in items.iter().enumerate().take(6) {
            let p = arc_point(i as f32 / 6.0);
            let out = ((p - centre) / ARC_RADII).normalize_or(Vec2::NEG_X);
            a.spawn((
                ArcMark(i),
                Node { position_type: PositionType::Absolute, left: Val::Px(p.x), top: Val::Px(p.y), border_radius: BorderRadius::MAX, ..default() },
                BackgroundColor(Color::NONE),
            ));
            a.spawn(centred(p + out * 44.0, Vec2::new(90.0, 40.0))).with_children(|n| {
                n.spawn((MenuItem(i), Text::new(it.label.clone()), spaced(font, SIZE_ROW, 0.08), TextColor(white(OFF))));
            });
        }
        a.spawn(centred(Vec2::new(centre.x, ARC_BASE - 128.0), Vec2::new(900.0, 50.0))).with_children(|n| {
            n.spawn((ArcName, words(font, "", SIZE_ITEM, 0.95)));
        });
        a.spawn(centred(Vec2::new(centre.x, ARC_BASE - 80.0), Vec2::new(900.0, 30.0))).with_children(|n| {
            n.spawn((ArcHint, words(font, "", SIZE_SMALL, DIM)));
        });
        for (x, word) in [(centre.x - ARC_RADII.x, "DAWN"), (centre.x + ARC_RADII.x, "DUSK")] {
            a.spawn(centred(Vec2::new(x, ARC_BASE + 34.0), Vec2::new(160.0, 30.0))).with_children(|n| {
                n.spawn(words(font, word, SIZE_SMALL, 0.4));
            });
        }
    });
}

pub(super) fn spawn_menu(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    flight: Res<Flight>,
    settings: Res<GameSettings>,
    course: Option<Res<Course>>,
    mut selected: ResMut<Selected>,
    origin: Res<MapOrigin>,
    font: Res<UiFont>,
    bindings: Res<Bindings>,
    journey: Res<journey::Journey>,
    controls: Res<Controls>,
    mut nav: ResMut<MenuNav>,
) {
    let screen = *screen.get();
    nav.listening = None;
    let marks = arc_marks(screen, &flight, &journey);
    // Where the choice starts: on Resume in the pause, and on the way in when coming back
    selected.0 = match (screen, nav.from) {
        (Screen::Pause, _) => marks,
        (Screen::Options, Screen::Controls) => OPTIONS_CONTROLS,
        _ => 0,
    };
    // (`GAME_SELECT=n`: the screen opens with its n-th item chosen, to look at it)
    if let Ok(n) = std::env::var("GAME_SELECT")
        && let Ok(n) = n.parse()
    {
        selected.0 = n;
    }
    let ctx = Ctx { flight: &flight, settings: &settings, course: course.as_deref(), bindings: &bindings, journey: &journey, controls: &controls, nav: &nav };
    let items = menu_items(screen, &ctx);
    selected.0 = selected.0.min(items.len() - 1);
    let (title, subtitle) = match screen {
        Screen::Options => ("OPTIONS".to_string(), String::new()),
        Screen::Controls => ("BUTTONS AND KEYS".to_string(), String::new()),
        Screen::Tracks => ("TIME ATTACK".to_string(), String::new()),
        Screen::Spots => (if flight.on_foot { "ON FOOT" } else { "FREE FLIGHT" }.to_string(), String::new()),
        Screen::Chapters => ("CHAPTERS".to_string(), String::new()),
        Screen::Pause => (String::new(), String::new()),
        Screen::Results => {
            let c = course.as_deref();
            let total = c.map_or(0.0, |c| c.time + c.penalty);
            let best = c.and_then(|c| c.best).map_or(String::new(), |b| format!("      BEST {}", clock(b)));
            (clock(total), format!("{} RINGS MISSED{best}", c.map_or(0, |c| c.missed)))
        }
        _ => ("TRADE WIND".to_string(), String::new()),
    };
    // The title stands on the live scene, hardly dimmed; the pause dims the world
    let dim = match screen {
        Screen::Menu => 0.16,
        Screen::Pause => 0.64,
        _ => 0.5,
    };
    let font = &*font;
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                // (the pause's arc and list stand in the upper part of the screen: the chase
                // camera keeps the bird just below its middle, and the list lay over it)
                justify_content: if screen == Screen::Pause { JustifyContent::FlexStart } else { JustifyContent::Center },
                // (the title stands to the left, clear of the bird and the sea's middle)
                align_items: if screen == Screen::Menu { AlignItems::FlexStart } else { AlignItems::Center },
                padding: UiRect {
                    left: if screen == Screen::Menu { Val::Percent(8.0) } else { Val::ZERO },
                    top: if screen == Screen::Pause { Val::Percent(6.5) } else { Val::ZERO },
                    ..default()
                },
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.015, 0.04, dim)),
        ))
        .with_children(|m| {
            if screen == Screen::Menu {
                // (a faint shade behind the title's column, fading out by the middle: on the low
                // sun's bright horizon the list's unchosen items all but vanished)
                m.spawn((
                    Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), width: Val::Percent(58.0), height: Val::Percent(100.0), ..default() },
                    BackgroundGradient(vec![bevy::ui::LinearGradient::to_right(vec![
                        bevy::ui::ColorStop::new(Color::srgba(0.0, 0.012, 0.035, 0.42), Val::Percent(0.0)),
                        bevy::ui::ColorStop::new(Color::srgba(0.0, 0.012, 0.035, 0.3), Val::Percent(45.0)),
                        bevy::ui::ColorStop::new(Color::srgba(0.0, 0.012, 0.035, 0.0), Val::Percent(100.0)),
                    ])
                    .into()]),
                ));
                m.spawn((Text::new(title), spaced(font, SIZE_TITLE, 0.55), TextColor(white(0.97)), Node { margin: UiRect { left: Val::Px(25.0 + SIZE_ITEM * TRACK), bottom: Val::Px(84.0), ..default() }, ..default() }));
            } else if !title.is_empty() {
                let below = if subtitle.is_empty() { 56.0 } else { 14.0 };
                m.spawn((Text::new(title), thin(font, SIZE_HEAD), TextColor(white(0.97)), Node { margin: UiRect { left: Val::Px(SIZE_HEAD * TRACK), bottom: Val::Px(below), ..default() }, ..default() }));
                if !subtitle.is_empty() {
                    m.spawn((Text::new(subtitle), thin(font, SIZE_SMALL), TextColor(white(DIM)), Node { margin: UiRect { left: Val::Px(SIZE_SMALL * TRACK), bottom: Val::Px(56.0), ..default() }, ..default() }));
                }
            }
            match screen {
                Screen::Options => {
                    m.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(120.0), align_items: AlignItems::FlexStart, ..default() }).with_children(|columns| {
                        for (from, to) in [(0, OPTIONS_RIGHT), (OPTIONS_RIGHT, items.len() - 1)] {
                            columns.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|column| {
                                for i in from..to {
                                    if let Some(head) = OPTIONS_HEADS.iter().find(|h| h.0 == i) {
                                        heading(column, font, head.1, i == from);
                                    }
                                    table_row(column, font, i, &items[i], 620.0, None);
                                }
                            });
                        }
                    });
                    m.spawn(Node { height: Val::Px(44.0), ..default() });
                    let last = items.len() - 1;
                    list_row(m, font, last, &items[last].label, SIZE_ITEM);
                }
                Screen::Controls => {
                    let cols = [390.0, 390.0];
                    m.spawn(Node { width: Val::Px(1340.0), flex_direction: FlexDirection::Row, justify_content: JustifyContent::FlexEnd, margin: UiRect::bottom(Val::Px(8.0)), ..default() }).with_children(|h| {
                        for word in ["GAMEPAD", "KEYBOARD AND MOUSE"] {
                            h.spawn(Node { width: Val::Px(cols[0]), ..default() }).with_children(|cell| {
                                cell.spawn((Text::new(word), thin(font, SIZE_SMALL), TextColor(white(0.4))));
                            });
                        }
                    });
                    let rows = CONTROLS_ACTIONS + ACTIONS.len();
                    for (i, it) in items.iter().enumerate().take(rows) {
                        table_row(m, font, i, it, 1340.0, Some(cols));
                    }
                    m.spawn(Node { height: Val::Px(26.0), ..default() });
                    table_row(m, font, rows, &items[rows], 1340.0, Some(cols));
                    table_row(m, font, rows + 1, &items[rows + 1], 1340.0, Some(cols));
                    m.spawn(Node { height: Val::Px(40.0), ..default() });
                    list_row(m, font, rows + 2, &items[rows + 2].label, SIZE_ITEM);
                }
                _ => {
                    // Free flight: the map, its spots marked
                    if let (Screen::Spots, Some(c)) = (screen, course.as_deref()) {
                        let width = 520.0;
                        let height = width * c.map_rect.w / c.map_rect.z;
                        m.spawn((
                            Node { width: Val::Px(width), height: Val::Px(height), margin: UiRect::bottom(Val::Px(30.0)), border_radius: BorderRadius::all(Val::Px(6.0)), ..default() },
                            ImageNode::new(c.map.clone()),
                        ))
                        .with_children(|map| {
                            for (i, (_, start)) in c.starts(flight.on_foot).iter().enumerate() {
                                let u = (start.translation.x + origin.offset.x - c.map_rect.x) / c.map_rect.z;
                                let v = (start.translation.z + origin.offset.y - c.map_rect.y) / c.map_rect.w;
                                map.spawn((
                                    SpotMarker(i),
                                    Node {
                                        position_type: PositionType::Absolute,
                                        left: Val::Percent(u * 100.0),
                                        top: Val::Percent(v * 100.0),
                                        width: Val::Px(10.0),
                                        height: Val::Px(10.0),
                                        margin: UiRect { left: Val::Px(-5.0), top: Val::Px(-5.0), ..default() },
                                        border: UiRect::all(Val::Px(2.0)),
                                        border_radius: BorderRadius::MAX,
                                        ..default()
                                    },
                                    BackgroundColor(white(DIM)),
                                    BorderColor::all(Color::srgba(0.0, 0.02, 0.05, 0.6)),
                                ));
                            }
                        });
                    }
                    if marks > 0 {
                        spawn_arc(m, font, &journey, &items);
                    } else if screen == Screen::Pause && flight.active == Some(Mode::Journey) {
                        // Free flight after the credits: the sights found, of those there are
                        let (found, total) = journey::sights_found();
                        m.spawn((Text::new(format!("{found} OF {total} SIGHTS")), thin(font, SIZE_ROW), TextColor(white(DIM)), Node { margin: UiRect { left: Val::Px(SIZE_ROW * TRACK), bottom: Val::Px(70.0), ..default() }, ..default() }));
                    }
                    // (smaller rows for longer lists: free flight's thirteen spots, under their map)
                    let rows = items.len() - marks;
                    let size = if rows > 15 { SIZE_ROW - 3.0 } else if rows > 13 { SIZE_ROW - 2.0 } else if rows > 8 { SIZE_ROW + 2.0 } else { SIZE_ITEM };
                    for (i, it) in items.iter().enumerate().skip(marks) {
                        list_row(m, font, i, &it.label, size);
                    }
                }
            }
            if screen == Screen::Controls {
                m.spawn((
                    Text::new("CHOOSE AN ACTION, THEN PRESS ITS NEW BUTTON OR KEY"),
                    thin(font, SIZE_SMALL),
                    TextColor(white(0.4)),
                    Node { position_type: PositionType::Absolute, bottom: Val::Percent(4.5), ..default() },
                ));
            }
        });
}

fn set_text(text: &mut Text, words: &str) {
    if text.0 != words {
        text.0 = words.to_string();
    }
}

fn set_colour(colour: &mut Color, to: Color) {
    if *colour != to {
        *colour = to;
    }
}

/// The chosen item in full white (its dot shown, or its row underlined), the others at 55 %.
pub(super) fn menu_highlight(
    selected: Res<Selected>,
    screen: Res<State<Screen>>,
    world: MenuWorld,
    mut labels: Query<(&MenuItem, &mut Text, &mut TextColor), (Without<MenuValue>, Without<ArcName>, Without<ArcHint>)>,
    mut values: Query<(&MenuValue, &mut Text, &mut TextColor), (Without<MenuItem>, Without<ArcName>, Without<ArcHint>)>,
    mut dots: Query<(&MenuDot, &mut BackgroundColor), (Without<MenuFill>, Without<SpotMarker>, Without<ArcMark>)>,
    mut lines: Query<(&MenuLine, &mut BorderColor)>,
    mut fills: Query<(&MenuFill, &mut Node, &mut BackgroundColor), (Without<MenuDot>, Without<SpotMarker>, Without<ArcMark>)>,
    mut markers: Query<(&SpotMarker, &mut Node, &mut BackgroundColor), (Without<MenuFill>, Without<MenuDot>, Without<ArcMark>)>,
    mut marks: Query<(&ArcMark, &mut Node, &mut BackgroundColor), (Without<MenuDot>, Without<MenuFill>, Without<SpotMarker>)>,
    mut arc_words: Query<(&mut Text, Has<ArcName>), (Or<(With<ArcName>, With<ArcHint>)>, Without<MenuItem>, Without<MenuValue>)>,
) {
    let screen = *screen.get();
    let (flight, journey) = (&world.flight, &world.journey);
    let ctx = Ctx { flight, settings: &world.settings, course: world.course.as_deref(), bindings: &world.bindings, journey, controls: &world.controls, nav: &world.nav };
    let items = menu_items(screen, &ctx);
    let level = |i: usize| -> f32 {
        match items.get(i) {
            _ if i == selected.0 => 1.0,
            Some(it) if it.off => OFF,
            _ => DIM,
        }
    };
    for (marker, mut node, mut colour) in &mut markers {
        let chosen = marker.0 == selected.0;
        let size = if chosen { 18.0 } else { 10.0 };
        if node.width != Val::Px(size) {
            node.width = Val::Px(size);
            node.height = Val::Px(size);
            node.margin = UiRect { left: Val::Px(-size / 2.0), top: Val::Px(-size / 2.0), ..default() };
        }
        set_colour(&mut colour.0, white(if chosen { 1.0 } else { DIM }));
    }
    for (item, mut text, mut colour) in &mut labels {
        if let Some(it) = items.get(item.0) {
            set_text(&mut text, &it.label);
        }
        set_colour(&mut colour.0, white(level(item.0)));
    }
    for (value, mut text, mut colour) in &mut values {
        if let Some(it) = items.get(value.0) {
            set_text(&mut text, if value.1 == 0 { &it.value } else { &it.value2 });
        }
        set_colour(&mut colour.0, white(level(value.0)));
    }
    for (dot, mut colour) in &mut dots {
        set_colour(&mut colour.0, if dot.0 == selected.0 { white(0.95) } else { Color::NONE });
    }
    for (line, mut colour) in &mut lines {
        let to = BorderColor::all(if line.0 == selected.0 { white(0.6) } else { white(0.07) });
        if *colour != to {
            *colour = to;
        }
    }
    for (fill, mut node, mut colour) in &mut fills {
        let width = Val::Percent(items.get(fill.0).and_then(|it| it.level).unwrap_or(0) as f32 * 10.0);
        if node.width != width {
            node.width = width;
        }
        set_colour(&mut colour.0, white(if fill.0 == selected.0 { 1.0 } else { DIM }));
    }
    // The arc: a chapter reached is a full mark (the chosen one larger), one not yet a faint
    // point; the chosen one's name under the arc (else the name of the chapter being flown)
    for (mark, mut node, mut fill) in &mut marks {
        let reached = items.get(mark.0).is_some_and(|it| !it.off);
        let size = if mark.0 == selected.0 { 18.0 } else if reached { 12.0 } else { 6.0 };
        if node.width != Val::Px(size) {
            node.width = Val::Px(size);
            node.height = Val::Px(size);
            node.margin = UiRect { left: Val::Px(-size / 2.0), top: Val::Px(-size / 2.0), ..default() };
        }
        set_colour(&mut fill.0, white(if mark.0 == selected.0 { 1.0 } else if reached { 0.8 } else { 0.4 }));
    }
    let on_mark = selected.0 < arc_marks(screen, flight, journey);
    for (mut text, name) in &mut arc_words {
        let chapter = if on_mark { selected.0 + 1 } else { journey.chapter };
        let words = match (name, on_mark) {
            (true, _) => journey::CHAPTERS.get(chapter).map_or(String::new(), |c| c.to_uppercase()),
            (false, true) => "FROM ITS DAWN".to_string(),
            (false, false) => String::new(),
        };
        set_text(&mut text, &words);
    }
}

/// One step of an option: `step` is 1 (right, or select) or -1 (left); select takes a level
/// round from full to none.
fn change_option(s: &mut GameSettings, i: usize, step: i32, wrap: bool) {
    let level = |v: u8| -> u8 {
        if wrap {
            (v + 1) % 11
        } else {
            (v as i32 + step).clamp(0, 10) as u8
        }
    };
    match i {
        0 => s.motion_blur = !s.motion_blur,
        1 => s.fullscreen = !s.fullscreen,
        2 => {
            let heights = [720u32, 900, 1080];
            let at = heights.iter().position(|h| *h >= s.render_height).unwrap_or(0) as i32;
            s.render_height = heights[(at + step).rem_euclid(3) as usize];
        }
        3 => {
            s.virtual_shadows = !s.virtual_shadows;
            s.lights_at_start.0 = s.virtual_shadows;
        }
        4 => {
            s.voxel_light = !s.voxel_light;
            s.lights_at_start.1 = s.voxel_light;
        }
        5 => s.music = (s.music as i32 + step).rem_euclid(4) as u8,
        6 => s.music_level = level(s.music_level),
        7 => s.sfx_level = level(s.sfx_level),
        8 => s.invert_pitch = !s.invert_pitch,
        9 => s.mouse_flight = !s.mouse_flight,
        11 => s.aid_stamina = !s.aid_stamina,
        12 => s.aid_lift = !s.aid_lift,
        13 => s.aid_answers = !s.aid_answers,
        14 => s.prompts_always = !s.prompts_always,
        15 => s.captions = !s.captions,
        16 => s.flap_toggle = !s.flap_toggle,
        17 => s.assist_level = !s.assist_level,
        18 => s.calm_passes = !s.calm_passes,
        19 => s.calm_camera = !s.calm_camera,
        20 => s.camera_near = !s.camera_near,
        _ => {}
    }
}

pub(super) fn menu_input(
    controls: Res<Controls>,
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    mut selected: ResMut<Selected>,
    mut flight: ResMut<Flight>,
    mut settings: ResMut<GameSettings>,
    mut bindings: ResMut<Bindings>,
    mut nav: ResMut<MenuNav>,
    mut course: Option<ResMut<Course>>,
    journey: Res<journey::Journey>,
    origin: Res<MapOrigin>,
    mut exit: MessageWriter<AppExit>,
) {
    let screen = *screen.get();
    // A binding is being asked for: once everything is let go, the next button or key is it
    // (Escape leaves it as it was)
    if let Some(action) = nav.listening.filter(|_| screen == Screen::Controls) {
        let any_pad = PADS.iter().copied().find(|p| controls.pad[*p as usize] > 0.5);
        if !nav.armed {
            nav.armed = any_pad.is_none() && keys.get_pressed().next().is_none();
        } else if keys.just_pressed(KeyCode::Escape) {
            nav.listening = None;
        } else if let Some(button) = any_pad {
            bindings.bind_pad(action, button);
            nav.listening = None;
        } else if let Some(key) = keys.get_just_pressed().map(|k| same_key(*k)).find(|k| KEYS.iter().any(|known| known.0 == *k)) {
            bindings.bind_key(action, key);
            nav.listening = None;
        }
        return;
    }
    let ctx = Ctx { flight: &flight, settings: &settings, course: course.as_deref(), bindings: &bindings, journey: &journey, controls: &controls, nav: &nav };
    let items = menu_items(screen, &ctx);
    let marks = arc_marks(screen, &flight, &journey);
    let count = items.len();
    let mut go = |nav: &mut MenuNav, to: Screen| {
        nav.from = screen;
        next.set(to);
    };
    if selected.0 >= count {
        selected.0 = count - 1;
    }
    let at = selected.0;
    if at < marks {
        // On the arc: left and right along the chapters reached, down to the list
        let reached = items.iter().take(marks).filter(|it| !it.off).count();
        if controls.left && at > 0 {
            selected.0 = at - 1;
        }
        if controls.right && at + 1 < reached {
            selected.0 = at + 1;
        }
        if controls.down {
            selected.0 = marks;
        }
    } else {
        if controls.up {
            let reached = items.iter().take(marks).filter(|it| !it.off).count();
            selected.0 = if at == marks && reached > 0 {
                // (up from Resume: onto the arc, at the chapter being flown)
                journey.chapter.clamp(1, reached) - 1
            } else if at == marks {
                count - 1
            } else {
                at - 1
            };
        }
        if controls.down {
            selected.0 = if at + 1 == count { marks } else { at + 1 };
        }
    }
    // Options: left and right change what the row holds
    if screen == Screen::Options && (controls.left || controls.right) {
        change_option(&mut settings, selected.0, if controls.right { 1 } else { -1 }, false);
    }
    if controls.back {
        match screen {
            Screen::Controls => go(&mut nav, Screen::Options),
            Screen::Options => {
                let to = nav.options_from;
                go(&mut nav, to);
            }
            Screen::Results | Screen::Tracks | Screen::Spots | Screen::Chapters => go(&mut nav, Screen::Menu),
            Screen::Pause => go(&mut nav, Screen::Playing),
            _ => {}
        }
        return;
    }
    if !controls.confirm {
        return;
    }
    let at = selected.0;
    let label = items[at].label.as_str();
    if screen == Screen::Menu {
        flight.on_foot = label == "ON FOOT";
    }
    match screen {
        Screen::Options => match at {
            OPTIONS_CONTROLS => go(&mut nav, Screen::Controls),
            i if i + 1 == count => {
                let to = nav.options_from;
                go(&mut nav, to);
            }
            i => change_option(&mut settings, i, 1, true),
        },
        Screen::Controls => {
            let actions = CONTROLS_ACTIONS + ACTIONS.len();
            match at {
                // (either stick's row: the two change places)
                0 | 1 => {
                    bindings.swap_sticks = !bindings.swap_sticks;
                    bindings.layout = 3;
                }
                i if i < actions => {
                    nav.listening = Some(i - CONTROLS_ACTIONS);
                    nav.armed = false;
                }
                i if i == actions => *bindings = Bindings::layout((bindings.layout + 1) % 3),
                i if i == actions + 1 => *bindings = Bindings::default(),
                _ => go(&mut nav, Screen::Options),
            }
        }
        Screen::Tracks => {
            let tracks = course.as_ref().map_or(0, |c| c.tracks.len());
            if at < tracks {
                if let Some(c) = course.as_mut() {
                    c.select(at);
                }
                flight.pending = Some(Mode::TimeAttack);
                go(&mut nav, Screen::Takeoff);
            } else {
                go(&mut nav, Screen::Menu);
            }
        }
        Screen::Chapters => {
            if at < journey::CHAPTERS.len() {
                journey::start_at(at);
                flight.pending = Some(Mode::Journey);
                go(&mut nav, Screen::Playing);
            } else {
                go(&mut nav, Screen::Menu);
            }
        }
        Screen::Spots => {
            let spots = course.as_ref().map_or(0, |c| c.starts(flight.on_foot).len());
            if at < spots {
                if let Some(c) = course.as_mut() {
                    c.spot = at;
                }
                if journey::finished() && !flight.on_foot && !super::seaplane::chosen() {
                    // After the credits, free flight is the journey's own (its swell, wind,
                    // flock and sights), from the spot chosen
                    let from = course.as_ref().and_then(|c| c.spots.get(at)).map(|s| origin.map(s.1.translation));
                    journey::free_flight_from(from);
                    flight.pending = Some(Mode::Journey);
                    go(&mut nav, Screen::Playing);
                } else {
                    flight.pending = Some(Mode::Free);
                    go(&mut nav, Screen::Takeoff);
                }
            } else if at == spots {
                journey::set_free_midday(!journey::free_midday());
            } else if at == spots + 1 && !flight.on_foot {
                super::seaplane::choose(!super::seaplane::chosen());
            } else {
                go(&mut nav, Screen::Menu);
            }
        }
        Screen::Results => {
            if at == 0 {
                flight.pending = Some(Mode::TimeAttack);
                go(&mut nav, Screen::Takeoff);
            } else {
                flight.active = None;
                go(&mut nav, Screen::Menu);
            }
        }
        Screen::Pause if at < marks => {
            // A chapter already reached, again from its dawn
            if !items[at].off {
                journey::start_at(at + 1);
                flight.pending = Some(Mode::Journey);
                go(&mut nav, Screen::Playing);
            }
        }
        Screen::Pause => match label {
            "RESUME" => go(&mut nav, Screen::Playing),
            "OPTIONS" => {
                nav.options_from = Screen::Pause;
                go(&mut nav, Screen::Options);
            }
            _ => {
                // (the flight is over: the journey's world is put away, its chapter is saved)
                flight.active = None;
                go(&mut nav, Screen::Menu);
            }
        },
        _ => match label {
            "BEGIN" | "CONTINUE" => {
                flight.pending = Some(Mode::Journey);
                go(&mut nav, Screen::Playing);
            }
            "BEGIN AGAIN" => {
                journey::forget_save();
                flight.pending = Some(Mode::Journey);
                go(&mut nav, Screen::Playing);
            }
            "CHAPTERS" => go(&mut nav, Screen::Chapters),
            "FREE FLIGHT" | "ON FOOT" => go(&mut nav, Screen::Spots),
            "TIME ATTACK" => go(&mut nav, Screen::Tracks),
            "OPTIONS" => {
                nav.options_from = Screen::Menu;
                go(&mut nav, Screen::Options);
            }
            "QUIT" => {
                exit.write(AppExit::Success);
            }
            _ => {}
        },
    }
}

/// Pause: the flight stops and its screen opens. (Not out of the photo mode, which Escape
/// leaves first.) `GAME_MENU=pause`: four seconds into a flight, to look at it.
pub(super) fn pause(controls: Res<Controls>, photo: Res<PhotoMode>, time: Res<Time<Real>>, mut since: Local<f32>, mut nav: ResMut<MenuNav>, mut next: ResMut<NextState<Screen>>) {
    *since += time.delta_secs();
    let test = *since > 4.0 && *since < 4.5 && env_or("GAME_MENU", String::new()) == "pause";
    if (controls.pause && !photo.on && !photo.left) || test {
        *since = 5.0;
        nav.from = Screen::Playing;
        next.set(Screen::Pause);
    }
}

// ---------------------------------------------------------------------------------------------
// Over the flight, when asked for: the stamina arc, captions and their ticks.

/// Captions for what is heard (design, "Accessibility": "sound cues have a visual twin, such
/// as a caption for a call and its direction"). Whoever plays a sound that matters pushes its
/// word here, with where it came from if it came from somewhere (render coordinates): the word
/// is shown at the bottom of the screen when captions are on, and a small tick at the screen's
/// edge towards the place when captions or the answer ticks are on.
#[derive(Resource, Default)]
pub struct Captions {
    list: Vec<Caption>,
}

struct Caption {
    text: String,
    at: Option<Vec3>,
    left: f32,
}

/// How long a caption and its tick stay.
const CAPTION_SECS: f32 = 2.6;

impl Captions {
    pub fn push(&mut self, text: &str, at: Option<Vec3>) {
        // (the same word from the same quarter again: the one shown is renewed)
        if let Some(c) = self.list.iter_mut().find(|c| c.text == text && c.at.is_some() == at.is_some() && c.at.zip(at).is_none_or(|(a, b)| a.distance(b) < 30.0)) {
            c.left = CAPTION_SECS;
            c.at = at;
            return;
        }
        if self.list.len() >= TICKS {
            self.list.remove(0);
        }
        self.list.push(Caption { text: text.to_uppercase(), at, left: CAPTION_SECS });
    }
}

const TICKS: usize = 6;
const STAMINA_DOTS: usize = 45;

#[derive(Component)]
pub(super) struct Overlay;
#[derive(Component)]
pub(super) struct StaminaArc;
#[derive(Component)]
pub(super) struct StaminaDot(usize);
#[derive(Component)]
pub(super) struct CaptionText;
#[derive(Component)]
pub(super) struct Tick(usize);
#[derive(Component)]
pub(super) struct PhotoFlash;

/// The stamina arc under the bird (an aid, off unless asked for: the journey, in flight), the
/// captions and the ticks.
pub(super) fn overlay(
    mut commands: Commands,
    time: Res<Time>,
    font: Res<UiFont>,
    settings: Res<GameSettings>,
    flight: Res<Flight>,
    air: Res<Air>,
    controls: Res<Controls>,
    mut captions: ResMut<Captions>,
    roots: Query<(), With<Overlay>>,
    birds: Query<(&Bird, &Transform), Without<Camera3d>>,
    cameras: Query<(&Camera, &Transform), With<Camera3d>>,
    mut arcs: Query<(&mut Node, &mut Visibility), (With<StaminaArc>, Without<Tick>)>,
    mut dots: Query<(&StaminaDot, &mut BackgroundColor), Without<Tick>>,
    mut texts: Query<(&mut Text, &mut TextColor, &mut TextShadow), With<CaptionText>>,
    mut ticks: Query<(&Tick, &mut Node, &mut UiTransform, &mut BackgroundColor), Without<StaminaArc>>,
    mut shown: Local<f32>,
) {
    if roots.is_empty() {
        commands
            .spawn((Hud, Overlay, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }))
            .with_children(|o| {
                o.spawn((StaminaArc, Node { position_type: PositionType::Absolute, width: Val::Px(0.0), height: Val::Px(0.0), ..default() }, Visibility::Hidden)).with_children(|a| {
                    // A shallow arc under the bird, 64 degrees of a circle
                    for d in 0..STAMINA_DOTS {
                        let angle = (58.0 + 64.0 * d as f32 / (STAMINA_DOTS - 1) as f32).to_radians();
                        let p = Vec2::new(-angle.cos(), angle.sin() - 0.62) * 150.0;
                        a.spawn((StaminaDot(d), disc(p, 4.0), BackgroundColor(Color::NONE)));
                    }
                });
                o.spawn(Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Percent(3.6), justify_content: JustifyContent::Center, ..default() }).with_children(|c| {
                    c.spawn((CaptionText, words(&font, "", SIZE_ROW, 0.0)));
                });
                for i in 0..TICKS {
                    o.spawn((
                        Tick(i),
                        Node { position_type: PositionType::Absolute, width: Val::Px(4.0), height: Val::Px(38.0), margin: UiRect { left: Val::Px(-2.0), top: Val::Px(-19.0), ..default() }, ..default() },
                        UiTransform::IDENTITY,
                        BackgroundColor(Color::NONE),
                    ));
                }
            });
        return;
    }
    let dt = time.delta_secs().min(0.05);
    let journey = flight.active == Some(Mode::Journey);
    let (Ok((bird, b)), Ok((camera, c))) = (birds.single(), cameras.single()) else {
        return;
    };
    let view = GlobalTransform::from(*c);

    // The stamina arc: all of it faint, as much of it white as there is stamina; it shows
    // while the wings are worked or tired, and goes a while after they are rested
    let wanted = settings.aid_stamina && journey && matches!(bird.perch, Perch::Flying);
    let busy = air.stamina < 99.0;
    *shown = if wanted && busy { (*shown + 3.0 * dt).min(1.0) } else if wanted { (*shown - 0.4 * dt).max(0.35) } else { 0.0 };
    for (mut node, mut visibility) in &mut arcs {
        let ndc = camera.world_to_ndc(&view, b.translation).filter(|n| n.z > 0.0 && n.z < 1.0 && n.x.abs() < 1.0 && n.y.abs() < 1.0);
        let to = match ndc {
            Some(n) if wanted => {
                node.left = Val::Percent((n.x * 0.5 + 0.5) * 100.0);
                node.top = Val::Percent((0.5 - n.y * 0.5) * 100.0);
                Visibility::Inherited
            }
            _ => Visibility::Hidden,
        };
        if *visibility != to {
            *visibility = to;
        }
    }
    let full = air.stamina.clamp(0.0, 100.0) / 100.0 * STAMINA_DOTS as f32;
    for (dot, mut colour) in &mut dots {
        let lit = (full - dot.0 as f32).clamp(0.0, 1.0);
        set_colour(&mut colour.0, white((0.2 + 0.7 * lit) * *shown));
    }

    // Captions: the bird's own call, and what the journey pushes
    if controls.call && settings.captions && journey {
        captions.push("CALL", None);
    }
    // (`GAME_AIDS=1`: a caption with a direction now and then, to look at one)
    if env_or("GAME_AIDS", 0u8) != 0 && (time.elapsed_secs() % 2.0) < dt {
        captions.push("ANSWER", Some(b.translation + Vec3::new(300.0, 20.0, -120.0)));
        captions.push("CALL", None);
    }
    for c in &mut captions.list {
        c.left -= dt;
    }
    captions.list.retain(|c| c.left > 0.0);
    let ease = |left: f32| (left.min(CAPTION_SECS - left) / 0.3).clamp(0.0, 1.0);
    for (mut text, mut colour, mut shadow) in &mut texts {
        let mut line = String::new();
        let mut alpha = 0.0f32;
        if settings.captions {
            for c in &captions.list {
                if !line.contains(c.text.as_str()) {
                    if !line.is_empty() {
                        line.push_str("      ");
                    }
                    line.push_str(&c.text);
                }
                alpha = alpha.max(ease(c.left));
            }
        }
        if !line.is_empty() {
            set_text(&mut text, &line);
        }
        fade(&mut colour, &mut shadow, 0.9 * alpha);
    }
    let placed: Vec<&Caption> = captions.list.iter().filter(|c| c.at.is_some()).collect();
    for (tick, mut node, mut turn, mut colour) in &mut ticks {
        let Some((c, at)) = placed.get(tick.0).filter(|_| settings.captions || settings.aid_answers).and_then(|c| c.at.map(|at| (c, at))) else {
            set_colour(&mut colour.0, Color::NONE);
            continue;
        };
        // Which way it is on the screen, from the middle: right and down are positive
        let local = view.affine().inverse().transform_point3(at);
        let way = Vec2::new(local.x, -local.y).try_normalize().unwrap_or(Vec2::Y);
        node.left = Val::Percent(50.0 + 47.0 * way.x);
        node.top = Val::Percent(50.0 + 45.0 * way.y);
        // (the tick lies along that way: a bar drawn upright, turned)
        turn.rotation = Rot2::radians(way.y.atan2(way.x) - std::f32::consts::FRAC_PI_2);
        set_colour(&mut colour.0, white(0.85 * ease(c.left)));
    }
}

// ---------------------------------------------------------------------------------------------
// Photo mode.

/// The photo mode (design section 13), in any flight: the world's time stops, the interface
/// goes, and the camera is free within 60 m of the bird. The right stick (or the mouse) takes
/// it round the bird, the left stick moves it (the bumpers, or Q and E, lower and raise it),
/// the triggers (or Z and X) widen and narrow the view, Cross (or Enter, Space) saves a PNG in
/// `~/Pictures/TradeWind`, Circle (or Escape, or the photo button again) leaves.
#[derive(Resource, Default)]
pub(super) struct PhotoMode {
    pub on: bool,
    /// Left this frame (the press that left it does not also pause).
    pub left: bool,
    /// The camera from the bird, its turn and its field of view (radians).
    offset: Vec3,
    turn: Quat,
    fov: f32,
    /// Since it was entered, seconds; the flash after a picture, 1 to 0.
    since: f32,
    flash: f32,
    /// A picture is to be taken (once the frame without the flash has been drawn).
    shots: u32,
}

/// The chase camera's options: it stands aside for the photo mode, and widens its view less
/// when asked to.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ViewOptions<'w> {
    pub photo: Res<'w, PhotoMode>,
    pub settings: Res<'w, GameSettings>,
}

const PHOTO_REACH: f32 = 60.0;

/// Where a picture goes: `~/Pictures/TradeWind/trade_wind_<date>_<time>.png` (UTC).
fn photo_path() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()) as i64;
    let (secs, millis) = (now / 1000, now % 1000);
    // (days to a civil date: Howard Hinnant's algorithm)
    let days = secs.div_euclid(86400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
    let t = secs.rem_euclid(86400);
    std::path::PathBuf::from(home)
        .join("Pictures/TradeWind")
        .join(format!("trade_wind_{year:04}{month:02}{day:02}_{:02}{:02}{:02}_{millis:03}.png", t / 3600, t / 60 % 60, t % 60))
}

/// The photo mode's one line: how to take a picture and how to leave, for four seconds after it
/// is entered, gone the moment a picture is taken (it would be in it).
#[derive(Component)]
pub(super) struct PhotoHint;

pub(super) fn photo_mode(
    mut commands: Commands,
    font: Res<UiFont>,
    mut hints: Query<(&mut Text, &mut TextColor, &mut TextShadow), With<PhotoHint>>,
    controls: Res<Controls>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    real: Res<Time<Real>>,
    mut world_time: ResMut<Time<Virtual>>,
    mut photo: ResMut<PhotoMode>,
    island: Option<Res<tahiti::Island>>,
    origin: Res<MapOrigin>,
    birds: Query<&Transform, (With<Bird>, Without<Camera3d>)>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<Camera3d>>,
    mut huds: Query<&mut Visibility, (With<Hud>, Without<PhotoFlash>)>,
    mut flashes: Query<&mut BackgroundColor, With<PhotoFlash>>,
    mut playing: Local<f32>,
) {
    let dt = real.delta_secs().min(0.05);
    *playing += dt;
    photo.left = false;
    let (Ok(b), Ok((mut c, mut projection))) = (birds.single(), cameras.single_mut()) else {
        return;
    };
    // (`GAME_PHOTO=seconds`: entered that long into the flight, and the camera taken a third
    // of the way round the bird and back from it; `GAME_PHOTO_SHOT=1`: a picture a second on)
    let test = env_or("GAME_PHOTO", 0.0f32);
    let test_enter = test > 0.0 && *playing >= test && *playing - dt < test;
    if !photo.on {
        if hints.is_empty() {
            commands
                .spawn((Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), bottom: Val::Percent(6.0), justify_content: JustifyContent::Center, ..default() }, GlobalZIndex(21)))
                .with_children(|h| {
                    h.spawn((PhotoHint, Text::new(""), thin(&font, 26.0), TextColor(white(0.0)), Node { margin: UiRect::left(Val::Px(26.0 * TRACK)), ..default() }));
                });
        }
        for (_, mut colour, mut shadow) in &mut hints {
            fade(&mut colour, &mut shadow, 0.0);
        }
        if flashes.is_empty() {
            commands.spawn((
                Hud,
                PhotoFlash,
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                BackgroundColor(Color::NONE),
                GlobalZIndex(20),
            ));
        }
        if !(controls.photo || test_enter) {
            return;
        }
        photo.on = true;
        photo.since = 0.0;
        photo.flash = 0.0;
        photo.shots = 0;
        photo.offset = c.translation - b.translation;
        photo.turn = c.rotation;
        photo.fov = match projection.as_ref() {
            Projection::Perspective(p) => p.fov,
            _ => 1.0,
        };
        // (the buttons of the pad last used, or the keys)
        let words = if controls.pad_last {
            let (shoot, back) = if controls.playstation { ("CROSS", "CIRCLE") } else { ("A", "B") };
            format!("{shoot}   PICTURE        {back}   BACK")
        } else {
            "SPACE   PICTURE        ESC   BACK".to_string()
        };
        for (mut text, _, _) in &mut hints {
            text.0 = words.clone();
        }
        world_time.pause();
        for mut v in &mut huds {
            *v = Visibility::Hidden;
        }
        if test_enter {
            let round = Quat::from_rotation_y(2.2);
            photo.offset = round * photo.offset * 2.4 + Vec3::Y * 0.5;
            photo.turn = round * photo.turn;
            photo.fov = 0.75;
        }
        return;
    }
    photo.since += dt;
    let leave = controls.back || controls.photo || keys.just_pressed(KeyCode::Escape);
    if leave {
        photo.on = false;
        photo.left = true;
        world_time.unpause();
        for mut v in &mut huds {
            *v = Visibility::Inherited;
        }
        for mut flash in &mut flashes {
            flash.0 = Color::NONE;
        }
        return;
    }
    let held = |k: KeyCode| keys.pressed(k) as i32 as f32;
    // Round the bird: the camera and its view turn together, so the bird stays where it is
    // in the frame
    let yaw = -controls.free_look.x * 1.6 * dt - motion.delta.x * 0.004;
    let pitch = -controls.free_look.y * 1.2 * dt + motion.delta.y * 0.004;
    let round = Quat::from_rotation_y(yaw);
    photo.offset = round * photo.offset;
    photo.turn = round * photo.turn;
    let over = Quat::from_axis_angle(photo.turn * Vec3::X, pitch);
    if ((over * photo.turn) * Vec3::NEG_Z).y.abs() < 0.97 {
        photo.offset = over * photo.offset;
        photo.turn = over * photo.turn;
    }
    // Moved: faster the further it is from the bird
    let speed = (photo.offset.length() * 0.9).clamp(0.6, 16.0);
    let rise = controls.pad[Pad::R1 as usize] - controls.pad[Pad::L1 as usize] + held(KeyCode::KeyE) - held(KeyCode::KeyQ);
    let step = photo.turn * Vec3::new(controls.free_move.x, 0.0, -controls.free_move.y) + Vec3::Y * rise;
    photo.offset += step * speed * dt;
    let far = photo.offset.length();
    if far > PHOTO_REACH {
        photo.offset *= PHOTO_REACH / far;
    } else if far < 0.3 {
        photo.offset = photo.offset.normalize_or(Vec3::Z) * 0.3;
    }
    let zoom = controls.pad[Pad::R2 as usize] - controls.pad[Pad::L2 as usize] + held(KeyCode::KeyX) - held(KeyCode::KeyZ);
    photo.fov = (photo.fov * (-zoom * 0.9 * dt).exp()).clamp(0.2, 1.75);
    let mut eye = b.translation + photo.offset;
    if let Some(island) = island.as_ref() {
        let land = Land::new(island, &origin);
        eye.y = eye.y.max(land.ground(eye.x, eye.z).max(0.0) + 0.4);
        photo.offset = eye - b.translation;
    }
    c.translation = eye;
    c.rotation = photo.turn;
    if let Projection::Perspective(p) = projection.as_mut() {
        p.fov = photo.fov;
    }
    // A picture: of the window as it is drawn (the interface is hidden), then a short flash
    let test_shot = test > 0.0 && env_or("GAME_PHOTO_SHOT", 0u8) != 0 && photo.since >= 1.0 && photo.since - dt < 1.0;
    if (controls.confirm || keys.just_pressed(KeyCode::Space) || test_shot) && photo.flash <= 0.0 {
        let path = photo_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        info!("Photo: {}", path.display());
        commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(path));
        photo.shots = 3;
    }
    if photo.shots > 0 {
        // (the flash starts when the picture's own frame is past)
        photo.shots -= 1;
        if photo.shots == 0 {
            photo.flash = 1.0;
        }
    } else {
        photo.flash = (photo.flash - dt / 0.35).max(0.0);
    }
    for mut flash in &mut flashes {
        set_colour(&mut flash.0, white(0.3 * photo.flash));
    }
    // (shown for four seconds, never once a picture has been asked for)
    let shown = if photo.shots > 0 || photo.flash > 0.0 { 0.0 } else { (1.0 - (photo.since - 3.2) / 0.8).clamp(0.0, 1.0) * (photo.since / 0.3).min(1.0) };
    for (_, mut colour, mut shadow) in &mut hints {
        fade(&mut colour, &mut shadow, 0.8 * shown);
    }
}

/// Leaving the flight: the photo mode is not left on, nor the world's time stopped.
pub(super) fn photo_off(mut photo: ResMut<PhotoMode>, mut world_time: ResMut<Time<Virtual>>) {
    if photo.on {
        photo.on = false;
        world_time.unpause();
    }
}
