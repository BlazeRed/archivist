use std::path::Path;
use image::{DynamicImage, ImageFormat};

pub fn is_heif(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_lowercase().as_str(), "heic" | "heif"))
}

/// Phones store a HEIC as a grid of small pictures, which ffmpeg lists but does not join by itself.
#[derive(Debug, PartialEq)]
struct TileGrid {
    /// Size of the whole photo: the last row and column of tiles stick out of it
    width: u32,
    height: u32,
    columns: u32,
    rows: u32,
    /// ffmpeg stream numbers, in reading order
    tiles: Vec<u32>,
}

impl TileGrid {
    fn filter(&self) -> String {
        let inputs: String = self.tiles.iter().map(|i| format!("[0:{i}]")).collect();
        format!(
            "{inputs}concat=n={}:v=1,tile={}x{},crop={}:{}:0:0:exact=1[out]",
            self.tiles.len(), self.columns, self.rows, self.width, self.height,
        )
    }
}

/// The photo as stored, not rotated yet: the caller applies the EXIF orientation. The rotation in
/// the HEIF container is not used: a Nokia 8.3 sample has a wrong one, with the right EXIF value.
pub fn decode(path: &Path) -> Option<DynamicImage> {
    let mut cmd = crate::ffmpeg::command();
    // One thread: every tile opens its own decoder, and photos are already processed in parallel
    cmd.args(["-hide_banner", "-loglevel", "error", "-threads", "1", "-noautorotate", "-i"]).arg(path);
    if let Some(grid) = read_grid(path) {
        cmd.args(["-filter_complex", &grid.filter(), "-map", "[out]"]);
    }
    let output = cmd.args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "bmp", "-"]).output().ok()?;
    image::load_from_memory_with_format(&output.stdout, ImageFormat::Bmp).ok()
}

fn read_grid(path: &Path) -> Option<TileGrid> {
    // Without an output file ffmpeg prints what it found and exits with an error: only the text matters.
    // The single tiles are listed at the verbose level only.
    let output = crate::ffmpeg::command()
        .args(["-hide_banner", "-loglevel", "verbose", "-i"])
        .arg(path)
        .output()
        .ok()?;
    parse_grid(&String::from_utf8_lossy(&output.stderr))
}

fn parse_grid(listing: &str) -> Option<TileGrid> {
    let size = regex::Regex::new(r", (\d+)x(\d+)[ ,]").ok()?;
    let stream = regex::Regex::new(r"Stream #0:(\d+)").ok()?;
    let size_in = |line: &str| -> Option<(u32, u32)> {
        let found = size.captures(line)?;
        Some((found[1].parse().ok()?, found[2].parse().ok()?))
    };

    // The photo is the default group; others can hold a depth or brightness map
    let mut lines = listing.lines().skip_while(|l| !(l.contains("Tile Grid") && l.contains("(default)")));
    let (width, height) = size_in(lines.next()?)?;
    let mut tile_size = None;
    let mut tiles = Vec::new();
    for line in lines.take_while(|l| !l.contains("Stream group")).filter(|l| l.contains("(dependent)")) {
        let this = size_in(line)?;
        if *tile_size.get_or_insert(this) != this { return None; }
        tiles.push(stream.captures(line)?[1].parse().ok()?);
    }
    let (tile_width, tile_height) = tile_size.filter(|(w, h)| *w > 0 && *h > 0)?;
    let (columns, rows) = (width.div_ceil(tile_width), height.div_ceil(tile_height));
    // ffmpeg cannot join fewer than two pictures, and a wrong count would scramble the photo
    (tiles.len() >= 2 && tiles.len() as u32 == columns * rows)
        .then_some(TileGrid { width, height, columns, rows, tiles })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "\
  Stream group #0:0[0x31]: Tile Grid: hevc (Main Still Picture), 1 reference frame (hvc1 / 0x31637668), yuvj420p(pc, left), 1000x500 (1024x512) (default)
      Stream #0:0[0x1]: Video: hevc (Main Still Picture), 1 reference frame (hvc1 / 0x31637668), yuvj420p(pc, left), 512x512, 1 fps, 1 tbr, 1 tbn (dependent)
      Stream #0:1[0x2]: Video: hevc (Main Still Picture), 1 reference frame (hvc1 / 0x31637668), yuvj420p(pc, left), 512x512, 1 fps, 1 tbr, 1 tbn (dependent)
  Stream #0:2[0x32]: Video: hevc (Main Still Picture), 1 reference frame (hvc1 / 0x31637668), yuvj420p(pc, left), 320x240, 1 fps, 1 tbr, 1 tbn
";

    #[test]
    fn reads_the_tiles_of_the_photo_only() {
        let grid = parse_grid(LISTING).unwrap();
        assert_eq!(grid, TileGrid { width: 1000, height: 500, columns: 2, rows: 1, tiles: vec![0, 1] });
        assert_eq!(grid.filter(), "[0:0][0:1]concat=n=2:v=1,tile=2x1,crop=1000:500:0:0:exact=1[out]");
    }

    #[test]
    fn refuses_a_grid_with_missing_tiles() {
        let missing: String = LISTING.lines().filter(|l| !l.contains("#0:1[")).map(|l| format!("{l}\n")).collect();
        assert_eq!(parse_grid(&missing), None);
        assert_eq!(parse_grid("  Stream #0:0: Video: hevc, 4032x3024, 1 fps"), None);
    }
}
