use serde::{Deserialize, Serialize};
use std::path::Path;
use chrono::{DateTime, Local, Utc, TimeZone};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExifResult {
    FromExif(DateTime<Utc>),
    FromFilename(DateTime<Utc>),
    FromFileMtime(DateTime<Utc>),
    Corrupted(String),
    Missing,
}

impl ExifResult {
    pub fn has_exif(&self) -> bool {
        matches!(self, ExifResult::FromExif(_))
    }

    pub fn date_source_label(&self) -> Option<&'static str> {
        match self {
            ExifResult::FromExif(_)      => Some("exif"),
            ExifResult::FromFilename(_)  => Some("filename"),
            ExifResult::FromFileMtime(_) => Some("mtime"),
            ExifResult::Corrupted(_) | ExifResult::Missing => None,
        }
    }

    pub fn datetime(&self) -> Option<DateTime<Utc>> {
        match self {
            ExifResult::FromExif(dt)
            | ExifResult::FromFilename(dt)
            | ExifResult::FromFileMtime(dt) => Some(*dt),
            _ => None,
        }
    }
}

pub fn extract_date(path: &Path) -> ExifResult {
    use nom_exif::ExifTag::{CreateDate, DateTimeOriginal, ModifyDate};

    let exifs: Vec<nom_exif::Exif> = [nom_exif::read_exif(path).ok(), png_text_exif(path)]
        .into_iter()
        .flatten()
        .collect();

    if let Some(dt) = first_exif_date(&exifs, &[DateTimeOriginal, CreateDate]) {
        return ExifResult::FromExif(dt);
    }

    if let Some(dt) = try_xmp_date(path) {
        return ExifResult::FromExif(dt);
    }

    if let Some(dt) = try_filename_date(path) {
        return ExifResult::FromFilename(dt);
    }

    // Can be the date of a later edit, so it only beats the file's own date
    if let Some(dt) = first_exif_date(&exifs, &[ModifyDate]) {
        return ExifResult::FromExif(dt);
    }

    mtime_fallback(path)
}

/// First of `tags` holding a date, as the camera's wall-clock time (labelled UTC).
fn first_exif_date(exifs: &[nom_exif::Exif], tags: &[nom_exif::ExifTag]) -> Option<DateTime<Utc>> {
    exifs.iter().find_map(|exif| {
        tags.iter().find_map(|tag| {
            let dt = exif.get(*tag)?.as_datetime()?;
            Some(Utc.from_utc_datetime(&dt.into_naive()))
        })
    })
}

/// Date and `date_source` label to store for a file. For videos, `video_creation` (the date
/// inside the container) beats the file's own date but not EXIF or the filename.
/// Pass `None` for photos. Import and rescan must both use this, so they never disagree.
pub fn resolve_date(result: &ExifResult, video_creation: Option<DateTime<Utc>>) -> (Option<String>, Option<String>) {
    let label = result.date_source_label();
    if !matches!(label, Some("exif") | Some("filename")) {
        if let Some(dt) = video_creation {
            return (Some(dt.to_rfc3339()), Some("atom".to_string()));
        }
    }
    (result.datetime().map(|dt| dt.to_rfc3339()), label.map(str::to_string))
}

