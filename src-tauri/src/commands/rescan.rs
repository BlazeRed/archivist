use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use serde::Serialize;
use rayon::prelude::*;
use tauri::Emitter;
use crate::error::AppError;
use crate::db::Database;
use crate::exif::{self, ExifResult};
use crate::commands::import::{destination_path, classify_media};
use crate::commands::trash::TRASH_DIR;
use crate::hasher;
use crate::thumbnail::{self, ThumbnailSize};

#[derive(Debug, Serialize)]
pub struct RescanResult {
    pub added: usize,
    pub missing: Vec<MissingImage>,
    pub repaired: usize,
    pub moved: usize,
    /// Known files found at a new path (moved by the user): their rows now point there
    pub relinked: usize,
    /// Files changed in place (edited): size, thumbnail and the like were read again
    pub refreshed: usize,
    /// Rows removed because another row pointed at the same file
    pub merged: usize,
    /// Paths of files and folders that could not be read: nothing is known about what they hold
    pub unreadable: Vec<String>,
    pub thumbnailed: usize,
    /// Viewer copies created for archived RAW and HEIC photos
    pub previews: usize,
    pub folders_removed: usize,
    pub gps_repaired: usize,
}

/// A DB record whose file could not be found on disk during rescan.
/// Never deleted automatically — the caller must confirm via `remove_missing_images`.
#[derive(Debug, Serialize)]
pub struct MissingImage {
    pub id: String,
    pub filename: String,
}

struct DiscoveredFile {
    original_path: PathBuf,
    id: String,
    exif_result: ExifResult,
    dims: (Option<u32>, Option<u32>),
    duration_ms: Option<i64>,
    video_creation_time: Option<chrono::DateTime<chrono::Utc>>,
    file_size: Option<i64>,
    filename: String,
    media_type: String,
    codec: Option<String>,
    rotation: Option<i32>,
    latitude: Option<f64>,
    longitude: Option<f64>,
}

enum FoundFile {
    New(DiscoveredFile),
    /// A row points at this path, but the content is no longer the one it was made from
    Changed(DiscoveredFile),
    /// Hash already in the DB, at a path no row points at
    Known(String, PathBuf),
}

