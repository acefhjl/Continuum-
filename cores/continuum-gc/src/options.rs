//! Continuum GC's core options (libretro SET_CORE_OPTIONS_V2, with the plain SET_VARIABLES list
//! for older frontends), keyed `cgc_` (.kiro/notes/docs/CORE_OPTIONS_STANDARD.md).

use std::ffi::{c_char, c_void, CStr};

type EnvFn = unsafe extern "C" fn(u32, *mut c_void) -> bool;

const ENV_GET_VARIABLE: u32 = 15;
const ENV_SET_VARIABLES: u32 = 16;
const ENV_GET_VARIABLE_UPDATE: u32 = 17;
const ENV_SET_CORE_OPTIONS_V2: u32 = 67;

#[repr(C)]
#[derive(Clone, Copy)]
struct OptValue {
    value: *const c_char,
    label: *const c_char,
}

#[repr(C)]
struct OptCategory {
    key: *const c_char,
    desc: *const c_char,
    info: *const c_char,
}

#[repr(C)]
struct OptDefinition {
    key: *const c_char,
    desc: *const c_char,
    desc_categorized: *const c_char,
    info: *const c_char,
    info_categorized: *const c_char,
    category_key: *const c_char,
    values: [OptValue; 128],
    default_value: *const c_char,
}

#[repr(C)]
struct OptionsV2 {
    categories: *const OptCategory,
    definitions: *const OptDefinition,
}

#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

const NULL_VALUE: OptValue = OptValue { value: std::ptr::null(), label: std::ptr::null() };

/// The speed read-out (performance): how fast the game runs and what takes the time, drawn in
/// the corner of the picture.
pub const SPEED_READOUT: &CStr = c"cgc_speed_readout";

/// Which part of the phone draws the pictures: the graphics chip (gx/gpu) or the processor's
/// cores (gx/draw.rs), read when a game starts.
pub const DRAWING: &CStr = c"cgc_drawing";

/// How many times the console's own size pictures are drawn at, each way; read when a game starts.
pub const SHARPNESS: &CStr = c"cgc_sharpness";
/// The shape of the screen, and what fills a wide one; read when a game starts.
pub const SCREEN_SHAPE: &CStr = c"cgc_screen_shape";
/// What becomes of flat drawing (menus, text) when the 3D view is widened.
pub const WIDE_MENUS: &CStr = c"cgc_wide_menus";
/// The console's anti-aliasing, for the games that use it.
pub const SMOOTH_EDGES: &CStr = c"cgc_smooth_edges";
/// The softening most games ask for on the way to the TV (the copy filter).
pub const SOFT_PICTURE: &CStr = c"cgc_soft_picture";
/// Colours as the console kept them (with its dot pattern), or whole.
pub const COLORS: &CStr = c"cgc_colors";

/// The card capacities in slots A and B, read when a game starts. Slot A keeps the existing
/// 251-block default; slot B stays empty until the player chooses a card for it.
pub const MEMORY_CARD_A: &CStr = c"cgc_memory_card_a";
pub const MEMORY_CARD_B: &CStr = c"cgc_memory_card_b";

/// (category, key, label, info, values, default)
type Spec = (&'static CStr, &'static CStr, &'static CStr, &'static CStr, &'static [(&'static CStr, &'static CStr)], &'static CStr);