fn try_filename_date(path: &Path) -> Option<DateTime<Utc>> {
    use regex::Regex;
    use chrono::NaiveDate;
    use std::sync::OnceLock;

    // YYYYMMDD followed by 1-char separator and HHMMSS (phone cameras, Pixel, etc.)
    static COMPACT_DT: OnceLock<Regex> = OnceLock::new();
    let compact_re = COMPACT_DT.get_or_init(|| {
        Regex::new(r"((?:19|20)\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])[_\-T ]([01]\d|2[0-3])([0-5]\d)([0-5]\d)?").unwrap()
    });

    // YYYY-MM-DD followed by non-digit separator then HH:MM:SS (Screenshot_2023-10-05-14-30-20, WhatsApp, etc.)
    static SEP_DT: OnceLock<Regex> = OnceLock::new();
    let sep_dt_re = SEP_DT.get_or_init(|| {
        Regex::new(r"((?:19|20)\d{2})[-_.](0[1-9]|1[0-2])[-_.](0[1-9]|[12]\d|3[01])[^0-9]{1,6}([01]\d|2[0-3])[-_:.]([0-5]\d)(?:[-_:.]([0-5]\d))?").unwrap()
    });

    // YYYY-MM-DD date only
    static SEP_DATE: OnceLock<Regex> = OnceLock::new();
    let sep_date_re = SEP_DATE.get_or_init(|| {
        Regex::new(r"((?:19|20)\d{2})[-_.](0[1-9]|1[0-2])[-_.](0[1-9]|[12]\d|3[01])").unwrap()
    });

    let name = path.file_name()?.to_str()?;

    if let Some(caps) = compact_re.captures(name) {
        let y: i32 = caps[1].parse().ok()?;
        let mo: u32 = caps[2].parse().ok()?;
        let d: u32 = caps[3].parse().ok()?;
        let h: u32 = caps[4].parse().ok()?;
        let mi: u32 = caps[5].parse().ok()?;
        let s: u32 = caps.get(6).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let nd = NaiveDate::from_ymd_opt(y, mo, d)?.and_hms_opt(h, mi, s)?;
        return Some(Utc.from_utc_datetime(&nd));
    }

    if let Some(caps) = sep_dt_re.captures(name) {
        let y: i32 = caps[1].parse().ok()?;
        let mo: u32 = caps[2].parse().ok()?;
        let d: u32 = caps[3].parse().ok()?;
        let h: u32 = caps[4].parse().ok()?;
        let mi: u32 = caps[5].parse().ok()?;
        let s: u32 = caps.get(6).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let nd = NaiveDate::from_ymd_opt(y, mo, d)?.and_hms_opt(h, mi, s)?;
        return Some(Utc.from_utc_datetime(&nd));
    }

    if let Some(caps) = sep_date_re.captures(name) {
        let y: i32 = caps[1].parse().ok()?;
        let mo: u32 = caps[2].parse().ok()?;
        let d: u32 = caps[3].parse().ok()?;
        let nd = NaiveDate::from_ymd_opt(y, mo, d)?.and_hms_opt(0, 0, 0)?;
        return Some(Utc.from_utc_datetime(&nd));
    }

    // Compact date-only YYYYMMDD — catches IMG-20191220-WA0003, VID-20191220-*, etc.
    static COMPACT_DATE: OnceLock<Regex> = OnceLock::new();
    let compact_date_re = COMPACT_DATE.get_or_init(|| {
        Regex::new(r"((?:19|20)\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])").unwrap()
    });

    if let Some(caps) = compact_date_re.captures(name) {
        let y: i32 = caps[1].parse().ok()?;
        let mo: u32 = caps[2].parse().ok()?;
        let d: u32 = caps[3].parse().ok()?;
        let nd = NaiveDate::from_ymd_opt(y, mo, d)?.and_hms_opt(0, 0, 0)?;
        return Some(Utc.from_utc_datetime(&nd));
    }

    None
}

fn png_text_exif(path: &Path) -> Option<nom_exif::Exif> {
    use std::io::Read;
    let ext = path.extension()?.to_str()?.to_lowercase();
    if ext != "png" { return None; }

    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 512 * 1024];
    let n = f.read(&mut buf).ok()?;
    let data = &buf[..n];

    if data.len() < 8 || &data[..8] != b"\x89PNG\r\n\x1a\n" { return None; }

    let mut pos = 8usize;
    while pos + 12 <= data.len() {
        let length = u32::from_be_bytes([data[pos], data[pos+1], data[pos+2], data[pos+3]]) as usize;
        let ctype = &data[pos+4..pos+8];
        match ctype {
            b"IDAT" | b"IEND" => break,
            b"tEXt" => {
                if pos + 8 + length <= data.len() {
                    if let Some(exif) = parse_png_exif_chunk(&data[pos+8..pos+8+length]) {
                        return Some(exif);
                    }
                }
            }
            _ => {}
        }
        pos += 8 + length + 4;
    }
    None
}

