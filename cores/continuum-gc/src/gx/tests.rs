//! What a program sees of the drawing features, through the commands it would send: the bounding
//! box and pixel counters, 16-bit depth, lines and points that reach into their texture, fog
//! range, anti-aliasing and its copy filter, the dot pattern, and the sharper picture sizes.

use super::*;

const W: usize = EFB_WIDTH;

struct Rig {
    gx: Gx,
    mem1: Vec<u8>,
}

impl Rig {
    /// An orthographic screen in pixels (x right, y down), one combiner stage passing the vertex
    /// colour, positions and colours sent directly, depth test off, an empty EFB.
    fn new() -> Rig {
        let mut r = Rig { gx: Gx::new(), mem1: vec![0; 24 << 20] };
        // Position x, y, z as floats, one RGBA8 colour, coordinate 0 s, t as floats.
        r.cp(0x50, (1 << 9) | (1 << 13));
        r.cp(0x60, 1);
        r.cp(0x70, 1 | (4 << 1) | (1 << 13) | (5 << 14) | (1 << 21) | (4 << 22));
        // Position matrix 0 and texture matrix 60 the identity.
        r.cp(0x30, 60 << 6);
        r.xf(0x1018, &[60 << 6]);
        r.xf(0, &[1f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0].map(f32::to_bits));
        r.xf(240, &[1f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0].map(f32::to_bits));
        // Orthographic: clip x = x / 320 - 1, y = 1 - y / 264, z = z (-1 to 0).
        r.xf(0x1020, &[(1.0f32 / 320.0).to_bits(), (-1f32).to_bits(), (-1.0f32 / 264.0).to_bits(), 1f32.to_bits(), 1f32.to_bits(), 0, 1]);
        // The viewport is the whole EFB; the hardware's 342 is taken off by the scissor offset.
        r.xf(0x101A, &[320f32, -264.0, 16_777_215.0, 320.0 + 342.0, 264.0 + 342.0, 16_777_215.0].map(f32::to_bits));
        r.bp(0x20, (342 << 12) | 342);
        r.bp(0x21, ((342 + 639) << 12) | (342 + 527));
        r.bp(0x59, 171 | (171 << 10));
        // One colour channel straight from the vertex, one texture coordinate.
        r.xf(0x1009, &[1]);
        r.xf(0x100E, &[1, 0, 1, 0]);
        r.xf(0x103F, &[1]);
        r.xf(0x1040, &[5 << 7]);
        r.bp(0x00, 1 | (1 << 4));
        r.stage(false);
        // Swap table 0: colours as they are.
        r.bp(0xF6, 1 << 2);
        r.bp(0xF7, 2 | (3 << 2));
        r.bp(0xF3, (7 << 16) | (7 << 19));
        r.bp(0x40, 0);
        r.bp(0x41, 0x18);
        r.bp(0x43, 0);
        r.bp(0x53, 0x59_5000 & 0xFF_FFFF);
        r.bp(0x54, 0x15);
        r
    }