/// `on_progress(step, current, total)`: steps are `reading` (new and changed files), `adding` (new ones),
/// `previews` (missing viewer copies), then `finishing` (other repairs, no count).
pub fn rescan_archive(
    archive_path: &str,
    db: &Database,
    on_progress: impl Fn(&str, usize, usize) + Sync,
) -> Result<RescanResult, AppError> {
    let root = Path::new(archive_path);

    if !root.exists() {
        return Err(AppError::ArchiveNotFound {
            path: archive_path.to_string(),
        });
    }

    let mut unreadable: Vec<String> = Vec::new();
    forget_lost_cache(root, db)?;
    let merged = merge_double_rows(root, db)?;

    // Phase 1: files to read. One a row already points at is skipped while its size is the
    // stored one; a different size means other content.
    // ponytail: a change that keeps the exact byte count goes unnoticed; compare mtime too if it ever matters
    let owned: HashMap<PathBuf, Option<i64>> = db.get_all_images()?
        .into_iter()
        .map(|img| (root.join(img.file_path), img.file_size))
        .collect();
    let checked: Vec<Result<Option<PathBuf>, PathBuf>> = collect_image_paths(root, &mut unreadable)?
        .into_par_iter()
        // Opened, not just listed: a file that cannot be read must end up in the report
        .map(|path| match fs::File::open(&path).and_then(|f| f.metadata()) {
            // No stored size: nothing says it changed
            Ok(meta) if owned.get(&path).is_some_and(|size| size.is_none_or(|s| s == meta.len() as i64)) => Ok(None),
            Ok(_) => Ok(Some(path)),
            Err(_) => Err(path),
        })
        .collect();
    let mut candidates: Vec<PathBuf> = Vec::new();
    for c in checked {
        match c {
            Ok(path) => candidates.extend(path),
            Err(path) => unreadable.push(path.to_string_lossy().to_string()),
        }
    }

    // Phase 2: parallel hash + metadata. A known hash at a path of its own needs no metadata
    let started = AtomicUsize::new(0);
    let read: Vec<Result<FoundFile, PathBuf>> = candidates
        .par_iter()
        .map(|path| {
            on_progress("reading", started.fetch_add(1, Ordering::SeqCst) + 1, candidates.len());
            let id = compute_image_id(path).map_err(|_| path.clone())?;
            let is_owned = owned.contains_key(path);
            if !is_owned && db.image_exists(&id).map_err(|_| path.clone())? {
                return Ok(FoundFile::Known(id, path.clone()));
            }
            let file = read_file(path, id).ok_or_else(|| path.clone())?;
            Ok(if is_owned { FoundFile::Changed(file) } else { FoundFile::New(file) })
        })
        .collect();
    let (mut known, mut changed, mut discovered) = (Vec::new(), Vec::new(), Vec::new());
    for r in read {
        match r {
            Ok(FoundFile::Known(id, path)) => known.push((id, path)),
            Ok(FoundFile::Changed(file)) => changed.push(file),
            Ok(FoundFile::New(file)) => discovered.push(file),
            Err(path) => unreadable.push(path.to_string_lossy().to_string()),
        }
    }

    let content: HashMap<PathBuf, String> = changed.iter().map(|f| (f.original_path.clone(), f.id.clone())).collect();
    let relinked = relink_replaced_files(archive_path, db, &changed, &content)?
        + relink_moved_files(archive_path, db, known, &content)?;
    let refreshed = refresh_changed_files(archive_path, db, changed, &mut discovered)?;

    // Phase 3: serial — relocate + thumbnail + DB insert
    let mut added = 0usize;
    let mut moved = 0usize;

    let new_files = discovered.len();
    for (i, disc) in discovered.into_iter().enumerate() {
        on_progress("adding", i + 1, new_files);
        let has_exif = disc.exif_result.has_exif();
        // `video_creation_time` is None for photos
        let (taken_at, date_source) = exif::resolve_date(&disc.exif_result, disc.video_creation_time);

        let (final_path, rel_path) = if let Some((new_abs, new_rel)) =
            relocate_if_misplaced(archive_path, &disc.original_path, &taken_at, &disc.filename)
        {
            moved += 1;
            (new_abs, new_rel)
        } else {
            let rel = disc.original_path
                .strip_prefix(archive_path)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| disc.original_path.to_string_lossy().to_string());
            (disc.original_path.clone(), rel)
        };

        let final_filename = final_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| disc.filename.clone());

        let web_path = web_path_of(archive_path, &disc, &final_path, &rel_path);
        let thumbnail_path = ensure_thumbnail(archive_path, &disc.id, &final_path);

        let new_image = crate::db::image::NewImage {
            id: disc.id,
            filename: final_filename,
            file_path: rel_path,
            taken_at,
            width: disc.dims.0.map(|w| w as i32),
            height: disc.dims.1.map(|h| h as i32),
            file_size: disc.file_size,
            has_exif,
            date_source,
            thumbnail_path,
            media_type: disc.media_type,
            duration_ms: disc.duration_ms,
            codec: disc.codec,
            rotation: disc.rotation,
            web_path,
            latitude: disc.latitude,
            longitude: disc.longitude,
        };

        db.insert_image(&new_image)?;
        added += 1;
    }

    // Before the thumbnails, which are then made from these copies
    let previews = repair_missing_viewer_copies(archive_path, db, &on_progress)?;

    on_progress("finishing", 0, 0);

    // Detect (but never auto-delete) DB entries whose file is gone from disk.
    // Deletion requires explicit user confirmation via `remove_missing_images`.
    let all_paths = db.get_all_image_paths()?;
    let mut missing = Vec::new();
    for (id, rel_path) in all_paths {
        let abs = Path::new(archive_path).join(&rel_path);
        if super::is_gone(&abs) {
            let filename = Path::new(&rel_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or(rel_path);
            missing.push(MissingImage { id, filename });
        }
    }

    // Repair: re-extract EXIF for images that lack it
    let (repaired, repair_moved) = repair_missing_exif_dates(archive_path, db)?;
    moved += repair_moved;

    // Thumbnails: generate for images that lack one
    let thumbnailed = repair_missing_thumbnails(archive_path, db)?;

    // Backfill: update metadata for existing videos that have null width (imported before video_meta support)
    backfill_video_metadata(archive_path, db)?;

    // Backfill: extract GPS for images imported before this feature existed
    let gps_repaired = repair_missing_gps(archive_path, db)?;

    let folders_removed = remove_empty_dirs(root)?;
    unreadable.sort();
    Ok(RescanResult { added, missing, repaired, moved, relinked, refreshed, merged, unreadable, thumbnailed, previews, folders_removed, gps_repaired })
}

/// Everything Archivist stores about a file. `None` if its name is not valid Unicode.
fn read_file(path: &Path, id: String) -> Option<DiscoveredFile> {
    let filename = path.file_name()?.to_str()?.to_string();
    let media_type = classify_media(path).unwrap_or("image").to_string();
    let exif_result = exif::extract_date(path);
    let is_video = media_type == "video";
    let (dims, duration_ms, video_creation_time, codec, rotation) = if is_video {
        let vm = crate::video_meta::parse_video_meta(path);
        ((vm.width, vm.height), vm.duration_ms, vm.creation_time, vm.codec, vm.rotation)
    } else {
        (get_image_dimensions(path).unwrap_or((None, None)), None, None, None, None)
    };
    let file_size = fs::metadata(path).ok().map(|m| m.len() as i64);
    let (latitude, longitude) = if is_video { None } else { exif::extract_gps(path) }.unzip();
    Some(DiscoveredFile { original_path: path.to_path_buf(), id, exif_result, dims, duration_ms, video_creation_time, file_size, filename, media_type, codec, rotation, latitude, longitude })
}