fn parse_png_exif_chunk(chunk: &[u8]) -> Option<nom_exif::Exif> {
    let nul = chunk.iter().position(|&b| b == 0)?;
    let key = &chunk[..nul];
    if key != b"Raw profile type exif" && key != b"Raw profile type APP1" { return None; }
    let value = std::str::from_utf8(&chunk[nul+1..]).ok()?;

    let mut lines = value.lines();
    lines.next()?; lines.next()?; lines.next()?;
    let hex: String = lines.collect::<Vec<_>>().join("");
    let cleaned: String = hex.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.len() % 2 != 0 { return None; }
    let mut tiff: Vec<u8> = (0..cleaned.len()).step_by(2)
        .filter_map(|i| u8::from_str_radix(&cleaned[i..i+2], 16).ok())
        .collect();
    if cleaned.len() / 2 != tiff.len() { return None; }

    if tiff.starts_with(b"Exif\0\0") { tiff.drain(0..6); }

    #[allow(deprecated)]
    nom_exif::read_exif_from_bytes(tiff).ok()
}

fn try_xmp_date(path: &Path) -> Option<DateTime<Utc>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let n = f.read(&mut buf).ok()?;
    let data = &buf[..n];

    let start = find_bytes(data, b"<x:xmpmeta")?;
    let after = start + b"<x:xmpmeta".len();
    let end_rel = find_bytes(&data[after..], b"</x:xmpmeta>")?;
    let end = after + end_rel + b"</x:xmpmeta>".len();

    let xmp = std::str::from_utf8(&data[start..end]).ok()?;

    for field in &[
        "exif:DateTimeOriginal",
        "xmp:CreateDate",
        "photoshop:DateCreated",
        "dc:date",
    ] {
        if let Some(dt) = xmp_field_date(xmp, field) {
            return Some(dt);
        }
    }
    None
}

fn xmp_field_date(xmp: &str, field: &str) -> Option<DateTime<Utc>> {
    let attr = format!("{}=\"", field);
    if let Some(pos) = xmp.find(&attr) {
        let s = pos + attr.len();
        if let Some(e) = xmp[s..].find('"') {
            if let Some(dt) = parse_iso8601(&xmp[s..s + e]) {
                return Some(dt);
            }
        }
    }
    let open = format!("<{}>", field);
    let close = format!("</{}>", field);
    if let Some(pos) = xmp.find(&open) {
        let s = pos + open.len();
        if let Some(e) = xmp[s..].find(&close) {
            if let Some(dt) = parse_iso8601(&xmp[s..s + e]) {
                return Some(dt);
            }
        }
    }
    None
}

fn parse_iso8601(s: &str) -> Option<DateTime<Utc>> {
    use chrono::{NaiveDate, NaiveDateTime};
    let s = s.trim();
    // The offset is dropped, not applied: dates are stored as the camera's wall-clock time
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(Utc.from_utc_datetime(&dt.naive_local()));
    }
    if let Ok(dt) = DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z") {
        return Some(Utc.from_utc_datetime(&dt.naive_local()));
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(Utc.from_utc_datetime(&ndt));
    }
    if let Ok(nd) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(Utc.from_utc_datetime(&nd.and_hms_opt(0, 0, 0)?));
    }
    None
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// EXIF Orientation tag value (1-8, default 1 = normal). Cameras/phones write
/// this instead of rotating pixels; viewers that ignore it (image::open, ffmpeg
/// frame grabs) render sideways/upside-down even though the file "looks fine"
/// in EXIF-aware viewers (browsers, OS preview).
pub fn extract_orientation(path: &Path) -> u16 {
    if let Ok(exif) = nom_exif::read_exif(path) {
        if let Some(val) = exif.get(nom_exif::ExifTag::Orientation) {
            if let Some(o) = val.as_u16() {
                return o;
            }
            if let Some(o) = val.as_u32() {
                return o as u16;
            }
            if let Some(o) = val.as_u8() {
                return o as u16;
            }
        }
    }
    1
}