    fn send(&mut self, bytes: &[u8]) {
        let mut mem2 = Vec::new();
        let mut ram = Ram { mem1: &mut self.mem1, mem2: &mut mem2 };
        assert_eq!(self.gx.parse(&mut ram, bytes, 0), bytes.len());
    }
    fn bp(&mut self, reg: u8, v: u32) {
        let b = v.to_be_bytes();
        self.send(&[0x61, reg, b[1], b[2], b[3]]);
    }
    fn cp(&mut self, reg: u8, v: u32) {
        let mut b = vec![0x08, reg];
        b.extend(v.to_be_bytes());
        self.send(&b);
    }
    fn xf(&mut self, addr: u16, v: &[u32]) {
        let mut b = vec![0x10];
        b.extend((((v.len() as u32 - 1) << 16) | addr as u32).to_be_bytes());
        v.iter().for_each(|x| b.extend(x.to_be_bytes()));
        self.send(&b);
    }
    /// The combiner stage: the vertex colour, or texture 0 at coordinate 0.
    fn stage(&mut self, texture: bool) {
        self.bp(0x28, if texture { (1 << 6) | (7 << 7) } else { 0 });
        // d = the texture (8) or the vertex colour (10); alpha the same (4, 5).
        self.bp(0xC0, (1 << 19) | (15 << 12) | (15 << 8) | (15 << 4) | if texture { 8 } else { 10 });
        self.bp(0xC1, (1 << 19) | (7 << 13) | (7 << 10) | (7 << 7) | (if texture { 4 } else { 5 } << 4));
    }
    /// A primitive: x, y, z, colour, s, t per vertex.
    fn draw(&mut self, op: u8, v: &[(f32, f32, f32, u32, f32, f32)]) {
        let mut b = vec![op];
        b.extend((v.len() as u16).to_be_bytes());
        for (x, y, z, c, s, t) in v {
            [x, y, z].iter().for_each(|f| b.extend(f.to_be_bytes()));
            b.extend(c.to_be_bytes());
            [s, t].iter().for_each(|f| b.extend(f.to_be_bytes()));
        }
        self.send(&b);
        self.gx.sync();
    }
    fn quad(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, z: f32, c: u32) {
        self.draw(0x80, &[(x0, y0, z, c, 0.0, 0.0), (x1, y0, z, c, 1.0, 0.0), (x1, y1, z, c, 1.0, 1.0), (x0, y1, z, c, 0.0, 1.0)]);
    }
    fn at(&self, x: usize, y: usize) -> u32 {
        self.gx.efb_color[y * self.gx.efb_color.width() + x]
    }
    /// An 8x8 RGBA texture whose red is 16 * its column and green 16 * its row, as map 0.
    fn texture(&mut self) {
        for y in 0..8usize {
            for x in 0..8 {
                let block = 0x10_0000 + ((y / 4) * 2 + x / 4) * 64;
                let o = ((y % 4) * 4 + x % 4) * 2;
                self.mem1[block + o] = 255;
                self.mem1[block + o + 1] = 16 * x as u8;
                self.mem1[block + 32 + o] = 16 * y as u8;
            }
        }
        self.bp(0x80, 0);
        self.bp(0x84, 0);
        self.bp(0x88, 7 | (7 << 10) | (6 << 20));
        self.bp(0x94, 0x10_0000 >> 5);
        self.bp(0x66, 0);
        self.coordinate_size(0);
    }
    fn coordinate_size(&mut self, reach: u32) {
        self.bp(0x30, 7 | reach);
        self.bp(0x31, 7);
    }
    fn copy_texture(&mut self, x: u32, y: u32, w: u32, h: u32, fmt: u32, dest: u32, row_bytes: u32) {
        self.bp(0x49, x | (y << 10));
        self.bp(0x4A, (w - 1) | ((h - 1) << 10));
        self.bp(0x4B, dest >> 5);
        self.bp(0x4D, row_bytes >> 5);
        self.bp(0x52, ((fmt & 7) << 4) | (fmt & 8) | 3);
    }
}

const RED: u32 = 0xFF00_00FF;
const GREEN: u32 = 0x00FF_00FF;

#[test]
fn the_rig_draws_a_quad_where_it_should() {
    let mut r = Rig::new();
    r.quad(10.0, 20.0, 30.0, 25.0, -0.5, RED);
    assert_eq!(r.at(10, 20), RED);
    assert_eq!(r.at(29, 24), RED);
    assert_eq!((r.at(9, 20), r.at(30, 24), r.at(10, 19), r.at(10, 25)), (0, 0, 0, 0));
}

/// The box around what was drawn, in whole 2x2 squares, on both drawers' path (`Seen`) and at a
/// sharper size; pixels that fail the depth or alpha test do not widen it.
#[test]
fn the_bounding_box() {
    for scale in [1, 3] {
        let mut r = Rig::new();
        r.gx.set_scale(scale);
        r.bp(0x55, 0x3FF);
        r.bp(0x56, 0x3FF);
        assert_eq!([0x10, 0x12, 0x14, 0x16].map(|o| r.gx.pe_read(o)), [0x3FF, 0, 0x3FF, 0]);
        r.quad(101.0, 57.0, 140.0, 91.0, -0.5, RED);
        assert_eq!([0x10, 0x12, 0x14, 0x16].map(|o| r.gx.pe_read(o)), [100, 139, 56, 91]);
        r.quad(200.0, 60.0, 203.0, 62.0, -0.5, RED);
        assert_eq!([0x10, 0x12, 0x14, 0x16].map(|o| r.gx.pe_read(o)), [100, 203, 56, 91]);
        // Never drawn: alpha test "never".
        r.bp(0xF3, 0);
        r.quad(0.0, 0.0, 640.0, 528.0, -0.5, RED);
        assert_eq!([0x10, 0x12, 0x14, 0x16].map(|o| r.gx.pe_read(o)), [100, 203, 56, 91]);
        r.bp(0x55, 0x3FF);
        r.bp(0x56, 0x3FF);
        assert_eq!([0x10, 0x12, 0x14, 0x16].map(|o| r.gx.pe_read(o)), [0x3FF, 0, 0x3FF, 0]);
    }
}

