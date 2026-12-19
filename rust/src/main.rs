mod auth;
mod pages;
mod store;
#[cfg(test)]
mod tests;
mod title;
use auth::Auth;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response, StatusCode as S,
    body::{Bytes, Incoming},
    header::*,
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use rusqlite::Connection;
use serde_json::json;
use std::{
    convert::Infallible,
    env, fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    sync::Semaphore,
    task::spawn_blocking,
    time::timeout,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};
type Result<T> = std::result::Result<T, S>;
type Reply = Response<Full<Bytes>>;
const JSON: &str = "application/json; charset=utf-8";
fn env_or(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.into())
}
fn reply(status: S, kind: &str, data: impl Into<Bytes>) -> Reply {
    let data = data.into();
    Response::builder().status(status).header(CONTENT_TYPE,kind).header(CONTENT_LENGTH,data.len()).header(CACHE_CONTROL,"no-store").header(X_CONTENT_TYPE_OPTIONS,"nosniff").header(REFERRER_POLICY,"strict-origin-when-cross-origin").header(CONTENT_SECURITY_POLICY,"default-src 'self'; img-src 'self' data:; script-src 'self'; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'").body(Full::new(data)).unwrap()
}
struct App {
    path: PathBuf,
    shell: String,
    auth: Option<Auth>,
}
impl App {
    fn connect(&self) -> Result<Connection> {
        store::db(Connection::open_with_flags(
            &self.path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        ))
    }
    fn get(&self, uri: &hyper::Uri) -> Result<Reply> {
        if uri.path() == "/healthz" {
            store::db(self.connect()?.query_row("SELECT 1", [], |_| Ok(())))?;
            return Ok(reply(
                S::OK,
                JSON,
                json!({"status":"ok","revision":env_or("APP_REVISION","development")}).to_string(),
            ));
        }
        if self.auth.is_some() {
            return Err(S::NOT_FOUND);
        }
        pages::get(&self.connect()?, &self.shell, uri)
    }
    fn post(&self, data: &[u8]) -> Result<Reply> {
        let p: store::Post = serde_json::from_slice(data).map_err(|_| S::BAD_REQUEST)?;
        let created = store::publish(&mut self.connect()?, &p, title::headline)?;
        eprintln!("{}", json!({"event":"post_published","created":created}));
        Ok(reply(if created{S::CREATED}else{S::OK},JSON,json!({"published":true,"created":created,"path":format!("/buenos-dias/{}/",p.message_id)}).to_string()))
    }
}
fn single(h: &HeaderMap, key: HeaderName) -> Option<&str> {
    let mut values = h.get_all(key).iter();
    let s = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(s)
}
fn length(h: &HeaderMap) -> Result<usize> {
    if h.contains_key(TRANSFER_ENCODING) {
        return Err(S::BAD_REQUEST);
    }
    let n = single(h, CONTENT_LENGTH)
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or(S::BAD_REQUEST)?;
    if !single(h, CONTENT_TYPE).is_some_and(|s| {
        s.split(';')
            .next()
            .unwrap()
            .trim()
            .eq_ignore_ascii_case("application/json")
    }) {
        return Err(S::UNSUPPORTED_MEDIA_TYPE);
    }
    if !(1..=400000).contains(&n) {
        return Err(S::PAYLOAD_TOO_LARGE);
    }
    Ok(n)
}
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    spawn_blocking(f)
        .await
        .map_err(|_| S::SERVICE_UNAVAILABLE)?
}
async fn handle<B: hyper::body::Body<Data = Bytes> + Send + 'static>(
    app: Arc<App>,
    req: Request<B>,
) -> Result<Reply>
where
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let (parts, body) = req.into_parts();
    if parts.method == Method::GET {
        return blocking(move || app.get(&parts.uri)).await;
    }
    if parts.method != Method::POST
        || app.auth.is_none()
        || parts.uri.path_and_query().map(|p| p.as_str()) != Some("/v1/buenos-dias/posts")
    {
        return Err(S::NOT_FOUND);
    }
    let token = single(&parts.headers, AUTHORIZATION)
        .and_then(|s| s.strip_prefix("Bearer "))
        .ok_or(S::UNAUTHORIZED)?
        .to_owned();
    let private = app.clone();
    blocking(move || private.auth.as_ref().unwrap().verify(&token)).await?;
    let n = length(&parts.headers)?;
    let data = timeout(Duration::from_secs(8), Limited::new(body, n).collect())
        .await
        .map_err(|_| S::BAD_REQUEST)?
        .map_err(|_| S::BAD_REQUEST)?
        .to_bytes();
    if data.len() != n {
        return Err(S::BAD_REQUEST);
    }
    blocking(move || app.post(&data)).await
}
async fn serve(io: impl AsyncRead + AsyncWrite + Unpin, app: Arc<App>) {
    let service = service_fn(move |req: Request<Incoming>| {
        let app = app.clone();
        async move {
            Ok::<_, Infallible>(
                handle(app, req)
                    .await
                    .unwrap_or_else(|status| reply(status, JSON, "")),
            )
        }
    });
    let _ = timeout(
        Duration::from_secs(50),
        http1::Builder::new()
            .keep_alive(false)
            .timer(hyper_util::rt::TokioTimer::new())
            .header_read_timeout(Duration::from_secs(8))
            .serve_connection(TokioIo::new(io), service),
    )
    .await;
}
// Reopen both VSO projections per handshake; never retain an expired certificate.
fn tls(dir: &Path) -> Option<TlsAcceptor> {
    let certs = CertificateDer::pem_file_iter(dir.join("tls.crt"))
        .ok()?
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    let key = PrivateKeyDer::from_pem_file(dir.join("tls.key")).ok()?;
    let cfg = ServerConfig::builder_with_provider(
        tokio_rustls::rustls::crypto::ring::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .ok()?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .ok()?;
    Some(TlsAcceptor::from(Arc::new(cfg)))
}
async fn listen(addr: &str, app: App) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    let app = Arc::new(app);
    let slots = Arc::new(Semaphore::new(16));
    loop {
        let (socket, _) = listener.accept().await?;
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let app = app.clone();
        tokio::spawn(async move {
            let _slot = slot;
            if app.auth.is_some() {
                if let Some(tls) = tls(Path::new(&env_or("TLS_DIR", "/run/publisher-tls"))) {
                    if let Ok(Ok(io)) = timeout(Duration::from_secs(8), tls.accept(socket)).await {
                        serve(io, app).await
                    }
                }
            } else {
                serve(socket, app).await
            }
        });
    }
}
fn main() {
    // SAFETY: before starting any worker threads.
    unsafe {
        libc::umask(0o077);
    }
    let shell =
        fs::read_to_string(env_or("BLOG_SHELL", "/app/shell.html")).expect("read blog shell");
    assert_eq!(shell.matches(pages::MARKER).count(), 1);
    let path = PathBuf::from(env_or("DATA_DIR", "/data")).join("posts.sqlite3");
    let conn = store::init(&path).expect("initialize database");
    if env::args().nth(1).as_deref() == Some("--self-test") {
        let listing = pages::get(&conn, &shell, &"/buenos-dias/".parse().unwrap()).unwrap();
        assert_eq!(listing.status(), S::OK);
        return;
    }
    drop(conn);
    let read = App {
        shell: shell.clone(),
        path: path.clone(),
        auth: None,
    };
    let write = App {
        shell,
        path,
        auth: Some(Auth::new()),
    };
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async{
 let mut term=tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
 tokio::select!{r=listen("127.0.0.1:8081",read)=>r.unwrap(),r=listen("0.0.0.0:8443",write)=>r.unwrap(),_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
 });
}