/// Thumbnails and viewer copies deleted from `.archivist/`: forgotten here, made again later.
fn forget_lost_cache(root: &Path, db: &Database) -> Result<(), AppError> {
    let images = db.get_all_images()?.into_iter().chain(db.get_trashed_images()?);
    for cached in images.flat_map(|img| [img.thumbnail_path, img.web_path]).flatten() {
        if cached.starts_with(".archivist/") && super::is_gone(&root.join(&cached)) {
            db.forget_cached_file(&cached)?;
        }
    }
    Ok(())
}

/// Older versions could leave two rows on one file: the user would take one for a spare copy
/// and trash the only file. The row made from the file's present content stays.
fn merge_double_rows(root: &Path, db: &Database) -> Result<usize, AppError> {
    let mut by_path: HashMap<String, Vec<crate::db::image::Image>> = HashMap::new();
    for img in db.get_all_images()? {
        by_path.entry(img.file_path.clone()).or_default().push(img);
    }
    let mut merged = 0usize;
    for (rel, mut rows) in by_path {
        if rows.len() < 2 { continue; }
        // Unreadable or gone: no way to tell which row is right, leave them
        let Ok(hash) = compute_image_id(&root.join(&rel)) else { continue };
        rows.sort_by_key(|img| (img.id != hash, !img.id.starts_with(&hash), img.imported_at.clone()));
        for extra in &rows[1..] {
            db.merge_image_rows(&extra.id, &rows[0].id)?;
            crate::commands::trash::remove_unused_cache(root, extra, db)?;
            merged += 1;
        }
    }
    Ok(merged)
}

/// Whether the file a row points at is no longer the one with this hash.
/// `content`: hash now found at each path whose file changed.
fn has_lost_its_file(path: &Path, hash: &str, content: &HashMap<PathBuf, String>) -> bool {
    super::is_gone(path) || content.get(path).is_some_and(|now| now != hash)
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok().map(|p| p.to_string_lossy().to_string())
}

/// An archived photo now sits where another one was (moved over it, or the two swapped names):
/// the two rows swap paths. If the other photo is really gone, its row is then reported missing.
fn relink_replaced_files(
    archive_path: &str,
    db: &Database,
    changed: &[DiscoveredFile],
    content: &HashMap<PathBuf, String>,
) -> Result<usize, AppError> {
    let root = Path::new(archive_path);
    let mut relinked = 0usize;
    for file in changed {
        let Some(owner) = row_at(root, &file.original_path, db)? else { continue };
        let Some(img) = db.get_image(&file.id)? else { continue };
        if owner.id == img.id || !has_lost_its_file(&root.join(&img.file_path), &img.id, content) { continue; }

        db.set_image_location(&owner.id, &img.file_path, &img.filename, None)?;
        db.set_image_location(&img.id, &owner.file_path, &owner.filename, None)?;
        if let Some((_, rel)) = relocate_if_misplaced(archive_path, &file.original_path, &img.taken_at, &owner.filename) {
            let name = Path::new(&rel).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(owner.filename);
            db.set_image_location(&img.id, &rel, &name, None)?;
        }
        relinked += 1;
    }
    Ok(relinked)
}

/// The live row pointing at `path`. Rows written on Windows mix `/` and `\\`, so both spellings are tried.
fn row_at(root: &Path, path: &Path, db: &Database) -> Result<Option<crate::db::image::Image>, AppError> {
    let Some(rel) = relative(root, path) else { return Ok(None) };
    if let Some(img) = db.get_live_image_at(&rel)? { return Ok(Some(img)); }
    let Some((dir, name)) = rel.rsplit_once(std::path::MAIN_SEPARATOR) else { return Ok(None) };
    db.get_live_image_at(&format!("{dir}/{name}"))
}

/// Photos edited in place keep their row (groups, favourite, date); what is read from the file
/// is updated. A path whose row was just relinked elsewhere holds a new photo: added to `discovered`.
fn refresh_changed_files(
    archive_path: &str,
    db: &Database,
    changed: Vec<DiscoveredFile>,
    discovered: &mut Vec<DiscoveredFile>,
) -> Result<usize, AppError> {
    let root = Path::new(archive_path);
    let mut refreshed = 0usize;
    for file in changed {
        let Some(img) = row_at(root, &file.original_path, db)? else {
            if !db.image_exists(&file.id)? { discovered.push(file); }
            continue;
        };
        if img.id == file.id && img.file_size == file.file_size { continue; }

        // Cached files are named after the content, so they never replace the ones of a "Keep both" copy
        let web_path = web_path_of(archive_path, &file, &file.original_path, &img.file_path);
        let thumbnail_path = ensure_thumbnail(archive_path, &file.id, &file.original_path);
        db.refresh_image(&crate::db::image::NewImage {
            id: img.id.clone(),
            filename: img.filename.clone(),
            file_path: img.file_path.clone(),
            taken_at: img.taken_at.clone(),
            width: file.dims.0.map(|w| w as i32),
            height: file.dims.1.map(|h| h as i32),
            file_size: file.file_size,
            has_exif: file.exif_result.has_exif(),
            date_source: img.date_source.clone(),
            thumbnail_path,
            media_type: file.media_type,
            duration_ms: file.duration_ms,
            codec: file.codec,
            rotation: file.rotation,
            web_path,
            latitude: file.latitude,
            longitude: file.longitude,
        })?;
        crate::commands::trash::remove_unused_cache(root, &img, db)?;
        refreshed += 1;
    }
    Ok(refreshed)
}