/// The pixel counters, in squares of four: into and out of the depth test in use, into blending.
#[test]
fn the_pixel_counters() {
    for scale in [1, 2] {
        let mut r = Rig::new();
        r.gx.set_scale(scale);
        // Depth test "less", written, before the texture.
        r.bp(0x40, 1 | (1 << 1) | 0x10);
        r.bp(0x43, 0x40);
        let read = |r: &mut Rig, o: u32| ((r.gx.pe_read(o + 2) as u32) << 16) | r.gx.pe_read(o) as u32;
        r.quad(0.0, 0.0, 100.0, 40.0, -0.5, RED);
        assert_eq!([0x18, 0x1C, 0x20, 0x24, 0x28].map(|o| read(&mut r, o)), [1000, 1000, 0, 0, 1000]);
        // Behind it over half.
        r.bp(0x43, 0);
        r.quad(50.0, 0.0, 150.0, 40.0, -0.25, GREEN);
        assert_eq!([0x18, 0x1C, 0x20, 0x24, 0x28].map(|o| read(&mut r, o)), [1000, 1000, 1000, 500, 1500]);
        r.bp(0x57, 0xAAA);
        assert_eq!([0x18, 0x1C, 0x20, 0x24, 0x28].map(|o| read(&mut r, o)), [0; 5]);
    }
}

/// 16-bit depth: every kind keeps order, keeps what it stored, and spends its precision where its
/// name says.
#[test]
fn sixteen_bit_depth() {
    for kind in 0..4u8 {
        let mut last = 0;
        for z in (0..0x100_0000u32).step_by(977).chain([0xFF_FFFF]) {
            let v = squeeze_z(z, kind);
            assert!(v <= 0xFFFF && v >= last, "kind {kind} z {z:X}: {v:X} after {last:X}");
            last = v;
            let back = unsqueeze_z(v, kind);
            assert!(back <= z, "kind {kind} z {z:X} came back as {back:X}");
            assert_eq!(squeeze_z(back, kind), v, "kind {kind} z {z:X}");
        }
    }
    let error = |z: u32, kind| z - unsqueeze_z(squeeze_z(z, kind), kind);
    assert_eq!(error(0xFF_FFFF, 0), 0xFF);
    assert!(error(0xFF_FFFF, 1) < 0x100 && error(0xFF_FFFF, 2) < 16 && error(0xFF_FFFF, 3) == 0);
    assert!(error(0x12_3456, 3) > error(0x12_3456, 1));

    // Two depths the format cannot tell apart are equal to the depth test, and a program reading
    // the depth sees the 16 bits.
    let mut r = Rig::new();
    r.bp(0x43, 2);
    r.bp(0x40, 1 | (7 << 1) | 0x10);
    r.quad(0.0, 0.0, 8.0, 8.0, -0.5, RED);
    assert_eq!(r.gx.efb_peek(1 << 22), 0x7FFF);
    r.bp(0x40, 1 | (2 << 1) | 0x10);
    r.quad(0.0, 0.0, 8.0, 8.0, -0.500005, GREEN);
    assert_eq!(r.at(3, 3) >> 16, 0x00FF);
}