const SPECS: &[Spec] = &[
    (
        c"picture",
        SHARPNESS,
        c"Sharpness",
        c"Draws the game with more pixels than a GameCube did. Sharper, but much more work for the phone: if the game slows down, go lower. Applies when the game next starts.",
        &[(c"1", c"Original"), (c"2", c"2x"), (c"3", c"3x"), (c"4", c"4x")],
        c"1",
    ),
    (
        c"picture",
        SCREEN_SHAPE,
        c"Screen shape",
        c"4:3 is how GameCube games were made. If the game has its own widescreen setting, turn that on and pick 16:9. Wider view shows more at the sides in any 3D game, though things may pop in at the edges. Applies when the game next starts.",
        &[(c"4:3", c"4:3"), (c"16:9", c"16:9 (game's own widescreen)"), (c"wider", c"16:9 (wider view)")],
        c"4:3",
    ),
    (
        c"picture",
        WIDE_MENUS,
        c"Menus in the wider view",
        c"Stretched fills the whole screen. Right shape keeps menus and text looking normal, but leaves the sides empty. Applies right away.",
        &[(c"stretched", c"Stretched"), (c"right", c"Right shape")],
        c"stretched",
    ),
    (
        c"picture",
        SMOOTH_EDGES,
        c"Smooth edges",
        c"Some games smooth their jagged edges, like on a real GameCube. Off is faster in those games. Applies right away.",
        &[(c"on", c"When the game asks"), (c"off", c"Off")],
        c"on",
    ),
    (
        c"picture",
        SOFT_PICTURE,
        c"Soft picture",
        c"Most games blur the picture a little so old TVs didn't flicker. Off is crisper. Applies right away.",
        &[(c"on", c"When the game asks"), (c"off", c"Off")],
        c"on",
    ),
    (
        c"picture",
        COLORS,
        c"Colors",
        c"Many games mixed colors with a fine dot pattern. Full shows smooth colors instead. Applies right away.",
        &[(c"original", c"Original"), (c"full", c"Full")],
        c"original",
    ),
    (
        c"performance",
        SPEED_READOUT,
        c"Speed read-out",
        c"Shows how fast the game runs, and what takes the time, in the corner. Applies right away.",
        &[(c"off", c"Off"), (c"on", c"On")],
        c"off",
    ),
    (
        c"performance",
        DRAWING,
        c"Drawing",
        c"Which part of the phone draws the game's pictures. The graphics chip is much faster; the processor is the original drawer, slower. If the graphics chip cannot be used, the processor draws. Applies when the game next starts.",
        &[(c"gpu", c"Graphics chip"), (c"cpu", c"Processor")],
        c"gpu",
    ),
    (
        c"system",
        MEMORY_CARD_A,
        c"Memory card A",
        c"The card in slot A. Its in-game saves stay in the usual .srm file. Applies when the game next starts.",
        &[(c"59", c"59 blocks (512 KB)"), (c"251", c"251 blocks (2 MB)"), (c"1019", c"1019 blocks (8 MB)")],
        c"251",
    ),
    (
        c"system",
        MEMORY_CARD_B,
        c"Memory card B",
        c"An optional second card. It is saved separately from card A. Applies when the game next starts.",
        &[
            (c"empty", c"Empty"),
            (c"59", c"59 blocks (512 KB)"),
            (c"251", c"251 blocks (2 MB)"),
            (c"1019", c"1019 blocks (8 MB)"),
        ],
        c"empty",
    ),
];

const CATEGORIES: &[(&CStr, &CStr, &CStr)] = &[
    (c"picture", c"Picture", c"How the game looks."),
    (c"performance", c"Performance", c"How fast the game runs."),
    (c"system", c"System", c"The console and its memory cards."),
];

/// Declares the options to the frontend. Called from retro_set_environment.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn declare(env: EnvFn) {
    // Built once and leaked: the frontend may keep the pointers.
    let defs: &'static mut Vec<OptDefinition> = Box::leak(Box::new(Vec::new()));
    for (cat, key, desc, info, values, default) in SPECS {
        let mut vals = [NULL_VALUE; 128];
        for (i, (v, l)) in values.iter().enumerate() {
            vals[i] = OptValue { value: v.as_ptr(), label: l.as_ptr() };
        }
        defs.push(OptDefinition {
            key: key.as_ptr(),
            desc: desc.as_ptr(),
            desc_categorized: desc.as_ptr(),
            info: info.as_ptr(),
            info_categorized: info.as_ptr(),
            category_key: cat.as_ptr(),
            values: vals,
            default_value: default.as_ptr(),
        });
    }
    defs.push(OptDefinition {
        key: std::ptr::null(),
        desc: std::ptr::null(),
        desc_categorized: std::ptr::null(),
        info: std::ptr::null(),
        info_categorized: std::ptr::null(),
        category_key: std::ptr::null(),
        values: [NULL_VALUE; 128],
        default_value: std::ptr::null(),
    });
    let cats: &'static mut Vec<OptCategory> = Box::leak(Box::new(Vec::new()));
    for (k, d, i) in CATEGORIES {
        cats.push(OptCategory { key: k.as_ptr(), desc: d.as_ptr(), info: i.as_ptr() });
    }
    cats.push(OptCategory { key: std::ptr::null(), desc: std::ptr::null(), info: std::ptr::null() });
    let mut opts = OptionsV2 { categories: cats.as_ptr(), definitions: defs.as_ptr() };
    if env(ENV_SET_CORE_OPTIONS_V2, &mut opts as *mut OptionsV2 as *mut c_void) {
        return;
    }
    // Older frontends: "Label; default|other|...".
    let texts: &'static mut Vec<std::ffi::CString> = Box::leak(Box::new(Vec::new()));
    let vars: &'static mut Vec<Variable> = Box::leak(Box::new(Vec::new()));
    for (_, key, desc, _, values, default) in SPECS {
        let mut list = vec![default.to_string_lossy().into_owned()];
        for (v, _) in values.iter() {
            if v != default {
                list.push(v.to_string_lossy().into_owned());
            }
        }
        texts.push(std::ffi::CString::new(format!("{}; {}", desc.to_string_lossy(), list.join("|"))).unwrap_or_default());
        vars.push(Variable { key: key.as_ptr(), value: texts.last().map_or(std::ptr::null(), |t| t.as_ptr()) });
    }
    vars.push(Variable { key: std::ptr::null(), value: std::ptr::null() });
    env(ENV_SET_VARIABLES, vars.as_mut_ptr() as *mut c_void);
}