/// What the viewer plays or shows instead of the file: the file itself for a playable video,
/// a new JPEG copy for RAW and HEIC, nothing otherwise.
fn web_path_of(archive_path: &str, file: &DiscoveredFile, path: &Path, rel: &str) -> Option<String> {
    if file.media_type == "video" {
        crate::video_meta::is_web_compatible(&file.codec, path).then(|| rel.to_string())
    } else if thumbnail::needs_viewer_copy(path) {
        thumbnail::store_viewer_copy(archive_path, &file.id, path)
    } else {
        None
    }
}

/// Files whose hash is already in the DB but whose row points to a path that no longer
/// exists were moved by the user (or out of `Trash/` by hand): point the row at them,
/// keeping groups and favourite, instead of reporting it "missing" (whose confirmation
/// would delete the row). Moved files follow the date-folder layout like new ones.
/// A file whose row still finds its own path is a true duplicate copy and is left alone.
// ponytail: matches by exact id only; a moved "Keep both" copy (id `hash_name`) still shows as missing.
fn relink_moved_files(
    archive_path: &str,
    db: &Database,
    known: Vec<(String, PathBuf)>,
    content: &HashMap<PathBuf, String>,
) -> Result<usize, AppError> {
    let root = Path::new(archive_path);
    let mut relinked = 0usize;
    for (id, path) in known {
        let Some(img) = db.get_image(&id)? else { continue };
        if !has_lost_its_file(&root.join(&img.file_path), &id, content) { continue; }

        let filename = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let final_path = relocate_if_misplaced(archive_path, &path, &img.taken_at, &filename)
            .map(|(abs, _)| abs)
            .unwrap_or(path);
        let Ok(rel) = final_path.strip_prefix(root) else { continue };
        let final_name = final_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(filename);
        // Found outside Trash/ (rescan never walks it), so it is live again
        db.set_image_location(&id, &rel.to_string_lossy(), &final_name, None)?;
        relinked += 1;
    }
    Ok(relinked)
}

#[derive(Debug, Serialize)]
pub struct RegenerateThumbnailsResult {
    pub regenerated: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Serialize)]
struct RegenProgressPayload {
    current: usize,
    total: usize,
}

/// Force-rebuilds every image thumbnail from its source file, overwriting
/// the existing JPEG in place. Used after a thumbnail-generation bugfix
/// (e.g. EXIF orientation) to fix thumbnails that already exist on disk —
/// `rescan_archive`'s own thumbnail repair only fills in *missing* ones.
/// Each one is written where its row already points, so this never touches the DB. Videos are skipped: their thumbnails are
/// ffmpeg frame grabs, unaffected by EXIF-orientation bugs.
// ponytail: no isolated unit test here (needs a `tauri::AppHandle` for the
// progress emit, which means enabling tauri's "test"/mock_app feature just
// for this) — matches this file's existing convention of not unit-testing
// batch helpers (`ensure_thumbnail`, `repair_missing_thumbnails`,
// `backfill_video_metadata` have none either). The per-item logic it calls
// (`generate_thumbnail` + `apply_exif_orientation`) is unit-tested directly
// in thumbnail.rs. Add a mock_app-based test if this function grows real
// branching logic beyond "loop, overwrite, count".
pub fn regenerate_thumbnails(
    archive_path: &str,
    db: &Database,
    app: &tauri::AppHandle,
) -> Result<RegenerateThumbnailsResult, AppError> {
    // Keyed by thumbnail: "Keep both" copies share one, which must be written once. An edited
    // photo's thumbnail is not named after its id, so the stored path decides.
    let images: HashMap<String, String> = db.get_all_images()?
        .into_iter()
        .filter(|img| img.media_type == "image")
        .map(|img| (img.thumbnail_path.unwrap_or_else(|| format!(".archivist/thumbnails/{}.jpg", img.id)), img.file_path))
        .collect();

    let thumb_dir = Path::new(archive_path).join(".archivist/thumbnails");
    fs::create_dir_all(&thumb_dir).map_err(|e| AppError::FileWrite {
        path: thumb_dir.to_string_lossy().to_string(),
        message: e.to_string(),
    })?;

    let total = images.len();
    let counter = AtomicUsize::new(0);
    let size = ThumbnailSize::medium();

    let results: Vec<bool> = images
        .par_iter()
        .map(|(thumbnail, file_path)| {
            let source = Path::new(archive_path).join(file_path);
            let dest = Path::new(archive_path).join(thumbnail);
            let ok = thumbnail::generate_thumbnail(&source, &dest, &size).is_ok();

            let current = counter.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = app.emit("regen_thumbnails_progress", RegenProgressPayload { current, total });

            ok
        })
        .collect();

    let regenerated = results.iter().filter(|ok| **ok).count();
    let failed = results.len() - regenerated;

    Ok(RegenerateThumbnailsResult { regenerated, failed })
}