/// Camera GPS is unreliable at the edges: a failed GPS lock is sometimes
/// written as exact (0,0) ("Null Island") instead of omitting the tag, and
/// malformed EXIF can in principle produce out-of-range values. Both are
/// treated as "no GPS" rather than plotted as real coordinates.
fn valid_gps_coords(lat: f64, lon: f64) -> Option<(f64, f64)> {
    if !lat.is_finite() || !lon.is_finite() { return None; }
    if lat.abs() > 90.0 || lon.abs() > 180.0 { return None; }
    if lat == 0.0 && lon == 0.0 { return None; }
    Some((lat, lon))
}

/// Decimal-degree GPS coordinates from EXIF GpsLatitude/GpsLongitude(+Ref).
/// Returns None if absent, corrupted, or a known "no fix" sentinel.
pub fn extract_gps(path: &Path) -> Option<(f64, f64)> {
    let exif = nom_exif::read_exif(path).ok()?;
    let gps = exif.gps_info()?;
    let lat = gps.latitude_decimal()?;
    let lon = gps.longitude_decimal()?;
    valid_gps_coords(lat, lon)
}

/// A real instant as the time shown by a clock in `tz`, labelled UTC: the form in which every
/// photo date is stored.
pub fn wall_clock<Tz: TimeZone>(instant: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    Utc.from_utc_datetime(&instant.with_timezone(tz).naive_local())
}

