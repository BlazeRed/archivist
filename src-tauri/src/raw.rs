use std::io::Cursor;
use std::path::Path;
use image::{DynamicImage, ImageFormat, ImageReader};

pub const RAW_EXTENSIONS: &[&str] = &["dng", "cr2", "cr3", "nef", "arw", "raf"];

pub fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_lowercase().as_str()))
}

/// The preview the camera stored inside a RAW file. Archivist never develops the sensor
/// data: this preview is what the user sees in thumbnails and in the viewer.
// ponytail: scans the whole file for JPEG headers instead of walking each maker's directory
// layout; read the TIFF directories if reading 50 MB per photo ever proves too slow.
pub fn embedded_jpeg(path: &Path) -> Option<DynamicImage> {
    let data = std::fs::read(path).ok()?;
    // Some DNGs (Leica M8) hold only a small uncompressed picture, first in their TIFF structure.
    // When that slot holds sensor data instead (Sigma fp), the decoder refuses it.
    largest_jpeg(&data)
        .or_else(|| ImageReader::with_format(Cursor::new(&data), ImageFormat::Tiff).decode().ok())
}

fn largest_jpeg(data: &[u8]) -> Option<DynamicImage> {
    let reader = |start: usize| ImageReader::with_format(Cursor::new(&data[start..]), ImageFormat::Jpeg);
    let mut candidates: Vec<(u64, usize)> = data
        .windows(4)
        .enumerate()
        // The fourth byte must open a real header segment: uncompressed sensor data (Leica M8)
        // holds thousands of false starts, and trying each one takes seconds
        .filter(|(_, bytes)| matches!(bytes, [0xFF, 0xD8, 0xFF, 0xC0..=0xC4 | 0xDB | 0xDD | 0xE0..=0xEF | 0xFE]))
        .filter_map(|(start, _)| {
            let (w, h) = reader(start).into_dimensions().ok()?;
            Some((w as u64 * h as u64, start))
        })
        .collect();
    candidates.sort_unstable_by(|a, b| b.cmp(a));
    // Canon CR2 stores the sensor data as a lossless JPEG, which does not decode: try the next one
    candidates.into_iter().find_map(|(_, start)| reader(start).decode().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(w, h).write_to(&mut out, ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    #[test]
    fn picks_the_largest_jpeg_that_decodes() {
        let mut broken = jpeg(2000, 1500);
        broken.truncate(400); // header is fine, picture is not
        let mut file = b"II\x2a\x00 header".to_vec();
        for part in [jpeg(160, 120), broken, jpeg(800, 600), vec![0xFF, 0xD8, 0xFF, 0x00]] {
            file.extend(part);
            file.extend([0u8; 64]);
        }
        let found = largest_jpeg(&file).unwrap();
        assert_eq!((found.width(), found.height()), (800, 600));
        assert!(largest_jpeg(b"no pictures here").is_none());
    }

    #[test]
    fn raw_extension_ignores_case() {
        assert!(is_raw(Path::new("a/IMG_1.CR2")));
        assert!(!is_raw(Path::new("a/IMG_1.jpg")));
    }
}