/// Deletes DB records for images the user has explicitly confirmed are gone.
/// Called only after the frontend shows `RescanResult.missing` and the user confirms.
pub fn remove_missing_images(ids: &[String], db: &Database) -> Result<usize, AppError> {
    for id in ids {
        db.delete_image(id)?;
    }
    Ok(ids.len())
}

/// Settings key marking the one-time backfill below as done for this archive.
const BACKFILL_DONE: &str = "backfill_exif_gps_v1";

/// One-time backfill (EXIF dates, GPS) for rows imported before those were extracted.
/// Runs once per archive, not on every open: it re-reads every file lacking EXIF or GPS
/// (all videos, PNGs, most photos), which made opening a large archive slow each time.
/// Rescan runs the same repairs on demand.
pub fn run_migrations(archive_path: &str, db: &Database) -> Result<(), AppError> {
    if db.get_setting(BACKFILL_DONE)?.is_some() {
        return Ok(());
    }
    repair_missing_exif_dates(archive_path, db)?;
    repair_missing_gps(archive_path, db)?;
    db.set_setting(BACKFILL_DONE, "1")
}

/// Media files of the archive. Fails only if the archive itself cannot be listed: folders inside
/// it that cannot be read are added to `unreadable` and skipped.
fn collect_image_paths(root: &Path, unreadable: &mut Vec<String>) -> Result<Vec<PathBuf>, AppError> {
    let mut paths = Vec::new();
    collect_image_paths_inner(root, &mut paths, unreadable)?;
    // Made by Linux at the root of every ext4 disk, closed to users by design: not worth a report
    let system = root.join("lost+found").to_string_lossy().to_string();
    unreadable.retain(|path| *path != system);
    Ok(paths)
}

fn collect_image_paths_inner(dir: &Path, paths: &mut Vec<PathBuf>, unreadable: &mut Vec<String>) -> Result<(), AppError> {
    let entries = fs::read_dir(dir).map_err(|e| AppError::FileRead {
        path: dir.to_string_lossy().to_string(),
        message: e.to_string(),
    })?;

    for entry in entries {
        let Ok(entry) = entry else {
            unreadable.push(dir.to_string_lossy().to_string());
            continue;
        };
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) { // never follows symlinks (loops)
            let dir_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // Trashed files must stay put: relocating them would silently restore them
            if dir_name == ".archivist" || dir_name == TRASH_DIR { continue; }
            if collect_image_paths_inner(&path, paths, unreadable).is_err() {
                unreadable.push(path.to_string_lossy().to_string());
            }
        } else if is_image_file(&path) {
            paths.push(path);
        }
    }
    Ok(())
}

fn ensure_thumbnail(archive_root: &str, image_id: &str, image_path: &Path) -> Option<String> {
    let rel = format!(".archivist/thumbnails/{}.jpg", image_id);
    let thumb_abs = Path::new(archive_root)
        .join(".archivist/thumbnails")
        .join(format!("{}.jpg", image_id));

    if thumb_abs.exists() {
        return Some(rel);
    }

    // Quicker than decoding the RAW or HEIC again
    let viewer_copy = Path::new(archive_root).join(thumbnail::viewer_copy_path(image_id));
    let image_path = if viewer_copy.exists() { viewer_copy.as_path() } else { image_path };

    let size = ThumbnailSize::medium();
    if classify_media(image_path) == Some("video") {
        match thumbnail::generate_video_thumbnail(image_path, &thumb_abs, &size) {
            Ok(()) => Some(rel),
            Err(_) => None,
        }
    } else {
        match thumbnail::generate_thumbnail(image_path, &thumb_abs, &size) {
            Ok(()) => Some(rel),
            Err(_) => None,
        }
    }
}

/// RAW and HEIC photos archived before Archivist could show them.
fn repair_missing_viewer_copies(
    archive_path: &str,
    db: &Database,
    on_progress: &(impl Fn(&str, usize, usize) + Sync),
) -> Result<usize, AppError> {
    let missing: Vec<(String, PathBuf)> = db.get_photos_without_web_path()?
        .into_iter()
        .map(|(id, rel)| (id, Path::new(archive_path).join(rel)))
        .filter(|(_, path)| thumbnail::needs_viewer_copy(path) && path.exists())
        .collect();

    let started = AtomicUsize::new(0);
    let copies: Vec<(&String, &PathBuf, String)> = missing
        .par_iter()
        .filter_map(|(id, path)| {
            on_progress("previews", started.fetch_add(1, Ordering::SeqCst) + 1, missing.len());
            Some((id, path, thumbnail::store_viewer_copy(archive_path, id, path)?))
        })
        .collect();

    for (id, path, web_path) in &copies {
        db.update_web_path(id, web_path)?;
        // The copy of a HEIC is full size; the one of a RAW is often smaller than the photo
        if crate::heif::is_heif(path) {
            if let Ok((width, height)) = image::image_dimensions(Path::new(archive_path).join(web_path)) {
                db.fill_image_size(id, width, height)?;
            }
        }
    }
    Ok(copies.len())
}

