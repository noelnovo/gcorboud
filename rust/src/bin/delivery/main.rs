//! Protected delivery and periodic renewal are deliberately separate modes.
mod images;
mod vault;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
};
use tempfile::TempDir;
type Result<T> = std::result::Result<T, &'static str>;
const DEV: &str = "k8s/dev/kustomization.yaml";
const REPO: &str = "https://gitlab.int.downops.win/gcorboud/gcorboud.git";
const GIT: &[&str] = &[
    "-c",
    "http.curloptResolve=gitlab.int.downops.win:443:10.2.0.10",
    "-c",
    "credential.helper=",
];
fn read(p: &str) -> Result<String> {
    fs::read_to_string(p).map_err(|_| "missing input")
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| "invalid JSON")
}
fn string(v: &Value) -> Result<&str> {
    v.as_str().filter(|s| !s.is_empty()).ok_or("missing field")
}
fn write(p: &str, data: &Value) -> Result<()> {
    fs::write(p, format!("{data:#}\n")).map_err(|_| "write failed")
}
fn var(k: &str) -> String {
    env::var(k).unwrap_or_default()
}
fn require(ok: bool, reason: &'static str) -> Result<()> {
    if ok { Ok(()) } else { Err(reason) }
}
fn run(cmd: &mut Command, input: Option<&str>) -> Result<String> {
    // Only explicitly selected child variables; never forward Vault or runner credentials.
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "command unavailable")?;
    if let Some(s) = input {
        child
            .stdin
            .take()
            .ok_or("stdin")?
            .write_all(s.as_bytes())
            .map_err(|_| "stdin")?;
    }
    let out = child.wait_with_output().map_err(|_| "command failed")?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
        let category = [
            "no space left",
            "timeout",
            "connection reset",
            "connection refused",
            "no such host",
            "failed to resolve",
            "manifest unknown",
            "failed to solve",
            "certificate",
            "access denied",
            "unauthorized",
            "not found",
            "permission denied",
            "could not compile",
        ]
        .into_iter()
        .find(|hint| err.contains(*hint))
        .unwrap_or("unclassified");
        eprintln!("Delivery command failure: {category}");
        return Err("command failed; private diagnostics withheld");
    }
    String::from_utf8(out.stdout)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "invalid output")
}
fn command(name: &str) -> Command {
    let mut cmd = Command::new(name);
    cmd.env_clear();
    for k in ["HOME", "PATH", "SSL_CERT_FILE", "SSL_CERT_DIR"] {
        if let Ok(v) = env::var(k) {
            cmd.env(k, v);
        }
    }
    cmd
}
fn git(args: &[&str]) -> Result<String> {
    run(command("git").args(args), None)
}
fn gitlab(args: &[&str]) -> Result<String> {
    let mut cmd = command("git");
    use base64::{Engine, engine::general_purpose::STANDARD};
    let token = var("CI_JOB_TOKEN");
    require(!token.is_empty(), "missing GitLab job identity")?;
    let auth = STANDARD.encode(format!("gitlab-ci-token:{token}"));
    // URL-scoped, process-only Git configuration: no credentials in argv, files or logs.
    cmd.args(GIT)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_COUNT", "2")
        .env("GIT_CONFIG_KEY_0", format!("http.{REPO}.extraHeader"))
        .env("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {auth}"))
        .env("GIT_CONFIG_KEY_1", "http.followRedirects")
        .env("GIT_CONFIG_VALUE_1", "false");
    run(&mut cmd, None)
}
fn mirror(tmp: &Path, key: &str, reference: &str) -> Result<()> {
    let key_path = tmp.join("mirror-key");
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&key_path)
        .and_then(|mut f| f.write_all(key.as_bytes()))
        .map_err(|_| "mirror key setup")?;
    let mut cmd = command("git");
    let known = tmp.join("known_hosts");
    fs::copy("ci/github_known_hosts", &known).map_err(|_| "missing host keys")?;
    let ssh = format!(
        "ssh -i {} -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile={}",
        key_path.display(),
        known.display()
    );
    cmd.env("GIT_SSH_COMMAND", ssh).args([
        "push",
        "git@github.com:noelnovo/gcorboud.git",
        reference,
    ]);
    run(&mut cmd, None)?;
    Ok(())
}
fn compatible(changed: &str, current: &Value, images: &Value) -> bool {
    changed.lines().all(|p| p == DEV) && current["images"] == *images
}
fn writeback(sha: &str, tag: &str, images: &Value) -> Result<String> {
    gitlab(&["fetch", REPO, "dev"])?;
    let head = git(&["rev-parse", "FETCH_HEAD"])?;
    if head != sha {
        let changed = git(&["diff", "--name-only", sha, &head])?;
        let current = parse(&git(&["show", &format!("{head}:{DEV}")])?)?;
        require(
            compatible(&changed, &current, images),
            "superseded source; refusing stale GitOps writeback",
        )?;
    }
    git(&["checkout", "-B", "gitops-writeback", "FETCH_HEAD"])?;
    let mut current = parse(&read(DEV)?)?;
    if current["images"] != *images {
        current["images"] = images.clone();
        write(DEV, &current)?;
        git(&["add", DEV])?;
        git(&[
            "-c",
            "user.name=gcorboud GitOps CI",
            "-c",
            "user.email=gcorboud-ci@downops.win",
            "commit",
            "-m",
            &format!("[gitops] gcorboud {tag}"),
        ])?;
        gitlab(&["push", "-o", "ci.skip", REPO, "HEAD:dev"])?;
    }
    vault::webhook()?;
    git(&["rev-parse", "HEAD"])
}
fn main_tip(sha: &str) -> Result<()> {
    gitlab(&["fetch", REPO, "main"])?;
    require(
        git(&["rev-parse", "FETCH_HEAD"])? == sha,
        "production tag must equal approved main",
    )
}
fn receipt(sha: &str, version: &str, images: &Value) -> Value {
    json!({"site":"gcorboud","source_revision":sha,"tag":format!("v{version}"),"images":images,"pipeline_id":var("CI_PIPELINE_ID"),"job_id":var("CI_JOB_ID")})
}
fn deliver() -> Result<()> {
    let cfg = parse(&read("ci/site.json")?)?;
    let version = read("VERSION")?;
    let version = version.trim();
    let sha = var("CI_COMMIT_SHA");
    let target = vault::authorize(&cfg, version, &sha, var)?;
    require(git(&["rev-parse", "HEAD"])? == sha, "checkout mismatch")?;
    if target == "prod" {
        main_tip(&sha)?;
    }
    let (robot, mirror_data) = vault::credentials(target, &var("VAULT_ID_TOKEN"), vault::request)?;
    let base = string(&cfg[format!("{target}_url")])?;
    let tag = format!(
        "{}{version}-{sha}",
        if target == "dev" { "dev-" } else { "" }
    );
    let tmp = TempDir::new_in("/tmp").map_err(|_| "private workspace")?;
    fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))
        .map_err(|_| "private permissions")?;
    let images = images::publish(tmp.path(), &robot, base, &tag, &sha)?;
    let (revision, reference) = if target == "dev" {
        (Some(writeback(&sha, &tag, &images)?), "HEAD:dev".into())
    } else {
        main_tip(&sha)?;
        write("production-receipt.json", &receipt(&sha, version, &images))?;
        (None, format!("refs/tags/v{version}:refs/tags/v{version}"))
    };
    mirror(
        tmp.path(),
        string(&mirror_data["GITHUB_SSH_PRIVATE_KEY"])?,
        &reference,
    )?;
    println!(
        "{}",
        json!({"site":"gcorboud","environment":target,"source_revision":sha,"images":images,"gitops_revision":revision,"production_sync":"operator-only"})
    );
    Ok(())
}
fn main() {
    let arg = env::args().nth(1).unwrap_or_default();
    let result = match arg.as_str() {
        "publish" => deliver(),
        "renew" => vault::renew(),
        _ => Err("expected publish or renew"),
    };
    if let Err(reason) = result {
        eprintln!("{}", json!({"delivery_failed":true,"detail":reason}));
        std::process::exit(1)
    }
}
#[test]
fn routing() {
    let images = json!([{"name":"web"},{"name":"publisher"}]);
    let current = json!({"images":images});
    assert!(compatible(DEV, &current, &images));
    assert!(!compatible("VERSION", &current, &images));
    assert!(!compatible(DEV, &current, &json!([])));
    let r = receipt("revision", "0.4.0", &images);
    assert_eq!(r["tag"], "v0.4.0");
    assert_eq!(r["images"], images);
    assert_eq!(r.as_object().unwrap().len(), 6);
}
