use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use chrono::Utc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Image {
    pub id: String,
    pub filename: String,
    pub file_path: String,
    pub taken_at: Option<String>,
    pub imported_at: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub file_size: Option<i64>,
    pub has_exif: bool,
    pub date_source: Option<String>,
    pub thumbnail_path: Option<String>,
    pub is_favourite: bool,
    pub media_type: String,
    pub duration_ms: Option<i64>,
    pub codec: Option<String>,
    pub rotation: Option<i32>,
    pub web_path: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Set while the file sits in `{archive}/Trash`; NULL for live images.
    pub trashed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewImage {
    pub id: String,
    pub filename: String,
    pub file_path: String,
    pub taken_at: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub file_size: Option<i64>,
    pub has_exif: bool,
    pub date_source: Option<String>,
    pub thumbnail_path: Option<String>,
    pub media_type: String,
    pub duration_ms: Option<i64>,
    pub codec: Option<String>,
    pub rotation: Option<i32>,
    pub web_path: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Image> {
    Ok(Image {
        id:            row.get(0)?,
        filename:      row.get(1)?,
        file_path:     row.get(2)?,
        taken_at:      row.get(3)?,
        imported_at:   row.get(4)?,
        width:         row.get(5)?,
        height:        row.get(6)?,
        file_size:     row.get(7)?,
        has_exif:      row.get::<_, i32>(8)? != 0,
        date_source:   row.get(9)?,
        thumbnail_path: row.get(10)?,
        is_favourite:  row.get::<_, i32>(11).unwrap_or(0) != 0,
        media_type:    row.get::<_, Option<String>>(12)?.unwrap_or_else(|| "image".to_string()),
        duration_ms:   row.get(13)?,
        codec:         row.get(14)?,
        rotation:      row.get(15)?,
        web_path:      row.get(16)?,
        latitude:      row.get(17)?,
        longitude:     row.get(18)?,
        trashed_at:    row.get(19)?,
    })
}

const SELECT_COLS: &str =
    "id, filename, file_path, taken_at, imported_at, width, height, file_size, has_exif, date_source, thumbnail_path, is_favourite, media_type, duration_ms, codec, rotation, web_path, latitude, longitude, trashed_at";

impl super::Database {
    /// Inserts, or updates the row in place when the id exists (import "Replace").
    /// Never `INSERT OR REPLACE`: that deletes the row first, and the FK cascade would
    /// drop its groups, while favourite would reset. Updating also brings it out of the trash.
    pub fn insert_image(&self, image: &NewImage) -> Result<(), super::AppError> {
        let conn = self.connection();
        let imported_at = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO images \
             (id, filename, file_path, taken_at, imported_at, width, height, file_size, has_exif, date_source, thumbnail_path, media_type, duration_ms, codec, rotation, web_path, latitude, longitude) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18) \
             ON CONFLICT(id) DO UPDATE SET \
             filename = excluded.filename, file_path = excluded.file_path, taken_at = excluded.taken_at, \
             width = excluded.width, height = excluded.height, file_size = excluded.file_size, \
             has_exif = excluded.has_exif, date_source = excluded.date_source, \
             thumbnail_path = COALESCE(excluded.thumbnail_path, thumbnail_path), \
             media_type = excluded.media_type, duration_ms = excluded.duration_ms, codec = excluded.codec, \
             rotation = excluded.rotation, web_path = COALESCE(excluded.web_path, web_path), \
             latitude = excluded.latitude, longitude = excluded.longitude, trashed_at = NULL",
            params![
                image.id,
                image.filename,
                image.file_path,
                image.taken_at,
                imported_at,
                image.width,
                image.height,
                image.file_size,
                image.has_exif as i32,
                image.date_source,
                image.thumbnail_path,
                image.media_type,
                image.duration_ms,
                image.codec,
                image.rotation,
                image.web_path,
                image.latitude,
                image.longitude,
            ],
        )?;

        Ok(())
    }

    pub fn get_image(&self, id: &str) -> Result<Option<Image>, super::AppError> {
        let conn = self.connection();
        let sql = format!("SELECT {} FROM images WHERE id = ?1", SELECT_COLS);
        let mut stmt = conn.prepare(&sql)?;
        let image = stmt.query_row([id], map_row).optional()?;
        Ok(image)
    }

    pub fn get_all_images(&self) -> Result<Vec<Image>, super::AppError> {
        let conn = self.connection();
        let sql = format!(
            "SELECT {} FROM images WHERE trashed_at IS NULL ORDER BY taken_at DESC, imported_at DESC",
            SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let images = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(images)
    }

    pub fn get_images_by_date(&self, year: i32, month: Option<i32>) -> Result<Vec<Image>, super::AppError> {
        let conn = self.connection();

        let images = if let Some(m) = month {
            let sql = format!(
                "SELECT {} FROM images WHERE trashed_at IS NULL AND strftime('%Y', taken_at) = ?1 AND strftime('%m', taken_at) = ?2 ORDER BY taken_at DESC",
                SELECT_COLS
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map(params![format!("{:04}", year), format!("{:02}", m)], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        } else {
            let sql = format!(
                "SELECT {} FROM images WHERE trashed_at IS NULL AND strftime('%Y', taken_at) = ?1 ORDER BY taken_at DESC",
                SELECT_COLS
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([format!("{:04}", year)], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };

        Ok(images)
    }

    pub fn delete_image(&self, id: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute("DELETE FROM image_groups WHERE image_id = ?1", [id])?;
        conn.execute("DELETE FROM images WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn get_image_count(&self) -> Result<i64, super::AppError> {
        let conn = self.connection();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM images WHERE trashed_at IS NULL", [], |row| row.get(0))?;
        Ok(count)
    }

    pub fn image_exists(&self, id: &str) -> Result<bool, super::AppError> {
        let conn = self.connection();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM images WHERE id = ?1",
            [id],
            |row| row.get(0)
        )?;
        Ok(count > 0)
    }

    /// The live row pointing at this file, if any.
    pub fn get_live_image_at(&self, file_path: &str) -> Result<Option<Image>, super::AppError> {
        let conn = self.connection();
        let sql = format!("SELECT {SELECT_COLS} FROM images WHERE file_path = ?1 AND trashed_at IS NULL");
        Ok(conn.query_row(&sql, [file_path], map_row).optional()?)
    }

    /// Rewrites what is read from the file itself, after the file changed. The date stays: it
    /// belongs to the item, and an editor may have dropped it from the file.
    pub fn refresh_image(&self, image: &NewImage) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE images SET width=?1, height=?2, file_size=?3, has_exif=?4, thumbnail_path=?5, duration_ms=?6, \
             codec=?7, rotation=?8, web_path=?9, latitude=?10, longitude=?11 WHERE id=?12",
            params![
                image.width, image.height, image.file_size, image.has_exif as i32, image.thumbnail_path, image.duration_ms,
                image.codec, image.rotation, image.web_path, image.latitude, image.longitude, image.id,
            ],
        )?;
        tx.execute("DELETE FROM image_fingerprints WHERE image_id = ?1", [&image.id])?;
        tx.commit()?;
        Ok(())
    }

    /// Joins two rows of the same file: `into` takes groups, covers, favourite and a hand-set
    /// date from `from`, whose row goes away. No file is touched.
    pub fn merge_image_rows(&self, from: &str, into: &str) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for sql in [
            "INSERT OR IGNORE INTO image_groups (image_id, group_id) SELECT ?2, group_id FROM image_groups WHERE image_id = ?1",
            "UPDATE groups SET cover_image_id = ?2 WHERE cover_image_id = ?1",
            "UPDATE images SET is_favourite = 1 WHERE id = ?2 AND (SELECT is_favourite FROM images WHERE id = ?1) = 1",
            "UPDATE images SET taken_at = (SELECT taken_at FROM images WHERE id = ?1), date_source = 'manual' \
             WHERE id = ?2 AND date_source IS NOT 'manual' AND (SELECT date_source FROM images WHERE id = ?1) = 'manual'",
        ] {
            tx.execute(sql, [from, into])?;
        }
        tx.execute("DELETE FROM images WHERE id = ?1", [from])?; // the rest cascades
        tx.commit()?;
        Ok(())
    }

    /// Clears a thumbnail or viewer copy that is no longer on disk, so that it is made again.
    pub fn forget_cached_file(&self, rel_path: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute("UPDATE images SET thumbnail_path = NULL WHERE thumbnail_path = ?1", [rel_path])?;
        conn.execute("UPDATE images SET web_path = NULL WHERE web_path = ?1", [rel_path])?;
        Ok(())
    }

    /// Whether a row uses this thumbnail or viewer copy. "Keep both" copies share one thumbnail.
    pub fn is_cached_file_used(&self, rel_path: &str) -> Result<bool, super::AppError> {
        let used = self.connection().query_row(
            "SELECT EXISTS(SELECT 1 FROM images WHERE thumbnail_path = ?1 OR web_path = ?1)",
            [rel_path],
            |row| row.get(0),
        )?;
        Ok(used)
    }

    pub fn get_all_image_paths(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare("SELECT id, file_path FROM images WHERE trashed_at IS NULL")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_images_without_exif(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare("SELECT id, file_path FROM images WHERE has_exif = 0 AND trashed_at IS NULL AND date_source IS NOT 'manual'")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn update_image_path(&self, id: &str, new_path: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute("UPDATE images SET file_path = ?1 WHERE id = ?2", [new_path, id])?;
        Ok(())
    }

    pub fn get_images_without_thumbnail(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE thumbnail_path IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn update_thumbnail_path(&self, id: &str, thumbnail_path: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET thumbnail_path = ?1 WHERE id = ?2",
            [thumbnail_path, id],
        )?;
        Ok(())
    }

    pub fn update_image_date(
        &self,
        id: &str,
        taken_at: Option<chrono::DateTime<Utc>>,
        has_exif: bool,
        date_source: Option<String>,
    ) -> Result<(), super::AppError> {
        let conn = self.connection();
        let taken_at_str = taken_at.map(|dt| dt.to_rfc3339());
        conn.execute(
            "UPDATE images SET taken_at = ?1, has_exif = ?2, date_source = ?3 WHERE id = ?4",
            params![taken_at_str, has_exif as i32, date_source, id],
        )?;
        Ok(())
    }

    pub fn set_image_favourite(&self, id: &str, is_favourite: bool) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET is_favourite = ?1 WHERE id = ?2",
            params![is_favourite as i32, id],
        )?;
        Ok(())
    }

    pub fn set_favourite_bulk(&self, ids: &[String], is_favourite: bool) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE images SET is_favourite = ?1 WHERE id = ?2",
                params![is_favourite as i32, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Points a row at its file's new location after a trash/restore move.
    /// `trashed_at` = Some marks it trashed, None restores it. A web-compatible
    /// video's `web_path` is the file itself, so it follows the file.
    pub fn set_image_location(
        &self,
        id: &str,
        file_path: &str,
        filename: &str,
        trashed_at: Option<&str>,
    ) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET \
             web_path = CASE WHEN web_path = file_path THEN ?1 ELSE web_path END, \
             file_path = ?1, filename = ?2, trashed_at = ?3 \
             WHERE id = ?4",
            params![file_path, filename, trashed_at, id],
        )?;
        Ok(())
    }

    /// Writes the date and its source as given (user edit, or its undo).
    pub fn set_image_date(&self, id: &str, taken_at: Option<&str>, date_source: Option<&str>) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET taken_at = ?1, date_source = ?2 WHERE id = ?3",
            params![taken_at, date_source, id],
        )?;
        Ok(())
    }

    pub fn get_trashed_images(&self) -> Result<Vec<Image>, super::AppError> {
        let conn = self.connection();
        let sql = format!(
            "SELECT {} FROM images WHERE trashed_at IS NOT NULL ORDER BY trashed_at DESC",
            SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let images = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(images)
    }

    pub fn get_trash_count(&self) -> Result<i64, super::AppError> {
        let conn = self.connection();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM images WHERE trashed_at IS NOT NULL", [], |row| row.get(0)
        )?;
        Ok(count)
    }

    pub fn get_favourite_images(&self) -> Result<Vec<Image>, super::AppError> {
        let conn = self.connection();
        let sql = format!(
            "SELECT {} FROM images WHERE is_favourite = 1 AND trashed_at IS NULL ORDER BY taken_at DESC, imported_at DESC",
            SELECT_COLS
        );
        let mut stmt = conn.prepare(&sql)?;
        let images = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(images)
    }

    pub fn update_video_meta_fields(
        &self,
        id: &str,
        width: Option<u32>,
        height: Option<u32>,
        duration_ms: Option<i64>,
        codec: Option<&str>,
        rotation: Option<i32>,
        web_path: Option<&str>,
    ) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET width=?1, height=?2, duration_ms=?3, codec=?4, rotation=?5, web_path=?6 WHERE id=?7",
            params![
                width.map(|w| w as i32),
                height.map(|h| h as i32),
                duration_ms,
                codec,
                rotation,
                web_path,
                id,
            ],
        )?;
        Ok(())
    }

    pub fn get_videos_without_thumbnail(&self) -> Result<Vec<crate::commands::video::VideoStub>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE media_type='video' AND thumbnail_path IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(crate::commands::video::VideoStub {
                id: row.get(0)?,
                file_path: row.get(1)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_videos_without_metadata(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE media_type='video' AND width IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Live photos without a viewer copy: (id, file_path). The caller keeps the formats that need one.
    pub fn get_photos_without_web_path(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE media_type='image' AND web_path IS NULL AND trashed_at IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Fills the size of a photo that has none.
    pub fn fill_image_size(&self, id: &str, width: u32, height: u32) -> Result<(), super::AppError> {
        self.connection().execute(
            "UPDATE images SET width = ?1, height = ?2 WHERE id = ?3 AND width IS NULL",
            rusqlite::params![width, height, id],
        )?;
        Ok(())
    }

    pub fn update_web_path(&self, id: &str, web_path: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET web_path = ?1 WHERE id = ?2",
            [web_path, id],
        )?;
        Ok(())
    }

    pub fn get_images_without_gps(&self) -> Result<Vec<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE latitude IS NULL AND media_type = 'image'"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn update_image_gps(&self, id: &str, latitude: Option<f64>, longitude: Option<f64>) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE images SET latitude = ?1, longitude = ?2 WHERE id = ?3",
            params![latitude, longitude, id],
        )?;
        Ok(())
    }

    pub fn get_image_locations(&self) -> Result<Vec<crate::commands::locations::ImageLocation>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, latitude, longitude FROM images WHERE latitude IS NOT NULL AND longitude IS NOT NULL AND trashed_at IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(crate::commands::locations::ImageLocation {
                id: row.get(0)?,
                latitude: row.get(1)?,
                longitude: row.get(2)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_videos_needing_transcode(&self) -> Result<Vec<crate::commands::video::VideoStub>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare(
            "SELECT id, file_path FROM images WHERE media_type='video' AND web_path IS NULL AND trashed_at IS NULL"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(crate::commands::video::VideoStub {
                id: row.get(0)?,
                file_path: row.get(1)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::db::Database;

    pub(crate) fn new_image(id: &str) -> NewImage {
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

    /// Regression test for the dead-cascade bug: deleting an image must not
    /// leave orphaned rows in `image_groups` behind (previously relied on an
    /// `ON DELETE CASCADE` that SQLite ignores unless `PRAGMA foreign_keys`
    /// is turned on, which the app never did).
    #[test]
    fn delete_image_cleans_up_group_membership() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(&dir.path().join("archivist.db")).unwrap();

        db.insert_image(&new_image("img1")).unwrap();
        let group_id = db.create_group("Trip").unwrap();
        db.add_image_to_group("img1", group_id).unwrap();
        assert_eq!(db.get_images_in_group(group_id).unwrap(), vec!["img1".to_string()]);

        db.delete_image("img1").unwrap();

        assert!(db.get_image("img1").unwrap().is_none());
        assert!(db.get_images_in_group(group_id).unwrap().is_empty());
    }

    #[test]
    fn gps_round_trips_through_repair_and_location_queries() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(&dir.path().join("archivist.db")).unwrap();

        db.insert_image(&new_image("img1")).unwrap();
        assert_eq!(
            db.get_images_without_gps().unwrap(),
            vec![("img1".to_string(), "2026/01 - January/img1.jpg".to_string())]
        );
        assert!(db.get_image_locations().unwrap().is_empty());

        db.update_image_gps("img1", Some(41.9), Some(12.5)).unwrap();

        let locations = db.get_image_locations().unwrap();
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].id, "img1");
        assert_eq!(locations[0].latitude, 41.9);
        assert_eq!(locations[0].longitude, 12.5);
        assert!(db.get_images_without_gps().unwrap().is_empty());
    }
}