fn repair_missing_thumbnails(archive_path: &str, db: &Database) -> Result<usize, AppError> {
    let no_thumb = db.get_images_without_thumbnail()?;

    // Phase: parallel thumbnail generation
    let results: Vec<(String, Option<String>)> = no_thumb
        .par_iter()
        .filter_map(|(id, rel_path)| {
            let abs = Path::new(archive_path).join(rel_path);
            if !abs.exists() { return None; }
            let thumb_rel = ensure_thumbnail(archive_path, id, &abs);
            Some((id.clone(), thumb_rel))
        })
        .collect();

    // Serial DB updates
    let mut thumbnailed = 0usize;
    for (id, thumb_rel) in results {
        if let Some(rel) = thumb_rel {
            db.update_thumbnail_path(&id, &rel)?;
            thumbnailed += 1;
        }
    }

    Ok(thumbnailed)
}

fn repair_missing_exif_dates(archive_path: &str, db: &Database) -> Result<(usize, usize), AppError> {
    let no_exif = db.get_images_without_exif()?;

    // Phase: parallel EXIF re-extraction (only keep results where real EXIF found)
    let extracted: Vec<(String, PathBuf, ExifResult)> = no_exif
        .par_iter()
        .filter_map(|(id, rel_path)| {
            let abs = Path::new(archive_path).join(rel_path);
            if !abs.exists() { return None; }
            let result = exif::extract_date(&abs);
            if matches!(result, ExifResult::FromExif(_)) {
                Some((id.clone(), abs, result))
            } else {
                None
            }
        })
        .collect();

    // Serial: DB update + relocation
    let mut repaired = 0usize;
    let mut moved = 0usize;

    for (id, abs, exif_result) in extracted {
        let dt = match &exif_result {
            ExifResult::FromExif(dt) => *dt,
            _ => unreachable!(),
        };
        let taken_at_str = Some(dt.to_rfc3339());
        db.update_image_date(&id, Some(dt), true, Some("exif".to_string()))?;
        repaired += 1;

        let filename = abs.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if let Some((_, new_rel)) = relocate_if_misplaced(archive_path, &abs, &taken_at_str, &filename) {
            db.update_image_path(&id, &new_rel)?;
            moved += 1;
        }
    }

    Ok((repaired, moved))
}

fn repair_missing_gps(archive_path: &str, db: &Database) -> Result<usize, AppError> {
    let no_gps = db.get_images_without_gps()?;

    let extracted: Vec<(String, f64, f64)> = no_gps
        .par_iter()
        .filter_map(|(id, rel_path)| {
            let abs = Path::new(archive_path).join(rel_path);
            if !abs.exists() { return None; }
            let (lat, lon) = exif::extract_gps(&abs)?;
            Some((id.clone(), lat, lon))
        })
        .collect();

    let mut repaired = 0usize;
    for (id, lat, lon) in extracted {
        db.update_image_gps(&id, Some(lat), Some(lon))?;
        repaired += 1;
    }
    Ok(repaired)
}

pub(crate) fn unique_dest(dir: &Path, filename: &str) -> PathBuf {
    let dest = dir.join(filename);
    if !dest.exists() { return dest; }
    let stem = Path::new(filename).file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext  = Path::new(filename).extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut i = 1u32;
    loop {
        let name = if ext.is_empty() {
            format!("{stem}-{i}")
        } else {
            format!("{stem}-{i}.{ext}")
        };
        let candidate = dir.join(&name);
        if !candidate.exists() { return candidate; }
        i += 1;
    }
}

fn relocate_if_misplaced(
    archive_root: &str,
    abs_path: &Path,
    taken_at: &Option<String>,
    filename: &str,
) -> Option<(PathBuf, String)> {
    let expected_folder = destination_path(archive_root, taken_at);
    let expected_dir = Path::new(&expected_folder);
    let current_dir = abs_path.parent()?;

    if current_dir == expected_dir {
        return None;
    }

    fs::create_dir_all(expected_dir).ok()?;
    let dest = unique_dest(expected_dir, filename);
    fs::rename(abs_path, &dest).ok()?;
    crate::sidecar::move_along(abs_path, &dest);

    let new_rel = dest.strip_prefix(archive_root)
        .map(|p| p.to_string_lossy().to_string())
        .ok()?;
    Some((dest, new_rel))
}

