use std::collections::{HashMap, HashSet};
use rusqlite::params;

impl super::Database {
    /// Fingerprints computed so far. SQLite has no unsigned integers: stored as i64, same bits.
    pub fn get_fingerprints(&self) -> Result<HashMap<String, Option<u64>>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare("SELECT image_id, fingerprint FROM image_fingerprints")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)?.map(|v| v as u64))))?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    pub fn save_fingerprints(&self, items: &[(String, Option<u64>)]) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for (id, fingerprint) in items {
            tx.execute(
                "INSERT OR REPLACE INTO image_fingerprints (image_id, fingerprint) VALUES (?1, ?2)",
                params![id, fingerprint.map(|v| v as i64)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_similar_kept(&self) -> Result<HashSet<(String, String)>, super::AppError> {
        let conn = self.connection();
        let mut stmt = conn.prepare("SELECT image_a, image_b FROM similar_kept")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Remembers that every pair among `ids` is to be kept, so they are not suggested again.
    pub fn keep_similar(&self, ids: &[String]) -> Result<(), super::AppError> {
        let mut conn = self.connection();
        let tx = conn.transaction()?;
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                let (a, b) = if a < b { (a, b) } else { (b, a) };
                tx.execute("INSERT OR IGNORE INTO similar_kept (image_a, image_b) VALUES (?1, ?2)", [a, b])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
