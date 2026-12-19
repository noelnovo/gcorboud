use crate::{
    Reply, Result, env_or, reply,
    store::{db, valid},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hyper::{StatusCode as S, Uri};
use regex::{NoExpand, Regex};
use rusqlite::{Connection, OptionalExtension};
use std::sync::LazyLock;

pub const MARKER: &str = "GCORBOUD_BUENOS_DIAS_CONTENT_SLOT";
const ROOT: &str = "/buenos-dias/";
const STYLE: &str = r#"<style>.buenos-dias-image{display:block!important;text-align:center!important;width:70ch!important;max-width:100%!important;margin:24px auto!important;}.buenos-dias-image img{display:block!important;max-width:80%!important;height:auto!important;margin:0 auto!important;}</style>"#;
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}
fn page(shell: &str, title: &str, content: String, path: &str, status: S) -> Reply {
    static TITLE: LazyLock<Regex> = LazyLock::new(|| Regex::new("<title>.*?</title>").unwrap());
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"<link rel="canonical"[^>]*>"#).unwrap());
    let canonical = esc(&(env_or("PUBLIC_BASE_URL", "https://gcorboud.com") + path));
    let s = LINK.replace(
        shell,
        NoExpand(&format!(r#"<link rel="canonical" href="{canonical}">"#)),
    );
    let s = TITLE.replace(
        &s,
        NoExpand(&format!(
            "<title>{} · Gisèle Corboud</title>",
            esc(title).replace(MARKER, "GCORBOUD&#95;BUENOS_DIAS_CONTENT_SLOT")
        )),
    );
    reply(
        status,
        "text/html; charset=utf-8",
        s.replacen("</head>", &format!("{STYLE}</head>"), 1)
            .replace(MARKER, &content),
    )
}
fn date(created: &str) -> String {
    format!(
        r#"<time datetime="{}">{}</time>"#,
        esc(created),
        esc(created.get(..10).unwrap_or(created))
    )
}
fn listing(conn: &Connection, shell: &str, uri: &Uri) -> Result<Reply> {
    let n = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .find(|(k, v)| k == "page" && !v.is_empty())
        .map_or(Ok(1), |(_, v)| v.trim().parse::<i64>())
        .map_err(|_| S::BAD_REQUEST)?;
    if !(1..=100000).contains(&n) {
        return Err(S::BAD_REQUEST);
    }
    let mut stmt = db(conn.prepare(
        "SELECT id,title,created FROM posts ORDER BY created DESC,id DESC LIMIT 21 OFFSET ?",
    ))?;
    let rows = db(stmt.query_map([(n - 1) * 20], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    }))?;
    let rows = db(rows.collect::<rusqlite::Result<Vec<_>>>())?;
    let mut s = String::from(
        r#"<header class="page-heading"><h1>Buenos días</h1><p class="page-description">Textos y reflexiones de Gisèle Corboud.</p></header>"#,
    );
    if rows.is_empty() {
        s.push_str(r#"<div class="prose"><p>Todavía no hay publicaciones.</p></div>"#)
    } else {
        s.push_str(r#"<div class="buenos-dias-list">"#);
        for (id, title, created) in rows.iter().take(20) {
            s.push_str(&format!(r#"<article class="buenos-dias-entry">{}<h2><a href="{ROOT}{}/">{}</a></h2></article>"#,date(created),esc(id),esc(title)));
        }
        s.push_str(
            r#"</div><nav class="buenos-dias-pagination" aria-label="Páginas de publicaciones">"#,
        );
        if n > 1 {
            s.push_str(&format!(
                r#"<a class="text-link" href="?page={}">← Anteriores</a>"#,
                n - 1
            ))
        }
        if rows.len() > 20 {
            s.push_str(&format!(
                r#"<a class="text-link" href="?page={}">Más publicaciones →</a>"#,
                n + 1
            ))
        }
        s.push_str("</nav>");
    }
    Ok(page(shell, "Buenos días", s, ROOT, S::OK))
}
pub fn get(conn: &Connection, shell: &str, uri: &Uri) -> Result<Reply> {
    let path = uri.path();
    if matches!(path, ROOT | "/buenos-dias") {
        return listing(conn, shell, uri);
    }
    let (id, tail) = path
        .strip_prefix(ROOT)
        .and_then(|s| s.split_once('/'))
        .filter(|(id, t)| valid(id) && matches!(*t, "" | "image"))
        .ok_or(S::NOT_FOUND)?;
    let row = db(conn
        .query_row(
            "SELECT title,body,created,image_blob,image_type FROM posts WHERE id=?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<Vec<u8>>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional())?;
    let Some((title, body, created, blob, kind)) = row else {
        if tail == "image" {
            return Err(S::NOT_FOUND);
        }
        return Ok(page(shell,"No encontrado",r#"<div class="prose"><h1>Publicación no encontrada</h1><a href="/buenos-dias/">Volver a Buenos días</a></div>"#.into(),ROOT,S::NOT_FOUND));
    };
    let mut image = String::new();
    if let (Some(data), Some(kind)) = (blob, kind) {
        if !matches!(
            kind.as_str(),
            "image/jpeg" | "image/png" | "image/webp" | "image/gif"
        ) {
            return Err(S::SERVICE_UNAVAILABLE);
        }
        if tail == "image" {
            return Ok(reply(S::OK, &kind, data));
        }
        image = format!(
            r#"<figure class="buenos-dias-image"><img src="data:{kind};base64,{}" alt="{}" loading="lazy"></figure>"#,
            STANDARD.encode(data),
            esc(&title)
        );
    } else if tail == "image" {
        return Err(S::NOT_FOUND);
    }
    let s = format!(
        r#"<article><header class="page-heading"><a class="text-link" href="/buenos-dias/">← Buenos días</a><p>{}</p><h1>{}</h1></header>{image}<div class="prose buenos-dias-text">{}</div></article>"#,
        date(&created),
        esc(&title),
        esc(&body)
    );
    Ok(page(shell, &title, s, path, S::OK))
}