fn is_image_file(path: &Path) -> bool {
    classify_media(path).is_some()
}

fn collect_dirs_inner(dir: &Path, dirs: &mut Vec<PathBuf>) -> Result<(), AppError> {
    let entries = fs::read_dir(dir).map_err(|e| AppError::FileRead {
        path: dir.to_string_lossy().to_string(),
        message: e.to_string(),
    })?;
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) { // never follows symlinks (loops)
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == ".archivist" || name == TRASH_DIR { continue; }
            if collect_dirs_inner(&path, dirs).is_err() { continue; }
            dirs.push(path); // push after recursing = children before parents
        }
    }
    Ok(())
}

/// Removes empty folders of the archive layout (`YYYY`, `MM - Month`, `No Date`), left
/// behind when files move. Other empty folders are the user's: they stay.
fn remove_empty_dirs(root: &Path) -> Result<usize, AppError> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    collect_dirs_inner(root, &mut dirs)?;
    let mut removed = 0usize;
    for dir in dirs {
        let is_layout = dir.file_name().and_then(|n| n.to_str()).is_some_and(is_layout_folder);
        let is_empty = fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none());
        // Best-effort: a folder that can't be removed must not fail the whole rescan
        if is_layout && is_empty && fs::remove_dir(&dir).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Folder names `destination_path` creates: year, `MM - Month`, `No Date`.
fn is_layout_folder(name: &str) -> bool {
    let is_year = name.len() == 4 && name.bytes().all(|b| b.is_ascii_digit());
    let is_month = name.len() > 5
        && name.as_bytes()[..2].iter().all(|b| b.is_ascii_digit())
        && name[2..].starts_with(" - ");
    is_year || is_month || name == "No Date"
}

fn compute_image_id(path: &Path) -> Result<String, AppError> {
    hasher::compute_hash(path)
}

fn get_image_dimensions(path: &Path) -> Result<(Option<u32>, Option<u32>), AppError> {
    match thumbnail::get_image_dimensions(path) {
        Ok((w, h)) => Ok((Some(w), Some(h))),
        Err(_) => Ok((None, None)),
    }
}

