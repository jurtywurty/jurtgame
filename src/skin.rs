//! Player skins in the standard 64 x 64 layout (64 x 32 files of the older layout are
//! converted), with arms 4 pixels wide or, for slim skins, 3.
//!
//! The game's own files hold no skins: a player without an imported one wears a plain skin
//! painted here, and imports are the player's own files. A skin is kept and sent
//! to other players as its raw pixels, so nobody has to decode another player's image.

use std::sync::Arc;

/// Width and height of a skin once loaded.
pub const SIZE: usize = 64;
const PIXELS: usize = SIZE * SIZE * 4;
/// Length of `Skin::to_bytes`.
pub const BYTES: usize = 1 + PIXELS;
/// Where the skin in use is kept.
const FILE: &str = "skin.dat";
/// Image files bigger than this are not looked at.
const MAX_FILE: usize = 1 << 20;

#[derive(PartialEq, Debug)]
pub struct Skin {
    /// 64 x 64 RGBA, top row first.
    pub rgba: Vec<u8>,
    /// Arms 3 pixels wide instead of 4.
    pub slim: bool,
    /// The same for the same pixels: what the renderer keeps its texture under.
    pub key: u64,
}

/// The width and height a PNG file says it has.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let head = bytes.get(..24)?;
    if &head[..8] != b"\x89PNG\r\n\x1a\n" || &head[12..16] != b"IHDR" {
        return None;
    }
    let n = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
    Some((n(16), n(20)))
}

fn skin_size(size: (u32, u32)) -> bool {
    size == (64, 64) || size == (64, 32)
}

/// Whether a file on disk has the size of a skin, from its first bytes.
pub fn looks_like_skin(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 24];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && png_size(&head).is_some_and(skin_size)
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

fn pixel(x: usize, y: usize) -> usize {
    (y * SIZE + x) * 4
}

/// The rectangles (x, y, w, h) a box of `w` x `h` x `d` pixels unfolds to from (u, v):
/// back, front, top, bottom, the player's left side and right side.
pub fn faces(u: usize, v: usize, w: usize, h: usize, d: usize) -> [(usize, usize, usize, usize); 6] {
    [
        (u + 2 * d + w, v + d, w, h),
        (u + d, v + d, w, h),
        (u + d, v, w, d),
        (u + d + w, v, w, d),
        (u + d + w, v + d, d, h),
        (u, v + d, d, h),
    ]
}

impl Skin {
    fn new(rgba: Vec<u8>, slim: bool) -> Skin {
        let key = hash(&rgba) ^ slim as u64;
        Skin { rgba, slim, key }
    }