fn mtime_fallback(path: &Path) -> ExifResult {
    if let Ok(m) = std::fs::metadata(path) {
        if let Ok(mtime) = m.modified() {
            return ExifResult::FromFileMtime(wall_clock(mtime.into(), &Local));
        }
    }
    ExifResult::Missing
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_extract_date_returns_mtime_fallback() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"not an image").unwrap();

        let result = extract_date(file.path());
        match result {
            ExifResult::FromFileMtime(_) | ExifResult::Missing => {}
            _ => panic!("Expected mtime/missing fallback, got {:?}", result),
        }
    }

    #[test]
    fn test_filename_compact_android() {
        let p = std::path::Path::new("IMG_20231005_143020.jpg");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d %H:%M:%S").to_string(), "2023-10-05 14:30:20");
    }

    #[test]
    fn test_filename_pixel() {
        let p = std::path::Path::new("PXL_20231005_143020123.jpg");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d %H:%M:%S").to_string(), "2023-10-05 14:30:20");
    }

    #[test]
    fn test_filename_screenshot_sep() {
        let p = std::path::Path::new("Screenshot_2023-10-05-14-30-20.png");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2023-10-05");
    }

    #[test]
    fn test_filename_whatsapp() {
        let p = std::path::Path::new("WhatsApp Image 2023-10-05 at 14.30.20.jpg");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2023-10-05");
    }

    #[test]
    fn test_filename_date_only() {
        let p = std::path::Path::new("2023-10-05.jpg");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d %H:%M:%S").to_string(), "2023-10-05 00:00:00");
    }

    #[test]
    fn test_filename_whatsapp_compact() {
        // IMG-YYYYMMDD-WA#### — no time, compact date with dashes
        let p = std::path::Path::new("IMG-20191220-WA0003.jpg");
        let dt = try_filename_date(p).unwrap();
        assert_eq!(dt.format("%Y-%m-%d").to_string(), "2019-12-20");
    }

    /// Smallest TIFF nom-exif accepts: one IFD holding a single ASCII date tag.
    fn tiff_with_date(tag: u16, date: &str) -> Vec<u8> {
        let mut out = b"II\x2a\x00\x08\x00\x00\x00\x01\x00".to_vec();
        out.extend(tag.to_le_bytes());
        out.extend(2u16.to_le_bytes()); // ASCII
        out.extend(20u32.to_le_bytes()); // "YYYY:MM:DD HH:MM:SS\0"
        out.extend(26u32.to_le_bytes()); // data right after the IFD
        out.extend(0u32.to_le_bytes()); // no next IFD
        out.extend(date.as_bytes());
        out.push(0);
        out.resize(4096, 0); // nom-exif refuses files too short to probe
        out
    }

    fn stamp(dt: DateTime<Utc>) -> String {
        dt.format("%Y-%m-%d %H:%M:%S").to_string()
    }

    #[test]
    fn xmp_date_keeps_the_wall_clock_time() {
        for s in [
            "2023-01-01T00:30:00+01:00",
            "2023-01-01T00:30:00+0100",
            "2023-01-01T00:30:00.00+01:00",
            "2023-01-01T00:30:00.00",
            "2023-01-01T00:30:00",
        ] {
            assert_eq!(stamp(parse_iso8601(s).unwrap()), "2023-01-01 00:30:00", "{s}");
        }
    }

    #[test]
    fn modify_date_loses_to_filename_but_beats_mtime() {
        const MODIFY_DATE: u16 = 0x0132;
        let dir = tempfile::tempdir().unwrap();
        let bytes = tiff_with_date(MODIFY_DATE, "2022:05:06 07:08:09");

        let named = dir.path().join("IMG_20190703_101112.tif");
        std::fs::write(&named, &bytes).unwrap();
        let result = extract_date(&named);
        assert_eq!(result.date_source_label(), Some("filename"));
        assert_eq!(stamp(result.datetime().unwrap()), "2019-07-03 10:11:12");

        let unnamed = dir.path().join("scan.tif");
        std::fs::write(&unnamed, &bytes).unwrap();
        let result = extract_date(&unnamed);
        assert_eq!(result.date_source_label(), Some("exif"));
        assert_eq!(stamp(result.datetime().unwrap()), "2022-05-06 07:08:09");
    }

    #[test]
    fn video_date_beats_only_the_file_date() {
        let at = |y: i32| Utc.with_ymd_and_hms(y, 6, 1, 12, 0, 0).unwrap();
        let source = |r: ExifResult, video| resolve_date(&r, video).1;

        assert_eq!(source(ExifResult::FromExif(at(2001)), Some(at(2009))).as_deref(), Some("exif"));
        assert_eq!(source(ExifResult::FromFilename(at(2001)), Some(at(2009))).as_deref(), Some("filename"));
        assert_eq!(source(ExifResult::FromFileMtime(at(2001)), Some(at(2009))).as_deref(), Some("atom"));
        assert_eq!(source(ExifResult::Missing, Some(at(2009))).as_deref(), Some("atom"));
        assert_eq!(source(ExifResult::FromFileMtime(at(2001)), None).as_deref(), Some("mtime"));
        assert_eq!(resolve_date(&ExifResult::Missing, None), (None, None));
    }

    #[test]
    fn test_filename_no_date() {
        let p = std::path::Path::new("random_vacation_photo.jpg");
        assert!(try_filename_date(p).is_none());
    }

    #[test]
    fn test_valid_gps_coords_rejects_null_island() {
        assert!(valid_gps_coords(0.0, 0.0).is_none());
    }

    #[test]
    fn test_valid_gps_coords_rejects_out_of_range() {
        assert!(valid_gps_coords(91.0, 0.0).is_none());
        assert!(valid_gps_coords(0.0, 181.0).is_none());
        assert!(valid_gps_coords(f64::NAN, 0.0).is_none());
    }

    #[test]
    fn test_valid_gps_coords_accepts_normal_pair() {
        assert_eq!(valid_gps_coords(41.9, 12.5), Some((41.9, 12.5)));
    }

    #[test]
    fn test_extract_gps_returns_none_for_garbage_file() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"not an image").unwrap();
        assert!(extract_gps(file.path()).is_none());
    }
}