fn backfill_video_metadata(archive_path: &str, db: &Database) -> Result<(), AppError> {
    let stubs = db.get_videos_without_metadata()?;
    for (id, rel_path) in stubs {
        let abs = Path::new(archive_path).join(&rel_path);
        if !abs.exists() { continue; }
        let vm = crate::video_meta::parse_video_meta(&abs);
        if vm.width.is_some() || vm.duration_ms.is_some() || vm.codec.is_some() {
            let rel_path_obj = Path::new(&rel_path);
            let web_path = if crate::video_meta::is_web_compatible(&vm.codec, rel_path_obj) {
                Some(rel_path.as_str())
            } else {
                None
            };
            let _ = db.update_video_meta_fields(
                &id,
                vm.width,
                vm.height,
                vm.duration_ms,
                vm.codec.as_deref(),
                vm.rotation,
                web_path,
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::image::NewImage;

    fn ghost_image(id: &str) -> NewImage {
        NewImage {
            id: id.to_string(),
            filename: format!("{id}.jpg"),
            file_path: format!("2026/01 - January/{id}.jpg"),
            taken_at: None,
            width: None,
            height: None,
            file_size: None,
            has_exif: false,
            date_source: None,
            thumbnail_path: None,
            media_type: "image".to_string(),
            duration_ms: None,
            codec: None,
            rotation: None,
            web_path: None,
            latitude: None,
            longitude: None,
        }
    }

    /// Regression test for the silent-deletion bug: a DB record whose file
    /// is missing from disk must be reported, never deleted, by a plain
    /// rescan. Deletion only happens via `remove_missing_images`, after the
    /// frontend has shown the user an explicit confirmation.
    /// Regression test: a file the user moved inside the archive was skipped (hash known)
    /// and its row reported "missing", whose confirmation deleted groups and favourite.
    #[test]
    fn rescan_relinks_moved_file_keeping_groups() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();

        let moved = archive_dir.path().join("misc/a.jpg");
        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::write(&moved, b"photo").unwrap();
        let id = compute_image_id(&moved).unwrap();
        db.insert_image(&NewImage {
            id: id.clone(),
            file_path: "2024/03 - March/a.jpg".into(), // where it was before the user moved it
            taken_at: Some("2024-03-10T12:00:00+00:00".into()),
            ..ghost_image("a")
        }).unwrap();
        let group = db.create_group("Trip").unwrap();
        db.add_image_to_group(&id, group).unwrap();
        db.set_image_favourite(&id, true).unwrap();

        let result = rescan_archive(&archive_path, &db, |_, _, _| {}).unwrap();

        assert_eq!((result.relinked, result.added), (1, 0));
        assert!(result.missing.is_empty());
        let img = db.get_image(&id).unwrap().unwrap();
        assert_eq!(img.file_path, "2024/03 - March/a.jpg", "relinked files follow the date layout");
        assert!(archive_dir.path().join("2024/03 - March/a.jpg").exists());
        assert!(img.is_favourite);
        assert_eq!(db.get_images_in_group(group).unwrap(), vec![id]);
    }

    /// The backfill re-reads every EXIF-less file: it must run once per archive, not on every open.
    #[test]
    fn migrations_run_once_per_archive() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();

        run_migrations(&archive_path, &db).unwrap();
        assert!(db.get_setting(BACKFILL_DONE).unwrap().is_some());

        // Running the backfill again would now fail on the missing table: the next open must skip it
        db.connection().execute("DROP TABLE images", []).unwrap();
        run_migrations(&archive_path, &db).expect("second open must not query images at all");
    }

    /// Rescan removes empty layout folders it left behind, never the user's own empty folders.
    #[test]
    fn rescan_removes_only_empty_layout_folders() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();
        for dir in ["2023/05 - May", "No Date", "Da sistemare", "2024/Viaggio"] {
            fs::create_dir_all(archive_dir.path().join(dir)).unwrap();
        }

        let result = rescan_archive(&archive_path, &db, |_, _, _| {}).unwrap();

        assert_eq!(result.folders_removed, 3); // 05 - May, then 2023, No Date
        assert!(archive_dir.path().join("Da sistemare").exists());
        assert!(archive_dir.path().join("2024/Viaggio").exists());
    }

    #[test]
    fn rescan_reports_each_step() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();
        image::DynamicImage::new_rgb8(8, 8).save(archive_dir.path().join("new.png")).unwrap();

        let steps = std::sync::Mutex::new(Vec::new());
        rescan_archive(&archive_path, &db, |step, current, total| {
            steps.lock().unwrap().push((step.to_string(), current, total));
        }).unwrap();

        let expected = [("reading", 1, 1), ("adding", 1, 1), ("finishing", 0, 0)].map(|(s, c, t)| (s.to_string(), c, t));
        assert_eq!(steps.into_inner().unwrap(), expected);
    }

    #[test]
    fn rescan_creates_missing_viewer_copies() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();
        // A RAW is anything with a JPEG inside
        let mut raw = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(64, 48).write_to(&mut raw, image::ImageFormat::Jpeg).unwrap();
        fs::write(archive_dir.path().join("old.nef"), raw.into_inner()).unwrap();
        let id = compute_image_id(&archive_dir.path().join("old.nef")).unwrap();
        db.insert_image(&NewImage { file_path: "old.nef".into(), filename: "old.nef".into(), ..ghost_image(&id) }).unwrap();

        let result = rescan_archive(&archive_path, &db, |_, _, _| {}).unwrap();

        assert_eq!(result.previews, 1);
        let web_path = db.get_image(&id).unwrap().unwrap().web_path.unwrap();
        assert!(archive_dir.path().join(web_path).exists());
        assert_eq!(rescan_archive(&archive_path, &db, |_, _, _| {}).unwrap().previews, 0);
    }

    #[test]
    fn rescan_reports_missing_without_deleting() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();

        db.insert_image(&ghost_image("ghost")).unwrap();

        let result = rescan_archive(&archive_path, &db, |_, _, _| {}).unwrap();

        assert_eq!(result.missing.len(), 1);
        assert_eq!(result.missing[0].id, "ghost");
        assert!(db.get_image("ghost").unwrap().is_some(), "rescan must not delete without explicit confirmation");
    }

    #[test]
    fn remove_missing_images_deletes_only_confirmed_ids() {
        let archive_dir = tempfile::tempdir().unwrap();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();

        db.insert_image(&ghost_image("ghost")).unwrap();
        db.insert_image(&ghost_image("keep")).unwrap();

        let removed = remove_missing_images(&["ghost".to_string()], &db).unwrap();

        assert_eq!(removed, 1);
        assert!(db.get_image("ghost").unwrap().is_none());
        assert!(db.get_image("keep").unwrap().is_some());
    }

    /// A file with no parseable EXIF must leave `latitude`/`longitude` as
    /// NULL rather than panicking or writing a bogus value — the repair pass
    /// safely no-ops for images it can't extract anything from.
    #[test]
    fn repair_missing_gps_safely_no_ops_without_exif() {
        let archive_dir = tempfile::tempdir().unwrap();
        let archive_path = archive_dir.path().to_str().unwrap().to_string();
        let db = Database::new(&archive_dir.path().join(".archivist/archivist.db")).unwrap();

        let rel = "2026/01 - January/no_gps.jpg";
        let abs = archive_dir.path().join(rel);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(&abs, b"not a real image, no exif here").unwrap();

        let mut img = ghost_image("no_gps");
        img.file_path = rel.to_string();
        db.insert_image(&img).unwrap();

        let repaired = repair_missing_gps(&archive_path, &db).unwrap();

        assert_eq!(repaired, 0);
        let stored = db.get_image("no_gps").unwrap().unwrap();
        assert!(stored.latitude.is_none());
        assert!(stored.longitude.is_none());
    }
}
