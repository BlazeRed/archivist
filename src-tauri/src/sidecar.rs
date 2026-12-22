//! `.xmp` files next to a RAW photo hold the edits made in Lightroom, darktable and similar.
//! They belong to the photo: wherever Archivist puts it, they follow.
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use crate::commands::import::copy_new;
use crate::raw::is_raw;

/// `IMG_1.xmp` (Lightroom)
fn by_stem(photo: &Path, ext: &str) -> PathBuf {
    photo.with_extension(ext)
}

/// `IMG_1.CR2.xmp` (darktable)
fn by_name(photo: &Path, ext: &str) -> PathBuf {
    let mut name: OsString = photo.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    PathBuf::from(name)
}

/// Sidecars of `photo` on disk, each with the path it takes once the photo is at `new_photo`.
/// A stem name already used there by another photo (`IMG_1.NEF` next to `IMG_1.CR2`)
/// becomes the unambiguous full-name form.
fn sidecar_moves(photo: &Path, new_photo: &Path) -> Vec<(PathBuf, PathBuf)> {
    if !is_raw(photo) { return Vec::new(); }
    let existing = |form: fn(&Path, &str) -> PathBuf| ["xmp", "XMP"].into_iter().map(|ext| form(photo, ext)).find(|p| p.exists());
    let mut moves = Vec::new();
    if let Some(from) = existing(by_name) {
        moves.push((from, by_name(new_photo, "xmp")));
    }
    if let Some(from) = existing(by_stem) {
        let to = by_stem(new_photo, "xmp");
        let to = if to.exists() { by_name(new_photo, "xmp") } else { to };
        moves.push((from, to));
    }
    moves
}

/// The sidecars of `photo` found on disk.
pub fn sidecars_of(photo: &Path) -> Vec<PathBuf> {
    sidecar_moves(photo, photo).into_iter().map(|(from, _)| from).collect()
}

/// Copies the sidecars of `photo` next to its copy. Returns the source paths copied;
/// on error the copies already made are removed.
pub fn copy_along(photo: &Path, new_photo: &Path) -> io::Result<Vec<PathBuf>> {
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (from, to) in sidecar_moves(photo, new_photo) {
        if let Err(e) = copy_new(&from.to_string_lossy(), &to) {
            for (_, copy) in &done { let _ = std::fs::remove_file(copy); }
            return Err(e);
        }
        done.push((from, to));
    }
    Ok(done.into_iter().map(|(from, _)| from).collect())
}

/// Moves the sidecars after their photo went from `photo` to `new_photo`. Best effort: the photo
/// is already in place, and a sidecar left behind is still on disk.
pub fn move_along(photo: &Path, new_photo: &Path) {
    if photo == new_photo { return; }
    for (from, to) in sidecar_moves(photo, new_photo) {
        if to.exists() { eprintln!("sidecar not moved, name taken: {}", to.display()); continue; }
        if let Err(e) = std::fs::rename(&from, &to) {
            eprintln!("sidecar not moved: {}: {e}", from.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) { std::fs::write(path, text).unwrap(); }
    fn read(path: &Path) -> String { std::fs::read_to_string(path).unwrap() }

    #[test]
    fn both_forms_follow_a_renamed_photo() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("IMG_1.CR2"), dir.path().join("IMG_1-1.CR2"));
        write(&dir.path().join("IMG_1.xmp"), "lightroom");
        write(&dir.path().join("IMG_1.CR2.xmp"), "darktable");

        move_along(&old, &new);

        assert_eq!(read(&dir.path().join("IMG_1-1.xmp")), "lightroom");
        assert_eq!(read(&dir.path().join("IMG_1-1.CR2.xmp")), "darktable");
        assert!(!dir.path().join("IMG_1.xmp").exists());
    }

    #[test]
    fn copy_never_overwrites_another_photos_sidecar() {
        let (src, dst) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        write(&src.path().join("IMG_1.xmp"), "mine");
        write(&dst.path().join("IMG_1.xmp"), "someone else's");

        let copied = copy_along(&src.path().join("IMG_1.CR2"), &dst.path().join("IMG_1.CR2")).unwrap();

        assert_eq!(copied, vec![src.path().join("IMG_1.xmp")]);
        assert_eq!(read(&dst.path().join("IMG_1.xmp")), "someone else's");
        assert_eq!(read(&dst.path().join("IMG_1.CR2.xmp")), "mine");
        assert!(src.path().join("IMG_1.xmp").exists());
    }

    #[test]
    fn a_jpeg_does_not_take_the_raws_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("IMG_1.xmp"), "raw edits");
        assert!(sidecars_of(&dir.path().join("IMG_1.jpg")).is_empty());
        assert_eq!(sidecars_of(&dir.path().join("IMG_1.dng")).len(), 1);
    }
}
