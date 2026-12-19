//! CI receives the minified site as an artifact. The crate-only test harness
//! exercises the same parser on synthetic HTML without a repository checkout.
use percent_encoding::percent_decode_str;
use regex::Regex;
use scraper::{Html, Selector};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};
fn selector(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}
fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path.as_ref()).unwrap_or_else(|_| panic!("read {}", path.as_ref().display()))
}
fn files(root: &Path, extension: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for item in fs::read_dir(root).unwrap() {
        let entry = item.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            paths.extend(files(&path, extension))
        } else if kind.is_file()
            && (extension.is_empty() || path.extension().is_some_and(|s| s == extension))
        {
            paths.push(path)
        }
    }
    paths.sort();
    paths
}
fn relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}
fn digest(data: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(data.as_ref()))
}
fn snapshot(doc: &Html) -> Option<Value> {
    let main = doc.select(&selector("main")).next()?;
    let articles = main.select(&selector("article.prose")).collect::<Vec<_>>();
    let mut content = String::new();
    let mut links = Vec::new();
    let mut headings = Vec::new();
    if articles.is_empty() {
        content.extend(main.text())
    }
    for article in articles {
        content.extend(article.text());
        for a in article.select(&selector("a")) {
            links.push(a.attr("href"));
        }
        for h in article.select(&selector("h2[id],h3[id],h4[id]")) {
            if let Some(id) = h.attr("id").filter(|s| !s.is_empty()) {
                headings.push(id)
            }
        }
    }
    content.retain(|c| !c.is_whitespace());
    // Hugo minifies decorative alt="" to bare alt. The archived parser used null
    // for bare attributes; verify_page still rejects a missing alt attribute.
    let images=main.select(&selector("img")).map(|img|json!({"src":img.attr("src"),"alt":img.attr("alt").filter(|v| !v.is_empty()),"width":img.attr("width"),"height":img.attr("height")})).collect::<Vec<_>>();
    Some(
        json!({"text_sha256":digest(content),"links":links,"images":images,"heading_ids":headings}),
    )
}
fn sources(root: &Path) -> Map<String, Value> {
    files(&root.join("content"), "md")
        .iter()
        .map(|p| (relative(p, root), json!(digest(fs::read(p).unwrap()))))
        .collect()
}
fn baseline(root: &Path) -> Value {
    serde_json::from_str(&text(
        root.join("tests/fixtures/presentation-baseline.json"),
    ))
    .unwrap()
}
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}
fn decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8().unwrap().into_owned()
}
fn contains(text: &str, values: &[&str]) {
    for v in values {
        assert!(text.contains(v), "missing {v}")
    }
}
#[test]
fn parser_contract() {
    let html = Html::parse_document(
        r#"<main id=x>Skip<img src='x.jpg' alt='test' width=100 height=80><article class=prose> A &amp; B <a href='/ok'>C</a><h2 id=anchor>D</h2></article></main>"#,
    );
    let data = snapshot(&html).unwrap();
    assert_eq!(data["text_sha256"], digest("A&BCD"));
    assert_eq!(data["links"], json!(["/ok"]));
    assert_eq!(data["heading_ids"], json!(["anchor"]));
    assert_eq!(data["images"][0]["height"], "80");
    assert_eq!(decode("d%C3%ADas"), "días");
    let decorative = Html::parse_document("<main><img src=x alt></main>");
    assert_eq!(
        snapshot(&decorative).unwrap()["images"][0]["alt"],
        Value::Null
    );
    assert_eq!(data["images"][0]["alt"], "test");
}
#[test]
#[ignore = "requires full checkout"]
fn archival_content() {
    let root = root();
    let mut actual = sources(&root);
    assert!(actual.remove("content/buenos-dias/_index.md").is_some());
    assert_eq!(Value::Object(actual), baseline(&root)["source_files"]);
    let images = Regex::new(r#""(/images/[^"\n]+)""#).unwrap();
    for path in files(&root.join("content"), "md") {
        let body = text(&path);
        for url in [
            "www.artsalud.biz",
            "www.artsalud.org",
            "calbosquer.com/eventos/exposicion",
            "video.dainutekstai.lt",
        ] {
            assert!(!body.contains(url));
        }
        let gallery =
            path.parent().unwrap() == root.join("content/galerias") && !path.ends_with("_index.md");
        if gallery {
            assert!(images.is_match(&body), "missing artwork: {path:?}")
        }
        for cap in images.captures_iter(&body) {
            let url = &cap[1];
            assert!(
                root.join("static").join(decode(&url[1..])).is_file(),
                "{url}"
            );
            if gallery {
                assert!(!url.contains("/publicidad/"))
            }
        }
    }
    assert!(
        !text(root.join("content/biografia.md"))
            .lines()
            .any(|l| matches!(l, "2008" | "2009"))
    );
    contains(
        &text(root.join("content/archivo-original.md")),
        &[
            "¿Qué es el arte?",
            "salvaguarda de la lengua",
            "antiguas artes alquímicas",
            "333€",
            "Webs amigas",
            "Ms5iU0JKftw",
            "1116928_1.mp3",
            "España Directo",
        ],
    );
    for path in files(&root.join("static/images/art"), "gif") {
        let data = fs::read(&path).unwrap();
        if data.starts_with(b"GIF") {
            for n in [6, 8] {
                assert!(u16::from_le_bytes([data[n], data[n + 1]]) > 32, "{path:?}")
            }
        }
    }
}
#[test]
#[ignore = "requires full checkout"]
fn navigation_layout_and_private_api() {
    let root = root();
    let css = text(root.join("assets/css/main.css"));
    let js = text(root.join("assets/js/site.js"));
    let layout = text(root.join("layouts/baseof.html"));
    contains(
        &css,
        &[
            "prefers-reduced-motion: no-preference",
            "prefers-reduced-motion: reduce",
            "animation: none !important",
            ".mobile-menu[open] .main-nav",
            ".image-grid .media-frame { aspect-ratio: 4 / 3; }",
            ".image-grid .media-frame img { position: absolute; inset: 0; width: 100%; height: 100%; }",
            ".card-grid, .image-grid { grid-template-columns: 1fr; }",
        ],
    );
    assert!(!css.contains(".js main"));
    contains(
        &js,
        &[
            "requestAnimationFrame(update)",
            "passive: true",
            "image.addEventListener('error'",
            "header.addEventListener('focusin'",
            "event.key === 'Escape'",
            "toggle.focus()",
            "event.relatedTarget && !header.contains(event.relatedTarget)",
        ],
    );
    assert!(!js.contains("queueMicrotask(") && !js.contains("nav.addEventListener('click'"));
    contains(
        &layout,
        &[
            r#"<details class="mobile-menu">"#,
            r#"<summary class="nav-toggle">Menú</summary>"#,
        ],
    );
    assert!(!layout.contains(r#"<details class="mobile-menu" open"#));
    let nginx = text(root.join("deploy/nginx.conf"));
    assert!(nginx.contains("location ^~ /v1/ { return 404; }"));
    assert!(!nginx.contains("8443"));
    let delivery = text(root.join("rust/src/bin/delivery/main.rs"))
        + &text(root.join("rust/src/bin/delivery/images.rs"));
    assert!(!delivery.contains("HEAD:main") && !delivery.contains("sslVerify=false"));
    contains(&delivery, &["--password-stdin", "production-receipt.json"]);
}
fn verify_page(doc: &Html, public: &Path, page: &Path, displayed: &mut HashSet<String>) {
    for image in doc.select(&selector("img")) {
        for dimension in ["width", "height"] {
            assert!(
                image.attr(dimension).unwrap().parse::<usize>().unwrap() > 32,
                "{page:?}"
            )
        }
        assert!(image.attr("alt").is_some());
        if let Some(src) = image.attr("src") {
            displayed.insert(decode(src));
        }
    }
    for script in doc.select(&selector("script")) {
        assert!(
            script.attr("defer").is_some()
                && script.attr("integrity").is_some_and(|s| !s.is_empty())
        );
        assert!(
            public
                .join(script.attr("src").unwrap().trim_start_matches('/'))
                .is_file()
        )
    }
    for element in doc.select(&selector("a[href],img[src]")) {
        let url = element
            .attr(if element.value().name() == "img" {
                "src"
            } else {
                "href"
            })
            .unwrap();
        let path = url.split(['?', '#']).next().unwrap();
        if path.is_empty() || path.starts_with("//") || url::Url::parse(url).is_ok() {
            continue;
        }
        let mut target = if let Some(p) = path.strip_prefix('/') {
            public.join(decode(p))
        } else {
            page.parent().unwrap().join(decode(path))
        };
        if target.is_dir() {
            target.push("index.html")
        }
        assert!(target.is_file(), "broken link {url} in {page:?}")
    }
}
#[test]
#[ignore = "requires Hugo artifact"]
fn built_site() {
    let dir = env::var("PUBLIC_DIR").unwrap();
    let public = Path::new(&dir);
    let root = root();
    let mut expected = baseline(&root);
    let pages = expected["pages"].as_object_mut().unwrap();
    let mut displayed = HashSet::new();
    for page in files(public, "html") {
        let doc = Html::parse_document(&text(&page));
        verify_page(&doc, public, &page, &mut displayed);
        if let Some(before) = pages.remove(&relative(&page, public)) {
            let after = snapshot(&doc).unwrap();
            for key in ["text_sha256", "images", "links"] {
                assert_eq!(after[key], before[key], "{page:?} {key}");
            }
            for id in before["heading_ids"].as_array().unwrap() {
                assert!(
                    after["heading_ids"].as_array().unwrap().contains(id),
                    "missing anchor {id}"
                )
            }
            let mut ids = HashSet::new();
            for element in doc.select(&selector("main[id],main [id]")) {
                assert!(
                    ids.insert(element.attr("id").unwrap()),
                    "duplicate id in {page:?}"
                )
            }
        }
    }
    assert!(pages.is_empty(), "missing pages: {:?}", pages.keys());
    let static_dir = root.join("static");
    for path in files(&static_dir.join("images/art"), "") {
        assert!(
            displayed.contains(&format!("/{}", relative(&path, &static_dir))),
            "missing artwork {path:?}"
        )
    }
    let foundation = text(public.join("fundacion/index.html"));
    assert!(
        foundation
            .replace('"', "")
            .contains("href=tel:+34981221525")
    );
    assert!(
        !Regex::new(r#"<ol\s+start=["']?981221525"#)
            .unwrap()
            .is_match(&foundation)
    );
    for (page, classes) in [
        ("biografia", "career-timeline timeline-year education-list"),
        ("literatura", "document-quotation reading-layout--indexed"),
        (
            "fundacion",
            "artist-roster event-detail reading-layout--indexed",
        ),
        ("contacto", "contact-details contact-detail"),
        (
            "blog/espacio-del-lector",
            "reader-comment reader-reply comment-field",
        ),
        (
            "blog/eventos-2007",
            "schedule-entry interview-question interview-answer",
        ),
        ("galerias/kuas-proteccion", "kua-grid kua-sheet fact-list"),
        ("criticas/ramon-casale", "source-line document-quotation"),
    ] {
        let body = text(public.join(page).join("index.html"));
        contains(&body, &classes.split_whitespace().collect::<Vec<_>>());
        if page == "galerias/kuas-proteccion" {
            assert_eq!(
                Html::parse_document(&body)
                    .select(&selector("main .kua-sheet"))
                    .count(),
                9
            )
        }
    }
}
#[test]
#[ignore = "manual review only; never rebaseline in CI"]
fn capture_snapshot() {
    let root = root();
    let public = PathBuf::from(env::var("PUBLIC_DIR").unwrap());
    let output = PathBuf::from(env::var("SNAPSHOT_OUTPUT").unwrap());
    let mut pages = Map::new();
    for page in files(&public, "html") {
        if let Some(data) = snapshot(&Html::parse_document(&text(&page))) {
            pages.insert(relative(&page, &public), data);
        }
    }
    let data = json!({"contract":"Gcorboud presentation only; preserve all original content and values","source_files":sources(&root),"pages":pages});
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).unwrap()
    }
    use std::io::Write;
    writeln!(fs::File::create_new(output).unwrap(), "{data:#}").unwrap();
}
