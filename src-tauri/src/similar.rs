//! Finding near-duplicate photos without any AI model.
use image::{imageops::FilterType, DynamicImage};

/// Below this difference between the darkest and lightest cell a picture is almost one flat
/// colour (black frame, clear sky): its fingerprint would match every other flat picture.
const MIN_CONTRAST: u8 = 12;

/// 64-bit visual fingerprint (dHash): the picture shrunk to 9x8 greys, one bit per
/// neighbouring pair telling which side is brighter. Resizing and recompression barely
/// change it. None for a picture too uniform to compare.
pub fn fingerprint(img: &DynamicImage) -> Option<u64> {
    let small = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let (min, max) = small.iter().fold((255u8, 0u8), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    if max - min < MIN_CONTRAST { return None; }
    let mut bits = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            bits = bits << 1 | u64::from(small.get_pixel(x, y)[0] > small.get_pixel(x + 1, y)[0]);
        }
    }
    Some(bits)
}

#[derive(Debug, Clone, Copy)]
pub struct Shot {
    pub fingerprint: u64,
    /// Capture time in seconds; None when unknown or only a guess
    pub time: Option<i64>,
}

/// Different bits (0-64) allowed between two photos.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Same picture in another file (resized, recompressed), whenever it was taken
    pub copy_bits: u32,
    /// Two shots of the same scene, taken within `burst_secs`
    pub burst_bits: u32,
    pub burst_secs: i64,
}

pub fn distance(a: Shot, b: Shot) -> u32 {
    (a.fingerprint ^ b.fingerprint).count_ones()
}

pub fn alike(a: Shot, b: Shot, limits: Limits) -> bool {
    let bits = distance(a, b);
    if bits <= limits.copy_bits { return true; }
    let close = matches!((a.time, b.time), (Some(x), Some(y)) if (x - y).abs() <= limits.burst_secs);
    close && bits <= limits.burst_bits
}

/// Groups of two or more similar shots, as indexes into `shots`, which must be ordered best
/// first. Every member is similar to the group's first one, the best: no chains where the
/// last photo has nothing to do with the first. `rejected` = pairs the user said to keep.
// ponytail: compares every pair, about 2 s for 50,000 photos; index by fingerprint (BK-tree) beyond that.
pub fn group(shots: &[Shot], limits: Limits, rejected: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut taken = vec![false; shots.len()];
    let mut groups = Vec::new();
    for best in 0..shots.len() {
        if taken[best] { continue; }
        let mut members = vec![best];
        for other in best + 1..shots.len() {
            if !taken[other] && alike(shots[best], shots[other], limits) && !rejected(best, other) {
                taken[other] = true;
                members.push(other);
            }
        }
        if members.len() > 1 { groups.push(members); }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::io::Cursor;

    const LIMITS: Limits = Limits { copy_bits: 4, burst_bits: 10, burst_secs: 10 };

    /// Smooth picture whose light and dark areas depend on `seed`.
    fn scene(seed: f32) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(640, 480, |x, y| {
            let (x, y) = (x as f32 / 640.0, y as f32 / 480.0);
            let v = ((x * 7.0 + seed).sin() + (y * 5.0 + seed * 2.0).cos() + (x * y * 9.0 * seed).sin()) / 6.0 + 0.5;
            Rgb([(v * 255.0) as u8, (v * 200.0) as u8, (v * 150.0) as u8])
        }))
    }

    fn shot(fingerprint: u64, time: Option<i64>) -> Shot { Shot { fingerprint, time } }

    #[test]
    fn resized_and_recompressed_copy_keeps_its_fingerprint() {
        let original = scene(1.0);
        let mut jpeg = Cursor::new(Vec::new());
        let small = original.resize(300, 300, FilterType::Triangle);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 40).encode_image(&small).unwrap();
        let copy = image::load_from_memory(jpeg.get_ref()).unwrap();

        let bits = |img: &DynamicImage| fingerprint(img).unwrap();
        assert!((bits(&original) ^ bits(&copy)).count_ones() <= 2);
        assert!((bits(&original) ^ bits(&scene(4.0))).count_ones() > LIMITS.burst_bits);
    }

    #[test]
    fn flat_pictures_have_no_fingerprint() {
        assert_eq!(fingerprint(&DynamicImage::new_rgb8(300, 200)), None);
    }

    #[test]
    fn copies_match_at_any_time_and_bursts_only_when_close() {
        let base = shot(0, Some(100));
        assert!(alike(base, shot(0b1111, None), LIMITS));
        assert!(!alike(base, shot(0b1_1111, None), LIMITS));
        assert!(alike(base, shot(0b1_1111, Some(110)), LIMITS));
        assert!(!alike(base, shot(0b1_1111, Some(111)), LIMITS));
    }

    #[test]
    fn groups_never_chain_and_skip_rejected_pairs() {
        // 1 is like 0, 2 is like 1 but not like 0
        let shots = [shot(0, None), shot(0b1111, None), shot(0b1111_1111, None)];
        assert_eq!(group(&shots, LIMITS, |_, _| false), vec![vec![0, 1]]);
        assert_eq!(group(&shots, LIMITS, |a, b| (a, b) == (0, 1)), vec![vec![1, 2]]);
    }
}
