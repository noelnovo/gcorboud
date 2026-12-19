use super::*;
use store::{Post, publish};
fn post(i: u32, text: &str) -> Post {
    serde_json::from_value(json!({"message_id":format!("{i:064x}"),"text":text})).unwrap()
}
fn setup() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("posts.sqlite3");
    store::init(&path).unwrap();
    (
        dir,
        App {
            path,
            shell: format!(
                "<title>site</title><link rel=\"canonical\" href=\"/\"></head>{}",
                pages::MARKER
            ),
            auth: None,
        },
    )
}
async fn read(app: &App, path: &str) -> String {
    let r = app.get(&path.parse().unwrap()).unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers().contains_key(CONTENT_SECURITY_POLICY));
    String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}
#[tokio::test]
async fn legacy_database() {
    let (_dir, app) = setup();
    let conn = app.connect().unwrap();
    conn.execute_batch("DROP TABLE posts; CREATE TABLE posts (id TEXT PRIMARY KEY,title TEXT NOT NULL,body TEXT NOT NULL,created TEXT NOT NULL,payload_hash TEXT NOT NULL);").unwrap();
    let id = "a".repeat(64);
    conn.execute("INSERT INTO posts VALUES (?, 'Original','abc','2025-01-01T00:00:00.000001+00:00','ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')",[&id]).unwrap();
    drop(conn);
    let mut conn = store::init(&app.path).unwrap();
    let p: Post = serde_json::from_value(json!({"message_id":id,"text":"abc"})).unwrap();
    assert!(!publish(&mut conn, &p, |_, _| panic!()).unwrap());
    assert!(
        read(&app, &format!("/buenos-dias/{id}/"))
            .await
            .contains("Original")
    );
}
#[tokio::test]
async fn reads_and_retries() {
    let (_dir, app) = setup();
    let mut conn = app.connect().unwrap();
    assert!(read(&app, "/buenos-dias").await.contains("Todavía"));
    assert_eq!(
        app.get(&"/buenos-dias/?page=-1".parse().unwrap())
            .unwrap_err(),
        S::BAD_REQUEST
    );
    let id = "b".repeat(64);
    let path = format!("/buenos-dias/{id}/");
    assert_eq!(app.get(&path.parse().unwrap()).unwrap().status(), 404);
    let text = format!("<script>\n{}", "áéíóú ñ\n".repeat(7000));
    let p: Post = serde_json::from_value(
        json!({"message_id":id,"text":text,"image":{"content_type":"image/png","data":"YWJj"}}),
    )
    .unwrap();
    assert!(
        publish(&mut conn, &p, |_, image| {
            assert!(image);
            r"Una reflexión \1 $1 <name>".into()
        })
        .unwrap()
    );
    drop(conn);
    let listing = read(&app, "/buenos-dias/").await;
    assert!(!listing.contains("áéí"));
    assert!(listing.contains(&path));
    let detail = read(&app, &path).await;
    assert!(detail.contains(r"Una reflexión \1 $1 &lt;name&gt;"));
    assert!(detail.contains("&lt;script&gt;"));
    assert!(detail.contains("data:image/png;base64,YWJj"));
    assert!(detail.contains(&text[8..]));
    assert_eq!(read(&app, &format!("{path}image")).await, "abc");
    let req = Request::post("/v1/buenos-dias/posts")
        .body(Full::new(Bytes::new()))
        .unwrap();
    assert_eq!(handle(Arc::new(app), req).await.unwrap_err(), S::NOT_FOUND);
}
#[tokio::test]
async fn limits() {
    let (_dir, app) = setup();
    let mut c = app.connect().unwrap();
    for text in [" ", "\0", &"x".repeat(65537)] {
        assert_eq!(
            publish(&mut c, &post(0, text), |_, _| panic!()),
            Err(S::BAD_REQUEST)
        )
    }
    for i in 0..30 {
        assert!(publish(&mut c, &post(i, "a"), |_, _| "title".into()).unwrap())
    }
    assert_eq!(
        publish(&mut c, &post(31, "a"), |_, _| "title".into()),
        Err(S::TOO_MANY_REQUESTS)
    );
    assert!(!publish(&mut c, &post(0, "a"), |_, _| panic!()).unwrap());
    assert_eq!(
        publish(&mut c, &post(0, "b"), |_, _| panic!()),
        Err(S::CONFLICT)
    );
    assert!(
        read(&app, "/buenos-dias/")
            .await
            .contains("Más publicaciones")
    );
    assert!(
        read(&app, "/buenos-dias/?page=2")
            .await
            .contains("Anteriores")
    );
    let mut h = HeaderMap::new();
    h.insert(CONTENT_LENGTH, "400001".parse().unwrap());
    h.insert(CONTENT_TYPE, JSON.parse().unwrap());
    assert_eq!(length(&h), Err(S::PAYLOAD_TOO_LARGE));
    h.append(CONTENT_LENGTH, "1".parse().unwrap());
    assert_eq!(length(&h), Err(S::BAD_REQUEST));
}

pub async fn private_endpoint(auth: Auth, token: String) {
    let (_dir, mut app) = setup();
    app.auth = Some(auth);
    let app = Arc::new(app);
    assert_eq!(
        app.get(&"/buenos-dias/".parse().unwrap()).unwrap_err(),
        S::NOT_FOUND
    );
    assert_eq!(
        app.get(&"/healthz".parse().unwrap()).unwrap().status(),
        S::OK
    );
    let request = |image: &str| {
        let data=json!({"message_id":"d".repeat(64),"text":"","image":{"content_type":image,"data":"YWJj"}}).to_string();
        Request::post("/v1/buenos-dias/posts")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, JSON)
            .header(CONTENT_LENGTH, data.len())
            .body(Full::new(Bytes::from(data)))
            .unwrap()
    };
    let mut missing = request("image/png");
    missing.headers_mut().remove(AUTHORIZATION);
    assert_eq!(
        handle(app.clone(), missing).await.unwrap_err(),
        S::UNAUTHORIZED
    );
    assert_eq!(
        handle(app.clone(), request("image/svg+xml"))
            .await
            .unwrap_err(),
        S::UNSUPPORTED_MEDIA_TYPE
    );
    for status in [S::CREATED, S::OK] {
        let r = handle(app.clone(), request("image/png")).await.unwrap();
        assert_eq!(r.status(), status);
        let v: serde_json::Value =
            serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
        assert_eq!(
            v,
            json!({"published":true,"created":status==S::CREATED,"path":format!("/buenos-dias/{}/","d".repeat(64))})
        );
    }
}
