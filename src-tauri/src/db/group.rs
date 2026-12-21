use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use chrono::Utc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupWithCount {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub image_count: i64,
    pub cover_image_id: Option<String>,
    pub cover_thumbnail_path: Option<String>,
}

impl super::Database {
    pub fn create_group(&self, name: &str) -> Result<i64, super::AppError> {
        let conn = self.connection();
        let created_at = Utc::now().to_rfc3339();

        conn.execute(
            "INSERT INTO groups (name, created_at) VALUES (?1, ?2)",
            params![name, created_at],
        )?;

        Ok(conn.last_insert_rowid())
    }

    pub fn get_group(&self, id: i64) -> Result<Option<Group>, super::AppError> {
        let conn = self.connection();
        
        let group = conn.query_row(
            "SELECT id, name, created_at FROM groups WHERE id = ?1",
            [id],
            |row| Ok(Group {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
            })
        ).optional()?;

        Ok(group)
    }

    pub fn get_all_groups(&self) -> Result<Vec<GroupWithCount>, super::AppError> {
        let conn = self.connection();
        
        let mut stmt = conn.prepare(
            "SELECT g.id, g.name, g.created_at, COUNT(li.id) as image_count,
                    g.cover_image_id,
                    COALESCE(
                        (SELECT i.thumbnail_path FROM images i WHERE i.id = g.cover_image_id AND i.trashed_at IS NULL),
                        (SELECT i.thumbnail_path FROM images i
                         JOIN image_groups ig2 ON ig2.image_id = i.id
                         WHERE ig2.group_id = g.id AND i.trashed_at IS NULL ORDER BY ig2.rowid ASC LIMIT 1)
                    ) as cover_thumbnail_path
             FROM groups g
             LEFT JOIN image_groups ig ON g.id = ig.group_id
             LEFT JOIN images li ON li.id = ig.image_id AND li.trashed_at IS NULL
             GROUP BY g.id
             ORDER BY g.created_at DESC"
        )?;

        let groups = stmt.query_map([], |row| {
            Ok(GroupWithCount {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                image_count: row.get(3)?,
                cover_image_id: row.get(4)?,
                cover_thumbnail_path: row.get(5)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        Ok(groups)
    }

    pub fn update_group(&self, id: i64, name: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE groups SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        Ok(())
    }

    pub fn delete_group(&self, id: i64) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute("DELETE FROM image_groups WHERE group_id = ?1", [id])?;
        conn.execute("DELETE FROM groups WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn add_image_to_group(&self, image_id: &str, group_id: i64) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "INSERT OR IGNORE INTO image_groups (image_id, group_id) VALUES (?1, ?2)",
            params![image_id, group_id],
        )?;
        Ok(())
    }

    pub fn add_images_to_group_bulk(&self, image_ids: &[String], group_id: i64) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for image_id in image_ids {
            tx.execute(
                "INSERT OR IGNORE INTO image_groups (image_id, group_id) VALUES (?1, ?2)",
                params![image_id, group_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_image_from_group(&self, image_id: &str, group_id: i64) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        remove_from_group(&tx, image_id, group_id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn move_images_to_group(&self, image_ids: &[String], from: i64, to: i64) -> Result<(), super::AppError> {
        // from == to would insert nothing and then delete the membership
        ensure_distinct(from, to)?;
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for image_id in image_ids {
            tx.execute(
                "INSERT OR IGNORE INTO image_groups (image_id, group_id) VALUES (?1, ?2)",
                params![image_id, to],
            )?;
            remove_from_group(&tx, image_id, from)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Moves every image of `from` into `into`, then deletes `from`.
    pub fn merge_groups(&self, from: i64, into: i64) -> Result<(), super::AppError> {
        ensure_distinct(from, into)?;
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        // With an empty `from`, no foreign key would catch a missing destination
        tx.query_row("SELECT 1 FROM groups WHERE id = ?1", [into], |_| Ok(()))?;
        tx.execute(
            "INSERT OR IGNORE INTO image_groups (image_id, group_id)
             SELECT image_id, ?2 FROM image_groups WHERE group_id = ?1",
            params![from, into],
        )?;
        tx.execute(
            "UPDATE groups SET cover_image_id = (SELECT cover_image_id FROM groups WHERE id = ?1)
             WHERE id = ?2 AND cover_image_id IS NULL",
            params![from, into],
        )?;
        tx.execute("DELETE FROM image_groups WHERE group_id = ?1", [from])?;
        tx.execute("DELETE FROM groups WHERE id = ?1", [from])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_images_in_group(&self, group_id: i64) -> Result<Vec<String>, super::AppError> {
        let conn = self.connection();

        let mut stmt = conn.prepare(
            "SELECT ig.image_id FROM image_groups ig
             JOIN images i ON i.id = ig.image_id
             WHERE ig.group_id = ?1 AND i.trashed_at IS NULL"
        )?;

        let image_ids = stmt.query_map([group_id], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;

        Ok(image_ids)
    }

    pub fn set_group_cover(&self, group_id: i64, image_id: &str) -> Result<(), super::AppError> {
        let conn = self.connection();
        conn.execute(
            "UPDATE groups SET cover_image_id = ?1 WHERE id = ?2",
            params![image_id, group_id],
        )?;
        Ok(())
    }

    pub fn get_groups_for_image(&self, image_id: &str) -> Result<Vec<i64>, super::AppError> {
        let conn = self.connection();

        let mut stmt = conn.prepare(
            "SELECT group_id FROM image_groups WHERE image_id = ?1"
        )?;

        let group_ids = stmt.query_map([image_id], |row| row.get(0))?
            .collect::<Result<Vec<i64>, _>>()?;

        Ok(group_ids)
    }
}
/// Drops the membership, and the group cover if it was that image.
fn remove_from_group(conn: &rusqlite::Connection, image_id: &str, group_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM image_groups WHERE image_id = ?1 AND group_id = ?2",
        params![image_id, group_id],
    )?;
    conn.execute(
        "UPDATE groups SET cover_image_id = NULL WHERE id = ?2 AND cover_image_id = ?1",
        params![image_id, group_id],
    )?;
    Ok(())
}

fn ensure_distinct(from: i64, to: i64) -> Result<(), super::AppError> {
    if from == to {
        return Err(super::AppError::Internal { message: "source and destination group are the same".into() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::db::image::tests::new_image;
    use crate::db::Database;

    /// Database with groups "A" and "B"; "a1", "both" in A, "both", "b1" in B.
    fn two_groups() -> (tempfile::TempDir, Database, i64, i64) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::new(&dir.path().join("archivist.db")).unwrap();
        let a = db.create_group("A").unwrap();
        let b = db.create_group("B").unwrap();
        for id in ["a1", "both", "b1"] {
            db.insert_image(&new_image(id)).unwrap();
        }
        db.add_images_to_group_bulk(&ids(&["a1", "both"]), a).unwrap();
        db.add_images_to_group_bulk(&ids(&["both", "b1"]), b).unwrap();
        (dir, db, a, b)
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn members(db: &Database, group_id: i64) -> Vec<String> {
        let conn = db.connection();
        let mut stmt = conn
            .prepare("SELECT image_id FROM image_groups WHERE group_id = ?1 ORDER BY image_id")
            .unwrap();
        let rows = stmt.query_map([group_id], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn cover(db: &Database, group_id: i64) -> Option<String> {
        db.connection()
            .query_row("SELECT cover_image_id FROM groups WHERE id = ?1", [group_id], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn move_handles_images_already_in_destination_and_clears_moved_cover() {
        let (_dir, db, a, b) = two_groups();
        db.set_group_cover(a, "both").unwrap();

        db.move_images_to_group(&ids(&["a1", "both"]), a, b).unwrap();

        assert!(members(&db, a).is_empty());
        assert_eq!(members(&db, b), ids(&["a1", "b1", "both"]));
        assert_eq!(cover(&db, a), None);
    }

    #[test]
    fn move_to_the_same_group_is_an_error() {
        let (_dir, db, a, _b) = two_groups();
        assert!(db.move_images_to_group(&ids(&["a1"]), a, a).is_err());
        assert_eq!(members(&db, a), ids(&["a1", "both"]));
    }

    #[test]
    fn remove_clears_the_cover() {
        let (_dir, db, a, _b) = two_groups();
        db.set_group_cover(a, "a1").unwrap();
        db.remove_image_from_group("a1", a).unwrap();
        assert_eq!(cover(&db, a), None);
    }

    #[test]
    fn merge_unites_images_deletes_source_and_inherits_missing_cover() {
        let (_dir, db, a, b) = two_groups();
        db.set_group_cover(a, "a1").unwrap();

        db.merge_groups(a, b).unwrap();

        assert_eq!(members(&db, b), ids(&["a1", "b1", "both"]));
        assert_eq!(cover(&db, b), Some("a1".to_string()));
        assert!(db.get_group(a).unwrap().is_none());
        assert!(members(&db, a).is_empty());
    }

    #[test]
    fn merge_keeps_the_destination_cover() {
        let (_dir, db, a, b) = two_groups();
        db.set_group_cover(a, "a1").unwrap();
        db.set_group_cover(b, "b1").unwrap();
        db.merge_groups(a, b).unwrap();
        assert_eq!(cover(&db, b), Some("b1".to_string()));
    }

    #[test]
    fn merge_into_itself_or_a_missing_group_changes_nothing() {
        let (_dir, db, a, _b) = two_groups();
        assert!(db.merge_groups(a, a).is_err());
        assert!(db.merge_groups(a, 999).is_err());
        assert_eq!(members(&db, a), ids(&["a1", "both"]));
    }
}