/// A thick line's far side and a point's far corner show the texture further along, as far as
/// the register says, for the coordinates that ask for it.
#[test]
fn lines_and_points_reach_into_their_texture() {
    for scale in [1, 2] {
        let mut r = Rig::new();
        r.gx.set_scale(scale);
        r.texture();
        r.stage(true);
        let at = |r: &Rig, x: usize, y: usize| r.at(x * scale, y * scale);
        // A point 16 pixels wide reaching across the whole texture (code 5): all of it is shown.
        r.bp(0x22, (96 << 8) | (5 << 19) | 6);
        r.coordinate_size(1 << 19);
        r.draw(0xB8, &[(108.0, 58.0, -0.5, 0, 0.0, 0.0)]);
        for (x, y) in [(0usize, 0usize), (5, 0), (15, 3), (8, 15)] {
            let (s, t) = (x as u32 / 2 * 16, y as u32 / 2 * 16);
            assert_eq!(at(&r, 100 + x, 50 + y), (s << 24) | (t << 16) | 0xFF, "point at {x}, {y}, scale {scale}");
        }
        // Without it the point is the one texel.
        r.coordinate_size(0);
        r.draw(0xB8, &[(108.0, 58.0, -0.5, 0, 0.0, 0.0)]);
        assert_eq!(at(&r, 115, 65), 0xFF);
        // A line 8 pixels thick, reaching half the texture along s on its lower side.
        r.bp(0x22, (4 << 16) | 48);
        r.coordinate_size(1 << 18);
        r.draw(0xA8, &[(10.0, 204.0, -0.5, 0, 0.0, 0.0), (50.0, 204.0, -0.5, 0, 0.0, 0.0)]);
        assert_eq!(at(&r, 30, 200) >> 24, 0);
        assert_eq!(at(&r, 30, 207) >> 24, 3 * 16);
        assert_eq!((at(&r, 30, 199), at(&r, 30, 208)), (0, 0));
    }
}

/// Fog range: the same depth is foggier away from the middle column.
#[test]
fn fog_is_thicker_toward_the_sides() {
    let mut r = Rig::new();
    // Orthographic linear fog, a = 1, c = 0, white.
    let float = |v: f32| {
        let b = v.to_bits();
        ((b >> 12) & 0x8_0000) | ((b >> 12) & 0x7_FFFF)
    };
    r.bp(0xEE, float(1.0));
    r.bp(0xF1, (2 << 21) | (1 << 20));
    r.bp(0xF2, 0xFF_FFFF);
    r.quad(0.0, 0.0, 640.0, 1.0, -0.5, 0x0000_00FF);
    let (middle, side) = (r.at(320, 0) >> 24, r.at(2, 0) >> 24);
    assert!((126..=129).contains(&middle) && middle == side, "{middle} {side}");
    for k in 0..5u32 {
        r.bp(0xE9 + k as u8, ((256 + (2 * k + 2) * 16) << 12) | (256 + (2 * k + 1) * 16));
    }
    r.bp(0xE8, 0x400 | (342 + 320));
    r.quad(0.0, 0.0, 640.0, 1.0, -0.5, 0x0000_00FF);
    let (middle, side) = (r.at(320, 0) >> 24, r.at(2, 0) >> 24);
    // 318 pixels out: about 1.62 times as far.
    assert!((126..=130).contains(&middle) && (203..=208).contains(&side), "{middle} {side}");
}

/// Anti-aliasing: a slanted edge's pixels are part covered, the copy mixes their samples, and the
/// player can switch it off.
#[test]
fn anti_aliasing_softens_edges() {
    let edge = |on: bool, scale: usize| {
        let mut r = Rig::new();
        r.gx.look.antialias = on;
        r.gx.set_scale(scale);
        r.bp(0x00, 1 | (1 << 4) | (1 << 9));
        r.bp(0x43, 2);
        // libogc's pattern for interlaced TVs: samples at heights 2, 6 and 10 twelfths.
        for k in 1..5 {
            r.bp(k, 0x3 | (0x2 << 4) | (0x9 << 8) | (0x6 << 12) | (0x3 << 16) | (0xA << 20));
        }
        // The line's own three samples, a third each (21, 22, 21).
        r.bp(0x53, (21 << 12) | (22 << 18));
        r.bp(0x54, 21);
        r.draw(0x90, &[(0.0, 0.0, -0.5, 0xFFFF_FFFF, 0.0, 0.0), (64.0, 0.0, -0.5, 0xFFFF_FFFF, 0.0, 0.0), (0.0, 64.0, -0.5, 0xFFFF_FFFF, 0.0, 0.0)]);
        r.copy_texture(0, 0, 64, 64, 6, 0x20_0000, 64 / 4 * 64);
        // Red of the row at y = 20, from the copied texture.
        (0..64usize)
            .map(|x| {
                let (y, block) = (20usize, 0x20_0000 + (20 / 4 * 16 + x / 4) * 64);
                r.mem1[block + ((y % 4) * 4 + x % 4) * 2 + 1]
            })
            .collect::<Vec<u8>>()
    };
    let soft = edge(true, 1);
    assert_eq!((soft[10], soft[60]), (255, 0));
    let between: Vec<u8> = soft.iter().copied().filter(|v| !matches!(v, 0 | 255)).collect();
    assert!(!between.is_empty() && between.iter().all(|v| (80..=175).contains(v)), "{soft:?}");
    let hard = edge(false, 1);
    assert!(hard.iter().all(|v| matches!(v, 0 | 255)), "{hard:?}");
    assert_eq!((edge(true, 2)[10], edge(true, 2)[60]), (255, 0));
}

