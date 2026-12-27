//! The GPU drawer against the CPU drawer, on whatever Vulkan this machine has (SwiftShader on the
//! Linux test machine: VK_ICD_FILENAMES pointing at its vk_swiftshader_icd.json, LD_LIBRARY_PATH
//! at its libvulkan.so.1). Without Vulkan the drawing tests say so and pass.

#[path = "../src/gx/gpu/shader_build.rs"]
mod shader_build;
#[path = "../src/gx/gpu/test_vulkan.rs"]
mod test_vulkan;

use continuum_gc::gx::gpu::{picture_check, GpuDrawer};
use test_vulkan::vulkan;

/// Development: which random primitives the two drawers draw differently, one at a time
/// (cargo test --release --test gpu each -- --ignored --nocapture).
#[test]
#[ignore]
fn each_primitive() {
    let Some(vk) = vulkan() else { return };
    // SAFETY: live handles, outliving the drawer.
    let mut g = unsafe { GpuDrawer::new(&vk.handles) }.expect("GPU drawer");
    let seed: u64 = std::env::var("GPU_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    for (i, c, text) in continuum_gc::gx::gpu::picture_check_each(&mut g, 0x5EED_0000 + seed, 120).unwrap() {
        eprintln!("primitive {i}: {c}\n    {text}");
    }
}

/// Development: where a run of random primitives starts to come out differently (GPU_SEED).
#[test]
#[ignore]
fn first_difference() {
    let Some(vk) = vulkan() else { return };
    // SAFETY: live handles, outliving the drawer.
    let mut g = unsafe { GpuDrawer::new(&vk.handles) }.expect("GPU drawer");
    let seed: u64 = std::env::var("GPU_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut last = 0;
    for n in 1..=120 {
        let c = picture_check(&mut g, 0x5EED_0000 + seed, n).unwrap();
        if c.differ_4 > last + 100 {
            eprintln!("primitive {}: {c}", n - 1);
        }
        last = c.differ_4;
    }
}

#[test]
fn the_kernels_in_the_core_are_the_ones_in_draw_wgsl() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/gx/gpu");
    let wgsl = std::fs::read_to_string(format!("{dir}/draw.wgsl")).unwrap();
    let spv = shader_build::compile(&wgsl).unwrap();
    let embedded = std::fs::read(format!("{dir}/draw.spv")).unwrap();
    assert!(spv == embedded, "src/gx/gpu/draw.spv is out of date: cargo run --example shaders");
}

/// What the drawers count for the program is the same but for the odd pixel: pixels into and out
/// of the depth tests and into blending, and the box around what was drawn.
fn seen_the_same(c: &continuum_gc::gx::gpu::Comparison, what: &str) {
    let (a, b) = (&c.cpu_seen, &c.gpu_seen);
    for k in 0..5 {
        assert!(a.stages[k].abs_diff(b.stages[k]) * 1000 <= a.stages[k].max(1000), "{what}: {a:?} on the processor, {b:?}");
        let (p, q) = (a.bbox[k.min(3)], b.bbox[k.min(3)]);
        assert!(p.abs_diff(q) <= 1, "{what}: {a:?} on the processor, {b:?}");
    }
}

/// The sharper picture sizes: the same work over a bigger EFB (its rows, its planes of samples
/// and its depths are elsewhere in memory) comes out the same.
#[test]
fn the_gpu_draws_the_same_at_every_size() {
    let Some(vk) = vulkan() else {
        eprintln!("no Vulkan on this machine: GPU drawer not tested");
        return;
    };
    for scale in 2..=continuum_gc::gx::MAX_SCALE {
        // SAFETY: live handles, outliving the drawer.
        let mut g = unsafe { GpuDrawer::with_scale(&vk.handles, scale) }.expect("GPU drawer");
        let c = picture_check(&mut g, 0x517E_0000 + scale as u64, 120).expect("drawn");
        eprintln!("{scale} times: {c}");
        assert!(c.differ_4 * 1000 < c.pixels / (scale * scale), "{scale} times: {c}");
        seen_the_same(&c, &format!("{scale} times"));
    }
}

/// Random primitives over every combiner, texture, depth, blending and format setting, drawn by
/// both drawers from the same random EFB: the same pixels drawn, and the colours the same but
/// for floating-point rounding (a colour one apart where an interpolated value sits on a
/// boundary, now and then a neighbouring texel).
#[test]
fn the_gpu_draws_what_the_cpu_draws() {
    let Some(vk) = vulkan() else {
        eprintln!("no Vulkan on this machine: GPU drawer not tested");
        return;
    };
    // SAFETY: live handles, outliving the drawer.
    let mut g = unsafe { GpuDrawer::new(&vk.handles) }.expect("GPU drawer");
    eprintln!("device: {}", g.device_name);
    let seeds: u64 = std::env::var("GPU_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let (mut px, mut differ, mut differ_4, mut depth) = (0usize, 0usize, 0usize, 0usize);
    for seed in 0..seeds {
        let c = picture_check(&mut g, 0x5EED_0000 + seed, 120).expect("drawn");
        eprintln!("seed {seed}: {c}");
        let drawn_apart = c.gpu_drawn.abs_diff(c.cpu_drawn);
        assert!(drawn_apart * 1000 <= c.cpu_drawn, "seed {seed}: {} pixels drawn, {} on the processor", c.gpu_drawn, c.cpu_drawn);
        seen_the_same(&c, &format!("seed {seed}"));
        px += c.pixels;
        differ += c.differ;
        differ_4 += c.differ_4;
        depth += c.depth_differ;
    }
    eprintln!("all: {differ} of {px} differ, {differ_4} by more than 4, {depth} depths");
    assert!(differ_4 * 1000 < px, "too many pixels differ by more than 4: {differ_4} of {px}");
}

/// Triangles reaching thousands of pixels off the screen: the GPU drawer cuts them down to a box
/// around the screen first (its edge arithmetic is 32-bit); the same pixels are drawn.
#[test]
fn far_off_screen_triangles_draw_the_same() {
    let Some(vk) = vulkan() else {
        eprintln!("no Vulkan on this machine: GPU drawer not tested");
        return;
    };
    // SAFETY: live handles, outliving the drawer.
    let mut g = unsafe { GpuDrawer::new(&vk.handles) }.expect("GPU drawer");
    for seed in 0..3 {
        let c = continuum_gc::gx::gpu::picture_check_with(&mut g, 0xFA2_0000 + seed, 40, true).expect("drawn");
        eprintln!("far seed {seed}: {c}");
        assert!(c.differ_4 * 1000 < c.pixels, "far seed {seed}: {c}");
        assert!(c.gpu_drawn.abs_diff(c.cpu_drawn) * 1000 <= c.cpu_drawn, "far seed {seed}: {c}");
    }
}