    /// What a player wears until they import a skin: short brown hair, a shirt of this
    /// colour (0 to 1), dark trousers and brown shoes.
    pub fn plain(shirt: [f32; 3]) -> Skin {
        const SKIN: [u8; 3] = [219, 168, 128];
        const HAIR: [u8; 3] = [61, 41, 26];
        const TROUSERS: [u8; 3] = [56, 61, 77];
        const SHOES: [u8; 3] = [82, 51, 28];
        let shirt = shirt.map(|c| (c * 255.0) as u8);
        let dim = |c: [u8; 3]| c.map(|v| (v as u16 * 7 / 10) as u8);
        let mut rgba = vec![0u8; PIXELS];
        let mut fill = |x: usize, y: usize, w: usize, h: usize, c: [u8; 3]| {
            for py in y..y + h {
                for px in x..x + w {
                    rgba[pixel(px, py)..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        };

        // Head: hair on top, down the back and round the sides above the ears.
        let [back, front, top, bottom, left, right] = faces(0, 0, 8, 8, 8);
        for (f, hair) in [(back, 6), (front, 2), (top, 8), (bottom, 0), (left, 3), (right, 3)] {
            fill(f.0, f.1, f.2, f.3, SKIN);
            fill(f.0, f.1, f.2, hair, HAIR);
        }
        // Eyes and mouth.
        for (x, c) in [(1, [242, 242, 242]), (2, [51, 77, 115]), (5, [51, 77, 115]), (6, [242, 242, 242])] {
            fill(front.0 + x, front.1 + 4, 1, 1, c);
        }
        fill(front.0 + 3, front.1 + 6, 2, 1, dim(SKIN));

        // Body: the shirt, open a little at the neck, with a darker hem.
        for (i, f) in faces(16, 16, 8, 12, 4).into_iter().enumerate() {
            fill(f.0, f.1, f.2, f.3, shirt);
            // The top and bottom have no hem.
            if i != 2 && i != 3 {
                fill(f.0, f.1 + f.3 - 1, f.2, 1, dim(shirt));
            }
            if i == 1 {
                fill(f.0 + 3, f.1, 2, 1, SKIN);
            }
        }

        // Arms in short sleeves, legs in trousers and shoes.
        for (arm, leg) in [((40, 16), (0, 16)), ((32, 48), (16, 48))] {
            for (i, f) in faces(arm.0, arm.1, 4, 12, 4).into_iter().enumerate() {
                fill(f.0, f.1, f.2, f.3, if i == 2 { shirt } else { SKIN });
                if i != 2 && i != 3 {
                    fill(f.0, f.1, f.2, 5, shirt);
                }
            }
            for (i, f) in faces(leg.0, leg.1, 4, 12, 4).into_iter().enumerate() {
                fill(f.0, f.1, f.2, f.3, if i == 3 { SHOES } else { TROUSERS });
                if i != 2 && i != 3 {
                    fill(f.0, f.1 + f.3 - 2, f.2, 2, SHOES);
                }
            }
        }
        Skin::new(rgba, false)
    }

    /// From an image of `w` x `h` pixels.
    pub fn from_pixels(w: usize, h: usize, pixels: &[u8]) -> Result<Skin, String> {
        if w != SIZE || (h != 64 && h != 32) || pixels.len() != w * h * 4 {
            return Err("a skin is a 64 x 64 or 64 x 32 picture".into());
        }
        let mut rgba = vec![0u8; PIXELS];
        rgba[..pixels.len()].copy_from_slice(pixels);
        let old = h == 32;
        if old {
            // The old layout's hat is often painted solid where it should be empty.
            let solid = (0..16).all(|y| (32..64).all(|x| rgba[pixel(x, y) + 3] == 255));
            if solid {
                for y in 0..16 {
                    for x in 32..64 {
                        rgba[pixel(x, y) + 3] = 0;
                    }
                }
            }
            // It has one leg and one arm: the left ones are their mirror images.
            for ((fu, fv), (tu, tv)) in [((0, 16), (16, 48)), ((40, 16), (32, 48))] {
                let mut to = faces(tu, tv, 4, 12, 4);
                // Mirrored, the two sides change places.
                to.swap(4, 5);
                for ((sx, sy, fw, fh), (dx, dy, ..)) in faces(fu, fv, 4, 12, 4).into_iter().zip(to) {
                    for y in 0..fh {
                        for x in 0..fw {
                            let from = pixel(sx + x, sy + y);
                            let p: [u8; 4] = rgba[from..from + 4].try_into().unwrap();
                            let at = pixel(dx + fw - 1 - x, dy + y);
                            rgba[at..at + 4].copy_from_slice(&p);
                        }
                    }
                }
            }
        }
        // Slim arms leave the last columns of the arm's strip empty.
        let slim = !old && rgba[pixel(54, 20) + 3] == 0;
        // The body itself is never see-through; only the outer layer is.
        for (u, v, w, d) in [(0, 0, 8, 8), (16, 16, 8, 4), (40, 16, 4, 4), (0, 16, 4, 4), (32, 48, 4, 4), (16, 48, 4, 4)] {
            let h = if u == 0 && v == 0 { 8 } else { 12 };
            for (x, y, fw, fh) in faces(u, v, w, h, d) {
                for py in y..y + fh {
                    for px in x..x + fw {
                        rgba[pixel(px, py) + 3] = 255;
                    }
                }
            }
        }
        Ok(Skin::new(rgba, slim))
    }

    /// From a PNG file.
    pub fn from_png(bytes: &[u8]) -> Result<Skin, String> {
        // The size is checked first, so a huge picture is never unpacked.
        match png_size(bytes) {
            Some(size) if skin_size(size) && bytes.len() <= MAX_FILE => {}
            Some((w, h)) => return Err(format!("a skin is 64 x 64 or 64 x 32, not {w} x {h}")),
            None => return Err("a skin is a PNG picture".into()),
        }
        let image = macroquad::texture::Image::from_file_with_format(bytes, Some(macroquad::prelude::ImageFormat::Png)).map_err(|_| "that PNG could not be read".to_string())?;
        Skin::from_pixels(image.width as usize, image.height as usize, &image.bytes)
    }

    /// The same pixels on the other arm width.
    pub fn with_slim(&self, slim: bool) -> Skin {
        Skin::new(self.rgba.clone(), slim)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![self.slim as u8];
        out.extend_from_slice(&self.rgba);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Skin> {
        (bytes.len() == BYTES && bytes[0] <= 1).then(|| Skin::new(bytes[1..].to_vec(), bytes[0] == 1))
    }

    /// The skin in use, if the player has imported one.
    pub fn load() -> Option<Arc<Skin>> {
        Skin::from_bytes(&crate::platform::read(FILE)?).map(Arc::new)
    }

    /// Keeps `skin` as the one in use; `None` forgets it.
    pub fn store(skin: Option<&Skin>) -> Result<(), String> {
        match skin {
            Some(s) => crate::platform::write(FILE, &s.to_bytes()),
            None => {
                crate::platform::remove(FILE);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(p: &mut [u8], x: usize, y: usize, c: [u8; 4]) {
        p[(y * 64 + x) * 4..][..4].copy_from_slice(&c);
    }

    fn get(s: &Skin, x: usize, y: usize) -> [u8; 4] {
        s.rgba[pixel(x, y)..][..4].try_into().unwrap()
    }

    #[test]
    fn wide_and_slim_are_told_apart() {
        let wide = Skin::from_pixels(64, 64, &[255; PIXELS]).unwrap();
        assert!(!wide.slim);
        let mut p = vec![255u8; PIXELS];
        set(&mut p, 54, 20, [0; 4]);
        assert!(Skin::from_pixels(64, 64, &p).unwrap().slim);
        assert!(Skin::from_pixels(32, 32, &[0; 32 * 32 * 4]).is_err());
    }

    #[test]
    fn old_skins_gain_mirrored_left_limbs_and_lose_a_solid_hat() {
        let mut p = vec![255u8; 64 * 32 * 4];
        // The first column of the right leg's front.
        set(&mut p, 4, 20, [1, 2, 3, 255]);
        let s = Skin::from_pixels(64, 32, &p).unwrap();
        // The last column of the left leg's front.
        assert_eq!(get(&s, 23, 52), [1, 2, 3, 255]);
        assert_eq!(get(&s, 40, 8)[3], 0, "the solid hat is cleared");
        assert!(!s.slim);
    }

    #[test]
    fn the_body_is_solid_but_the_outer_layer_stays_clear() {
        let s = Skin::from_pixels(64, 64, &vec![0; PIXELS]).unwrap();
        assert_eq!(get(&s, 8, 8)[3], 255);
        assert_eq!(get(&s, 40, 8)[3], 0);
    }

    #[test]
    fn the_plain_skin_is_whole_and_wears_the_colour() {
        let s = Skin::plain([1.0, 0.0, 0.0]);
        // Importing it would change nothing: every part of the body is painted.
        assert_eq!(Skin::from_pixels(64, 64, &s.rgba).as_ref(), Ok(&s));
        assert_eq!(get(&s, 20, 24), [255, 0, 0, 255]);
        assert_eq!(get(&s, 40, 8)[3], 0, "no hat");
        assert_ne!(s.key, Skin::plain([0.0, 0.0, 1.0]).key);
    }

    #[test]
    fn bytes_round_trip() {
        let s = Skin::from_pixels(64, 64, &[7; PIXELS]).unwrap().with_slim(true);
        assert_eq!(Skin::from_bytes(&s.to_bytes()), Some(s));
        assert_eq!(Skin::from_bytes(&[0; 10]), None);
    }

    #[test]
    fn png_sizes_are_read_without_unpacking() {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(64u32.to_be_bytes());
        b.extend(32u32.to_be_bytes());
        assert_eq!(png_size(&b), Some((64, 32)));
        assert_eq!(png_size(b"GIF89a"), None);
    }
}