/// An option's value, from the frontend.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn get(env: EnvFn, key: &CStr) -> Option<String> {
    let mut var = Variable { key: key.as_ptr(), value: std::ptr::null() };
    if env(ENV_GET_VARIABLE, &mut var as *mut Variable as *mut c_void) && !var.value.is_null() {
        Some(CStr::from_ptr(var.value).to_string_lossy().into_owned())
    } else {
        None
    }
}

/// Whether the player changed an option since the last look.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn changed(env: EnvFn) -> bool {
    let mut updated = false;
    env(ENV_GET_VARIABLE_UPDATE, &mut updated as *mut bool as *mut c_void) && updated
}

/// Whether the speed read-out is on.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn speed_readout(env: EnvFn) -> bool {
    get(env, SPEED_READOUT).is_some_and(|v| v == "on")
}

/// Whether the graphics chip should draw (the default), rather than the processor.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn gpu_drawing(env: EnvFn) -> bool {
    get(env, DRAWING).is_none_or(|v| v != "cpu")
}

/// How many times the console's size to draw at.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn sharpness(env: EnvFn) -> usize {
    get(env, SHARPNESS).and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, crate::gx::MAX_SCALE)
}

/// Whether the screen is 16:9, and whether 3D scenes are widened to fill it.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn screen_shape(env: EnvFn) -> (bool, bool) {
    match get(env, SCREEN_SHAPE).as_deref() {
        Some("16:9") => (true, false),
        Some("wider") => (true, true),
        _ => (false, false),
    }
}

/// The picture settings that apply right away; `wider`: 3D scenes are widened (`screen_shape`).
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn look(env: EnvFn, wider: bool) -> crate::gx::Look {
    let is = |key, value| get(env, key).is_some_and(|v| v == value);
    // 4:3 out of 16:9.
    let squeeze = |on| if on { 0.75 } else { 1.0 };
    crate::gx::Look {
        antialias: !is(SMOOTH_EDGES, "off"),
        deflicker: !is(SOFT_PICTURE, "off"),
        full_color: is(COLORS, "full"),
        squeeze_3d: squeeze(wider),
        squeeze_2d: squeeze(wider && is(WIDE_MENUS, "right")),
    }
}

/// The cards to put in slots A and B for the next game.
///
/// # Safety
/// `env` must be the frontend's environment callback.
pub unsafe fn memory_cards(env: EnvFn) -> [Option<crate::memcard::CardSize>; 2] {
    use crate::memcard::CardSize;
    let chosen = |value: Option<String>, default| match value.as_deref() {
        Some("59") => Some(CardSize::Blocks59),
        Some("251") => Some(CardSize::Blocks251),
        Some("1019") => Some(CardSize::Blocks1019),
        Some("empty") => None,
        _ => default,
    };
    [
        chosen(get(env, MEMORY_CARD_A), Some(CardSize::Blocks251)),
        chosen(get(env, MEMORY_CARD_B), None),
    ]
}
