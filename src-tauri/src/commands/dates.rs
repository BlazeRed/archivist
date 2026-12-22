use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use rayon::prelude::*;
use serde::Serialize;
use crate::commands::import::destination_path;
use crate::commands::trash::change_date;
use crate::db::image::Image;
use crate::db::Database;
use crate::error::AppError;
use crate::exif;

/// A stored date that today's reading rules would write differently.
#[derive(Debug, Clone, Serialize)]
pub struct DateChange {
    pub id: String,
    pub filename: String,
    pub old_date: Option<String>,
    pub new_date: String,
    pub new_source: String,
    /// The file moves to another month folder
    pub moves: bool,
}

/// Re-reads every live file and lists the dates that would change. Writes nothing.
/// Dates set by hand are never questioned, and a file's own date is never proposed: it is a guess.
pub fn check_dates(archive_path: &str, db: &Database, on_progress: impl Fn(usize, usize) + Sync) -> Result<Vec<DateChange>, AppError> {
    let images: Vec<Image> = db.get_all_images()?
        .into_iter()
        .filter(|img| img.date_source.as_deref() != Some("manual"))
        .collect();
    let total = images.len();
    let done = AtomicUsize::new(0);
    Ok(images
        .par_iter()
        .filter_map(|img| {
            let change = date_change(archive_path, img);
            on_progress(done.fetch_add(1, Ordering::SeqCst) + 1, total);
            change
        })
        .collect())
}

fn date_change(archive_path: &str, img: &Image) -> Option<DateChange> {
    let path = Path::new(archive_path).join(&img.file_path);
    if !path.exists() { return None; }
    let video_creation = (img.media_type == "video")
        .then(|| crate::video_meta::parse_video_meta(&path).creation_time)
        .flatten();
    let (Some(new_date), Some(new_source)) = exif::resolve_date(&exif::extract_date(&path), video_creation) else { return None };
    if new_source == "mtime" || same_second(img.taken_at.as_deref(), &new_date) { return None; }

    let folder = |date: Option<String>| destination_path(archive_path, &date);
    Some(DateChange {
        id: img.id.clone(),
        filename: img.filename.clone(),
        old_date: img.taken_at.clone(),
        moves: folder(img.taken_at.clone()) != folder(Some(new_date.clone())),
        new_date,
        new_source,
    })
}

fn same_second(a: Option<&str>, b: &str) -> bool {
    let secs = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp());
    a.and_then(secs) == secs(b)
}

#[derive(Debug, Default, Serialize)]
pub struct ApplyDatesResult {
    pub changed: usize,
    pub failed: usize,
}

/// Applies the changes the user confirmed. Each date is read again from the file, never taken
/// from the caller; an image whose date no longer differs is skipped.
pub fn apply_date_changes(archive_path: &str, ids: &[String], db: &Database) -> Result<ApplyDatesResult, AppError> {
    let mut result = ApplyDatesResult::default();
    for id in ids {
        let Some(img) = db.get_image(id)? else { continue };
        if img.trashed_at.is_some() || img.date_source.as_deref() == Some("manual") { continue; }
        let Some(change) = date_change(archive_path, &img) else { continue };
        match change_date(archive_path, id, &change.new_date, &change.new_source, db) {
            Ok(_) => result.changed += 1,
            Err(e) => {
                eprintln!("date change failed for {}: {e}", img.file_path);
                result.failed += 1;
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::image::NewImage;
    use std::fs;

    fn add(archive: &Path, db: &Database, id: &str, rel: &str, taken_at: &str, source: &str) {
        let abs = archive.join(rel);
        fs::create_dir_all(abs.parent().unwrap()).unwrap();
        fs::write(&abs, id).unwrap();
        db.insert_image(&NewImage {
            id: id.into(),
            filename: abs.file_name().unwrap().to_string_lossy().into(),
            file_path: rel.into(),
            taken_at: Some(taken_at.into()),
            width: None, height: None, file_size: None, has_exif: false,
            date_source: Some(source.into()), thumbnail_path: None, media_type: "image".into(),
            duration_ms: None, codec: None, rotation: None, web_path: None,
            latitude: None, longitude: None,
        }).unwrap();
    }

    #[test]
    fn check_lists_only_wrong_dates_and_apply_moves_the_confirmed_ones() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().to_str().unwrap();
        let db = Database::new(&dir.path().join(".archivist/archivist.db")).unwrap();
        // The date in the names below is what the reader returns: 2023-01-01 00:30
        add(dir.path(), &db, "wrong", "2022/12 - December/IMG_20230101_003000.jpg", "2022-12-31T23:30:00+00:00", "exif");
        add(dir.path(), &db, "right", "2023/01 - January/IMG_20230101_003000_1.jpg", "2023-01-01T00:30:00+00:00", "filename");
        add(dir.path(), &db, "manual", "2001/05 - May/IMG_20230101_003000_2.jpg", "2001-05-05T00:00:00+00:00", "manual");
        add(dir.path(), &db, "undatable", "2001/05 - May/holiday.jpg", "2001-05-05T00:00:00+00:00", "mtime");

        let changes = check_dates(archive, &db, |_, _| {}).unwrap();

        assert_eq!(changes.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["wrong"]);
        assert_eq!(changes[0].new_date, "2023-01-01T00:30:00+00:00");
        assert!(changes[0].moves);
        assert_eq!(db.get_image("wrong").unwrap().unwrap().taken_at.as_deref(), Some("2022-12-31T23:30:00+00:00"), "checking writes nothing");

        let all: Vec<String> = ["wrong", "right", "manual", "undatable"].map(String::from).to_vec();
        let result = apply_date_changes(archive, &all, &db).unwrap();

        assert_eq!((result.changed, result.failed), (1, 0));
        let fixed = db.get_image("wrong").unwrap().unwrap();
        assert_eq!(fixed.date_source.as_deref(), Some("filename"));
        assert!(fixed.file_path.starts_with("2023/01 - January/"));
        assert!(dir.path().join(&fixed.file_path).exists());
        assert!(dir.path().join("2001/05 - May/IMG_20230101_003000_2.jpg").exists());
        assert!(check_dates(archive, &db, |_, _| {}).unwrap().is_empty());
    }
}
