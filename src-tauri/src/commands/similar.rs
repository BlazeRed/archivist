use std::cmp::Reverse;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use rayon::prelude::*;
use crate::db::image::Image;
use crate::db::Database;
use crate::error::AppError;
use crate::similar::{fingerprint, group, Limits, Shot};

/// Chosen by the user on real photos with `examples/similar_trial.rs`.
const LIMITS: Limits = Limits { copy_bits: 3, burst_bits: 14, burst_secs: 10 };

/// Groups of similar live photos, best one first in each (the one suggested to keep), newest
/// group first. Only reads the archive; fingerprints are cached in the DB.
pub fn find_similar(archive_path: &str, db: &Database, on_progress: impl Fn(usize, usize) + Sync) -> Result<Vec<Vec<Image>>, AppError> {
    let mut images: Vec<Image> = db.get_all_images()?
        .into_iter()
        .filter(|img| img.media_type == "image" && img.thumbnail_path.is_some())
        .collect();
    let known = missing_fingerprints(archive_path, db, &images, on_progress)?;
    images.sort_by_cached_key(keep_order);

    let (images, shots): (Vec<Image>, Vec<Shot>) = images
        .into_iter()
        .filter_map(|img| {
            let fingerprint = known.get(&img.id).copied().flatten()?;
            let time = reliable_time(&img);
            Some((img, Shot { fingerprint, time }))
        })
        .unzip();

    let kept = db.get_similar_kept()?;
    let is_kept = |a: usize, b: usize| {
        let (a, b) = (images[a].id.clone(), images[b].id.clone());
        kept.contains(&if a < b { (a, b) } else { (b, a) })
    };
    let mut groups: Vec<Vec<Image>> = group(&shots, LIMITS, is_kept)
        .into_iter()
        .map(|members| members.into_iter().map(|i| images[i].clone()).collect())
        .collect();
    groups.sort_by(|a, b| b[0].taken_at.cmp(&a[0].taken_at));
    Ok(groups)
}

/// Computes and saves the fingerprints not in the DB yet, then returns them all.
fn missing_fingerprints(
    archive_path: &str,
    db: &Database,
    images: &[Image],
    on_progress: impl Fn(usize, usize) + Sync,
) -> Result<std::collections::HashMap<String, Option<u64>>, AppError> {
    let mut known = db.get_fingerprints()?;
    let missing: Vec<&Image> = images.iter().filter(|img| !known.contains_key(&img.id)).collect();
    let total = missing.len();
    let done = AtomicUsize::new(0);
    let computed: Vec<(String, Option<u64>)> = missing
        .par_iter()
        .filter_map(|img| {
            let thumbnail = Path::new(archive_path).join(img.thumbnail_path.as_ref()?);
            // An unreadable thumbnail is not saved: it is tried again next time
            let result = image::open(thumbnail).ok().map(|picture| (img.id.clone(), fingerprint(&picture)));
            on_progress(done.fetch_add(1, Ordering::SeqCst) + 1, total);
            result
        })
        .collect();
    db.save_fingerprints(&computed)?;
    known.extend(computed);
    Ok(known)
}

/// Best first: favourites (never suggested for the Trash over another photo), then more
/// pixels, original camera data, bigger file. The id makes the order stable.
fn keep_order(img: &Image) -> impl Ord {
    let pixels = i64::from(img.width.unwrap_or(0)) * i64::from(img.height.unwrap_or(0));
    (Reverse(img.is_favourite), Reverse(pixels), Reverse(img.has_exif), Reverse(img.file_size), img.id.clone())
}

/// Capture time in seconds, if it is a real one: a file's own date is when it was copied, and
/// exact midnight means the filename only had the day (WhatsApp).
fn reliable_time(img: &Image) -> Option<i64> {
    if img.date_source.as_deref() == Some("mtime") { return None; }
    let taken = chrono::DateTime::parse_from_rfc3339(img.taken_at.as_deref()?).ok()?.timestamp();
    (taken % 86_400 != 0).then_some(taken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::image::tests::new_image;
    use crate::db::image::NewImage;

    #[test]
    fn suggests_the_best_copy_and_remembers_kept_groups() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().to_str().unwrap();
        let db = Database::new(&dir.path().join(".archivist/archivist.db")).unwrap();
        let picture = |shade: fn(u32, u32) -> u8, file: &str| {
            let rel = format!(".archivist/thumbnails/{file}.jpg");
            let path = dir.path().join(&rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            image::GrayImage::from_fn(300, 200, |x, y| image::Luma([shade(x, y)])).save(path).unwrap();
            Some(rel)
        };
        let waves = |x: u32, y: u32| (128.0 + 100.0 * (x as f32 / 40.0 + y as f32 / 60.0).sin()) as u8;
        let slope = |x: u32, _: u32| (x * 255 / 300) as u8;
        for (id, width, thumbnail_path) in [
            ("small", 890, picture(waves, "small")),
            ("large", 4000, picture(waves, "large")),
            ("other", 4000, picture(slope, "other")),
        ] {
            db.insert_image(&NewImage { width: Some(width), height: Some(width / 2), thumbnail_path, ..new_image(id) }).unwrap();
        }
        let find = || -> Vec<Vec<String>> {
            find_similar(archive, &db, |_, _| {}).unwrap().into_iter().map(|g| g.into_iter().map(|i| i.id).collect()).collect()
        };

        assert_eq!(find(), vec![vec!["large".to_string(), "small".to_string()]]);
        assert_eq!(db.get_fingerprints().unwrap().len(), 3);

        db.set_image_favourite("small", true).unwrap();
        assert_eq!(find()[0][0], "small", "a favourite is never suggested for the Trash");

        db.keep_similar(&["large".to_string(), "small".to_string()]).unwrap();
        assert!(find().is_empty());
    }

    #[test]
    fn guessed_times_are_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(&dir.path().join("a.db")).unwrap();
        let time = |taken_at: &str, source: &str| {
            db.insert_image(&NewImage { taken_at: Some(taken_at.into()), date_source: Some(source.into()), ..new_image("x") }).unwrap();
            reliable_time(&db.get_image("x").unwrap().unwrap())
        };
        assert!(time("2020-05-05T10:00:01+00:00", "exif").is_some());
        assert!(time("2020-05-05T10:00:01+00:00", "mtime").is_none());
        assert!(time("2020-05-05T00:00:00+00:00", "filename").is_none());
    }
}
