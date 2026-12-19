use crate::Result;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{Duration, SecondsFormat, Utc};
use hyper::StatusCode as S;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    pub message_id: String,
    text: String,
    image: Option<Image>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    content_type: String,
    data: String,
}
pub fn valid(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
pub fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| S::SERVICE_UNAVAILABLE)
}
pub fn init(path: &Path) -> Result<Connection> {
    let conn = db(Connection::open(path))?;
    db(conn.execute_batch("PRAGMA journal_mode=WAL;
 CREATE TABLE IF NOT EXISTS posts (id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, created TEXT NOT NULL, payload_hash TEXT NOT NULL);
 CREATE INDEX IF NOT EXISTS posts_created ON posts(created DESC,id DESC);"))?;
    for (name, ty) in [("image_blob", "BLOB"), ("image_type", "TEXT")] {
        if !db(conn.column_exists(None, "posts", name))? {
            db(conn.execute_batch(&format!("ALTER TABLE posts ADD COLUMN {name} {ty}")))?;
        }
    }
    Ok(conn)
}
fn duplicate(conn: &Connection, id: &str, hash: &str) -> Result<bool> {
    match db(conn
        .query_row("SELECT payload_hash FROM posts WHERE id=?", [id], |r| {
            r.get::<_, String>(0)
        })
        .optional())?
    {
        None => Ok(false),
        Some(h) if h == hash => Ok(true),
        _ => Err(S::CONFLICT),
    }
}
pub fn publish(
    conn: &mut Connection,
    p: &Post,
    title: impl FnOnce(&str, bool) -> String,
) -> Result<bool> {
    let id = &p.message_id;
    let text = &p.text;
    if !valid(id)
        || text.chars().count() > 65536
        || (p.image.is_none() && text.trim().is_empty())
        || text
            .chars()
            .any(|c| c < ' ' && !matches!(c, '\r' | '\n' | '\t'))
    {
        return Err(S::BAD_REQUEST);
    }
    let (blob, kind) = if let Some(image) = &p.image {
        if !matches!(
            image.content_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp" | "image/gif"
        ) {
            return Err(S::UNSUPPORTED_MEDIA_TYPE);
        }
        let bytes = STANDARD.decode(&image.data).map_err(|_| S::BAD_REQUEST)?;
        if bytes.is_empty() || bytes.len() > 5242880 {
            return Err(S::PAYLOAD_TOO_LARGE);
        }
        (Some(bytes), Some(&image.content_type))
    } else {
        (None, None)
    };
    // Existing Python records hash the unmodified UTF-8 text only, even for captions.
    let hash = format!("{:x}", Sha256::digest(text.as_bytes()));
    if duplicate(conn, id, &hash)? {
        return Ok(false);
    }
    let headline = title(text, blob.is_some());
    let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
    if duplicate(&tx, id, &hash)? {
        return Ok(false);
    }
    let now = Utc::now();
    let cutoff = (now - Duration::hours(1)).to_rfc3339_opts(SecondsFormat::Micros, false);
    if db(tx.query_row(
        "SELECT COUNT(*) FROM posts WHERE created>?",
        [cutoff],
        |r| r.get::<_, i64>(0),
    ))? >= 30
    {
        return Err(S::TOO_MANY_REQUESTS);
    }
    db(tx.execute("INSERT INTO posts (id,title,body,created,payload_hash,image_blob,image_type) VALUES (?,?,?,?,?,?,?)",params![id,headline,text,now.to_rfc3339_opts(SecondsFormat::Micros,false),hash,blob,kind]))?;
    db(tx.commit())?;
    Ok(true)
}