/// Colours a stored format cannot hold become a mix of the two nearest, in 2x2 dots; or stay
/// whole when the player wants that.
#[test]
fn the_dot_pattern() {
    let mut r = Rig::new();
    r.bp(0x43, 1);
    r.bp(0x41, 0x18 | 4);
    r.quad(0.0, 0.0, 4.0, 4.0, -0.5, 0x6262_62FF);
    let reds = |r: &Rig| [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| r.at(x, y) >> 24);
    // 98 lies between 97 (24 of 63) and 101 (25): three dots of one and one of the other.
    assert_eq!(reds(&r), [0x61, 0x61, 0x65, 0x61]);
    r.bp(0x41, 0x18);
    r.quad(0.0, 0.0, 4.0, 4.0, -0.5, 0x6262_62FF);
    assert_eq!(reds(&r), [0x61; 4]);
    r.gx.look.full_color = true;
    r.bp(0x41, 0x18 | 4);
    r.quad(0.0, 0.0, 4.0, 4.0, -0.5, 0x6262_62FF);
    assert_eq!(reds(&r), [0x62; 4]);
}

/// Drawn sharper: main memory still gets the console's size, the picture and textures copied from
/// it are kept with more pixels, and stop being used once the program writes over them.
#[test]
fn sharper_pictures_and_copies() {
    let scale = 4;
    let mut r = Rig::new();
    r.gx.set_scale(scale);
    // A triangle whose slanted edge has quarter-pixel steps at 4 times the size.
    let white = 0xFFFF_FFFF;
    r.draw(0x90, &[(0.0, 0.0, -0.5, white, 0.0, 0.0), (32.0, 0.0, -0.5, white, 0.0, 0.0), (0.0, 32.0, -0.5, white, 0.0, 0.0)]);
    assert_eq!(r.at(4 * 16, 4 * 15), white);
    assert_eq!((r.at(4 * 16 + 1, 4 * 15), r.at(4 * 16 + 3, 4 * 15 + 3)), (white, 0));

    // To a texture, then drawn 1:1: as sharp as it was.
    r.copy_texture(0, 0, 32, 32, 6, 0x30_0000, 32 / 4 * 64);
    r.stage(true);
    r.bp(0x80, 0);
    r.bp(0x88, 31 | (31 << 10) | (6 << 20));
    r.bp(0x94, 0x30_0000 >> 5);
    r.bp(0x30, 31);
    r.bp(0x31, 31);
    r.quad(100.0, 100.0, 132.0, 132.0, -0.5, 0);
    let row = |r: &Rig, x: usize, y: usize| (0..32 * scale).map(|k| r.at(x * scale + k, y * scale) >> 24).collect::<Vec<_>>();
    assert_eq!(row(&r, 100, 110), row(&r, 0, 10));
    // The console-sized copy in memory has the edge's pixels averaged.
    let red = |r: &Rig, x: usize, y: usize| r.mem1[0x30_0000 + ((y / 4) * 8 + x / 4) * 64 + ((y % 4) * 4 + x % 4) * 2 + 1];
    assert_eq!((red(&r, 5, 10), red(&r, 30, 10)), (255, 0));
    assert!((64..200).contains(&red(&r, 21, 10)), "{}", red(&r, 21, 10));
    // The program changes the texture in memory: its own bytes are drawn.
    r.mem1[0x30_0000..0x30_0000 + 32 * 32 * 4].fill(0x55);
    r.bp(0x66, 0);
    r.quad(100.0, 100.0, 132.0, 132.0, -0.5, 0);
    assert_eq!(row(&r, 100, 110), vec![0x55; 32 * scale]);

    // To the TV picture: each line is there at 4 times the size while memory holds it.
    r.bp(0x49, 0);
    r.bp(0x4A, 63 | (31 << 10));
    r.bp(0x4B, 0x40_0000 >> 5);
    r.bp(0x4D, 1280 >> 5);
    r.bp(0x52, (1 << 14) | 3);
    let line = r.mem1[0x40_0000 + 10 * 1280..][..128].to_vec();
    let sharp = r.gx.sharp.picture_line(0x40_0000 + 10 * 1280, &line).expect("a sharper line");
    assert_eq!((sharp.width, sharp.scale, sharp.rows.len()), (256, 4, 1024));
    assert_eq!((sharp.rows[4 * 5], sharp.rows[4 * 40]), (0xFF_FFFF, 0));
    assert!(sharp.rows[..256].iter().filter(|p| **p == 0xFF_FFFF).count() % 4 != 0 || sharp.rows[768..].iter().filter(|p| **p == 0xFF_FFFF).count() % 4 != 0);
    let mut changed = line.clone();
    changed[3] ^= 0x40;
    assert!(r.gx.sharp.picture_line(0x40_0000 + 10 * 1280, &changed).is_none());
}

