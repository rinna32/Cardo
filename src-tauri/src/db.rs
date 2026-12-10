use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use crate::models::{CardRow, SetSummary};

#[derive(Debug)]
pub enum DbError {
    Sql(rusqlite::Error),
    Validation(&'static str),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::Sql(e) => write!(f, "Ошибка базы данных: {e}"),
            DbError::Validation(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        DbError::Sql(e)
    }
}

pub type Result<T> = std::result::Result<T, DbError>;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn validate_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() {
        return Err(DbError::Validation("Введи название набора"));
    }
    Ok(title.to_string())
}

pub(crate) fn validate_card_fields(term: &str, translation: &str) -> Result<(String, String)> {
    let term = term.trim();
    let translation = translation.trim();
    if term.is_empty() {
        return Err(DbError::Validation("Введи иностранное слово"));
    }
    if translation.is_empty() {
        return Err(DbError::Validation("Введи перевод"));
    }
    Ok((term.to_string(), translation.to_string()))
}

pub fn init_db(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;

        CREATE TABLE IF NOT EXISTS sets (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS cards (
            id TEXT PRIMARY KEY,
            set_id TEXT NOT NULL REFERENCES sets(id) ON DELETE CASCADE,
            term TEXT NOT NULL,
            translation TEXT NOT NULL,
            image_path TEXT,
            position INTEGER NOT NULL,
            known INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_cards_set ON cards(set_id, position);
        ",
    )?;
    Ok(())
}

pub fn list_sets(conn: &Connection) -> Result<Vec<SetSummary>> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.title,
                COUNT(c.id) AS card_count,
                COALESCE(SUM(CASE WHEN c.known <> 0 THEN 1 ELSE 0 END), 0) AS known_count
         FROM sets s
         LEFT JOIN cards c ON c.set_id = s.id
         GROUP BY s.id, s.title, s.created_at
         ORDER BY s.created_at ASC, s.rowid ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SetSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                card_count: row.get(2)?,
                known_count: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn create_set(conn: &Connection, title: &str) -> Result<SetSummary> {
    let title = validate_title(title)?;
    let id = Uuid::new_v4().to_string();
    let now = now_ms();
    conn.execute(
        "INSERT INTO sets (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)",
        params![id, title, now],
    )?;
    Ok(SetSummary {
        id,
        title,
        card_count: 0,
        known_count: 0,
    })
}

pub fn rename_set(conn: &Connection, id: &str, title: &str) -> Result<()> {
    let title = validate_title(title)?;
    conn.execute(
        "UPDATE sets SET title = ?1, updated_at = ?2 WHERE id = ?3",
        params![title, now_ms(), id],
    )?;
    Ok(())
}

pub fn delete_set(conn: &Connection, id: &str) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare("SELECT image_path FROM cards WHERE set_id = ?1 AND image_path IS NOT NULL")?;
    let paths = stmt
        .query_map(params![id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    conn.execute("DELETE FROM sets WHERE id = ?1", params![id])?;
    Ok(paths)
}

pub fn list_cards(conn: &Connection, set_id: &str) -> Result<Vec<CardRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, set_id, term, translation, image_path, position, known
         FROM cards WHERE set_id = ?1 ORDER BY position ASC",
    )?;
    let rows = stmt
        .query_map(params![set_id], |row| {
            Ok(CardRow {
                id: row.get(0)?,
                set_id: row.get(1)?,
                term: row.get(2)?,
                translation: row.get(3)?,
                image_path: row.get(4)?,
                position: row.get(5)?,
                known: row.get::<_, i64>(6)? != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn get_card(conn: &Connection, id: &str) -> Result<CardRow> {
    let mut stmt = conn.prepare(
        "SELECT id, set_id, term, translation, image_path, position, known
         FROM cards WHERE id = ?1",
    )?;
    let card = stmt
        .query_row(params![id], |row| {
            Ok(CardRow {
                id: row.get(0)?,
                set_id: row.get(1)?,
                term: row.get(2)?,
                translation: row.get(3)?,
                image_path: row.get(4)?,
                position: row.get(5)?,
                known: row.get::<_, i64>(6)? != 0,
            })
        })
        .optional()?;
    card.ok_or(DbError::Validation("Карточка не найдена"))
}

pub fn create_card(
    conn: &Connection,
    set_id: &str,
    term: &str,
    translation: &str,
    image_path: Option<&str>,
) -> Result<CardRow> {
    let (term, translation) = validate_card_fields(term, translation)?;
    let position: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM cards WHERE set_id = ?1",
        params![set_id],
        |row| row.get(0),
    )?;
    let id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO cards (id, set_id, term, translation, image_path, position, known, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
        params![
            id,
            set_id,
            term,
            translation,
            image_path,
            position,
            now_ms()
        ],
    )?;
    get_card(conn, &id)
}

pub fn update_card(conn: &Connection, id: &str, term: &str, translation: &str) -> Result<()> {
    let (term, translation) = validate_card_fields(term, translation)?;
    conn.execute(
        "UPDATE cards SET term = ?1, translation = ?2 WHERE id = ?3",
        params![term, translation, id],
    )?;
    Ok(())
}

pub fn delete_card(conn: &Connection, id: &str) -> Result<Option<String>> {
    let image_path = card_image(conn, id)?;
    conn.execute("DELETE FROM cards WHERE id = ?1", params![id])?;
    Ok(image_path)
}

pub fn set_card_image(
    conn: &Connection,
    id: &str,
    image_path: Option<&str>,
) -> Result<Option<String>> {
    let old = card_image(conn, id)?;
    conn.execute(
        "UPDATE cards SET image_path = ?1 WHERE id = ?2",
        params![image_path, id],
    )?;
    Ok(old)
}

pub fn card_image(conn: &Connection, id: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT image_path FROM cards WHERE id = ?1")?;
    let path = stmt
        .query_row(params![id], |row| row.get::<_, Option<String>>(0))
        .optional()?
        .flatten();
    Ok(path)
}

pub fn set_known(conn: &Connection, id: &str, known: bool) -> Result<()> {
    conn.execute(
        "UPDATE cards SET known = ?1 WHERE id = ?2",
        params![known as i64, id],
    )?;
    Ok(())
}

pub fn reset_progress(conn: &Connection, set_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE cards SET known = 0 WHERE set_id = ?1",
        params![set_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        init_db(&c).unwrap();
        c
    }

    #[test]
    fn set_roundtrip_and_counts() {
        let c = conn();
        let set = create_set(&c, "  Английский  ").unwrap();
        assert_eq!(set.title, "Английский");

        let sets = list_sets(&c).unwrap();
        assert_eq!(sets.len(), 1);
        assert_eq!(sets[0].card_count, 0);
        assert_eq!(sets[0].known_count, 0);

        let card = create_card(&c, &set.id, "apple", "яблоко", None).unwrap();
        create_card(&c, &set.id, "bottle", "бутылка", None).unwrap();
        set_known(&c, &card.id, true).unwrap();

        let sets = list_sets(&c).unwrap();
        assert_eq!(sets[0].card_count, 2);
        assert_eq!(sets[0].known_count, 1);

        reset_progress(&c, &set.id).unwrap();
        assert_eq!(list_sets(&c).unwrap()[0].known_count, 0);
    }

    #[test]
    fn cards_ordered_by_position() {
        let c = conn();
        let set = create_set(&c, "Слова").unwrap();
        for (term, tr) in [("one", "один"), ("two", "два"), ("three", "три")] {
            create_card(&c, &set.id, term, tr, None).unwrap();
        }
        let cards = list_cards(&c, &set.id).unwrap();
        assert_eq!(
            cards.iter().map(|c| c.term.as_str()).collect::<Vec<_>>(),
            vec!["one", "two", "three"]
        );
        assert_eq!(
            cards.iter().map(|c| c.position).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn rename_and_delete_set_cascade() {
        let c = conn();
        let set = create_set(&c, "Старое").unwrap();
        rename_set(&c, &set.id, "Новое").unwrap();
        assert_eq!(list_sets(&c).unwrap()[0].title, "Новое");

        create_card(&c, &set.id, "apple", "яблоко", Some("images/a.jpg")).unwrap();
        create_card(&c, &set.id, "bottle", "бутылка", None).unwrap();

        let paths = delete_set(&c, &set.id).unwrap();
        assert_eq!(paths, vec!["images/a.jpg".to_string()]);
        assert!(list_sets(&c).unwrap().is_empty());
        assert!(list_cards(&c, &set.id).unwrap().is_empty());
    }

    #[test]
    fn delete_card_returns_image_path() {
        let c = conn();
        let set = create_set(&c, "Слова").unwrap();
        let card = create_card(&c, &set.id, "apple", "яблоко", Some("images/a.jpg")).unwrap();

        assert_eq!(
            delete_card(&c, &card.id).unwrap(),
            Some("images/a.jpg".to_string())
        );
        assert!(list_cards(&c, &set.id).unwrap().is_empty());
    }

    #[test]
    fn set_card_image_returns_old_path() {
        let c = conn();
        let set = create_set(&c, "Слова").unwrap();
        let card = create_card(&c, &set.id, "apple", "яблоко", None).unwrap();

        assert_eq!(
            set_card_image(&c, &card.id, Some("images/new.jpg")).unwrap(),
            None
        );
        assert_eq!(
            set_card_image(&c, &card.id, Some("images/newer.jpg")).unwrap(),
            Some("images/new.jpg".to_string())
        );
        assert_eq!(
            card_image(&c, &card.id).unwrap(),
            Some("images/newer.jpg".to_string())
        );
    }

    #[test]
    fn rejects_empty_term_and_translation() {
        let c = conn();
        let set = create_set(&c, "Слова").unwrap();

        assert!(matches!(
            create_card(&c, &set.id, "  ", "яблоко", None),
            Err(DbError::Validation("Введи иностранное слово"))
        ));
        assert!(matches!(
            create_card(&c, &set.id, "apple", "   ", None),
            Err(DbError::Validation("Введи перевод"))
        ));
        assert!(list_cards(&c, &set.id).unwrap().is_empty());

        assert!(matches!(
            create_set(&c, "   "),
            Err(DbError::Validation("Введи название набора"))
        ));
    }

    #[test]
    fn trims_fields() {
        let c = conn();
        let set = create_set(&c, "Слова").unwrap();
        let card = create_card(&c, &set.id, "  apple ", " яблоко  ", None).unwrap();
        assert_eq!(card.term, "apple");
        assert_eq!(card.translation, "яблоко");
    }
}