/// The EFB keeps its picture from one size to another, and a save state holds the console's size
/// whatever the picture is drawn at.
#[test]
fn sizes_and_save_states() {
    let mut r = Rig::new();
    r.quad(10.0, 20.0, 30.0, 25.0, -0.5, RED);
    let before = r.gx.efb_color.to_vec();
    let small = bincode::serialize(&r.gx.efb_color).unwrap();
    assert_eq!(small.len(), 8 + 4 * W * EFB_HEIGHT, "older states have this size");
    r.gx.set_scale(3);
    assert_eq!((r.at(30, 60), r.at(89, 74), r.at(90, 74)), (RED, RED, 0));
    assert_eq!(bincode::serialize(&r.gx.efb_color).unwrap(), small);
    r.gx.set_scale(1);
    assert!(r.gx.efb_color[..] == before[..]);
    let back: EfbMem = bincode::deserialize(&small).unwrap();
    assert!(back[..] == before[..]);
}

/// The wider view: 3D scenes are squeezed toward the middle, menus only when the player says so.
#[test]
fn the_wider_view() {
    let mut r = Rig::new();
    r.gx.look.squeeze_3d = 0.75;
    r.quad(0.0, 0.0, 640.0, 4.0, -0.5, RED);
    assert_eq!((r.at(0, 0), r.at(639, 0)), (RED, RED));
    r.gx.look.squeeze_2d = 0.75;
    r.quad(0.0, 0.0, 640.0, 4.0, -0.5, GREEN);
    assert_eq!((r.at(79, 0), r.at(80, 0), r.at(559, 0), r.at(560, 0)), (RED, GREEN, GREEN, RED));
    // Perspective: at view depth 1, x = -1 to 1 is the whole width before squeezing.
    r.gx.look.squeeze_2d = 1.0;
    r.xf(0x1020, &[1f32.to_bits(), 0, 1f32.to_bits(), 0, 0, (-0.5f32).to_bits(), 0]);
    r.draw(0x80, &[(-1.0, 1.0, -1.0, 0x0000_FFFF, 0.0, 0.0), (1.0, 1.0, -1.0, 0x0000_FFFF, 0.0, 0.0), (1.0, -1.0, -1.0, 0x0000_FFFF, 0.0, 0.0), (-1.0, -1.0, -1.0, 0x0000_FFFF, 0.0, 0.0)]);
    assert_eq!((r.at(79, 300), r.at(80, 300), r.at(559, 300), r.at(560, 300)), (0, 0x0000_FFFF, 0x0000_FFFF, 0));
}
