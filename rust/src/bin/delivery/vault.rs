use super::*;
use reqwest::blocking::Client;
use std::{io::Read, net::SocketAddr, time::Duration};
const VAULT: &str = "vault.int.downops.win";
const ARGO: &str = "argocd.int.downops.win";
const LOGIN: &str = "/v1/auth/gitlab-ci/login";
const HARBOR: &str = "/v1/gcorboud/data/gcorboud/harbor-ci";
const MIRROR: &str = "/v1/gcorboud/data/gcorboud/github";
const REVOKE: &str = "/v1/auth/token/revoke-self";
fn http(host: &str) -> Result<Client> {
    // Resolve the internal route only. Preserve HTTPS host, SNI and trust verification.
    Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 Gcorboud-CI")
        .resolve(host, SocketAddr::from(([10, 2, 0, 10], 443)))
        .build()
        .map_err(|_| "HTTPS setup")
}
pub fn request(path: &str, body: Option<Value>, token: Option<&str>) -> Result<Value> {
    let client = http(VAULT)?;
    let url = format!("https://{VAULT}{path}");
    let mut req = if let Some(body) = body {
        client.post(url).json(&body)
    } else {
        client.get(url)
    };
    if let Some(t) = token {
        req = req.header("X-Vault-Token", t)
    }
    let response = req.send().map_err(|_| "Vault transport failed")?;
    require(response.status().is_success(), "Vault rejected request")?;
    let mut bytes = Vec::new();
    response
        .take(1048577)
        .read_to_end(&mut bytes)
        .map_err(|_| "Vault response")?;
    require(bytes.len() <= 1048576, "Vault response size")?;
    if bytes.is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_slice(&bytes).map_err(|_| "invalid Vault response")
    }
}
pub fn webhook() -> Result<()> {
    let payload = json!({"object_kind":"push","ref":"refs/heads/dev","project":{"web_url":"https://10.2.0.11/gcorboud/gcorboud"},"repository":{"url":"ssh://git@10.2.0.11:2222/gcorboud/gcorboud.git"}});
    let response = http(ARGO)?
        .post(format!("https://{ARGO}/api/webhook"))
        .header("X-Gitlab-Event", "Push Hook")
        .json(&payload)
        .send()
        .map_err(|_| "webhook transport")?;
    require(response.status().is_success(), "Argo rejected webhook")
}
pub fn authorize(
    cfg: &Value,
    version: &str,
    sha: &str,
    get: impl Fn(&str) -> String,
) -> Result<&'static str> {
    require(
        cfg["site"] == "gcorboud"
            && cfg["project_id"] == 25
            && cfg["harbor_path"] == "gcorboud/harbor-ci"
            && get("CI_PROJECT_ID") == "25"
            && get("CI_PROJECT_PATH") == "gcorboud/gcorboud"
            && get("CI_COMMIT_REF_PROTECTED") == "true"
            && get("CI_PIPELINE_SOURCE") == "push",
        "protected project push required",
    )?;
    require(
        get("VAULT_TOKEN").is_empty() && !get("VAULT_ID_TOKEN").is_empty(),
        "OIDC only",
    )?;
    require(
        regex::Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+$")
            .unwrap()
            .is_match(version)
            && regex::Regex::new("^[0-9a-f]{40}$").unwrap().is_match(sha),
        "invalid version/revision",
    )?;
    let branch = get("CI_COMMIT_BRANCH");
    let tag = get("CI_COMMIT_TAG");
    if tag.is_empty() && branch == "dev" {
        Ok("dev")
    } else if branch.is_empty() && tag == format!("v{version}") {
        Ok("prod")
    } else {
        Err("dev or exact version tag required")
    }
}
pub fn credentials(
    target: &str,
    jwt: &str,
    mut call: impl FnMut(&str, Option<Value>, Option<&str>) -> Result<Value>,
) -> Result<(Value, Value)> {
    let login = call(
        LOGIN,
        Some(json!({"role":format!("gcorboud-ci-{target}"),"jwt":jwt})),
        None,
    )?;
    let token = Some(string(&login["auth"]["client_token"])?);
    let data = (|| {
        let mut read = |path| -> Result<Value> {
            let mut result = call(path, None, token)?;
            require(result["data"]["data"].is_object(), "invalid KV response")?;
            Ok(result["data"]["data"].take())
        };
        Ok((read(HARBOR)?, read(MIRROR)?))
    })();
    call(REVOKE, Some(json!({})), token)?;
    data
}
fn scheduled(get: impl Fn(&str) -> String) -> bool {
    get("CI_PIPELINE_SOURCE") == "schedule"
        && get("CI_COMMIT_REF_PROTECTED") == "true"
        && !get("VAULT_TOKEN").is_empty()
}
pub fn renew() -> Result<()> {
    require(scheduled(var), "protected legacy schedule required")?;
    let data = request(
        "/v1/auth/token/renew-self",
        Some(json!({})),
        Some(&var("VAULT_TOKEN")),
    )?;
    require(
        data["auth"]["renewable"] == true,
        "existing token not renewable",
    )?;
    println!("Scoped periodic token renewed; publication uses OIDC only");
    Ok(())
}
#[test]
fn protected_routes() {
    use std::collections::HashMap;
    let cfg = json!({"project_id":25,"site":"gcorboud","harbor_path":"gcorboud/harbor-ci"});
    let mut vars = HashMap::from([
        ("CI_PROJECT_ID", "25"),
        ("CI_PROJECT_PATH", "gcorboud/gcorboud"),
        ("CI_COMMIT_BRANCH", "dev"),
        ("CI_COMMIT_REF_PROTECTED", "true"),
        ("CI_PIPELINE_SOURCE", "push"),
        ("VAULT_ID_TOKEN", "fixture"),
    ]);
    let check = |v: &HashMap<&str, &str>| {
        authorize(&cfg, "0.4.0", &"a".repeat(40), |k| {
            v.get(k).copied().unwrap_or_default().into()
        })
    };
    assert_eq!(check(&vars), Ok("dev"));
    for (key, value) in [
        ("CI_PROJECT_PATH", "other"),
        ("CI_PROJECT_ID", "9999"),
        ("CI_COMMIT_REF_PROTECTED", "false"),
        ("CI_COMMIT_BRANCH", "main"),
        ("CI_PIPELINE_SOURCE", "merge_request_event"),
        ("VAULT_TOKEN", "fixture"),
        ("VAULT_ID_TOKEN", ""),
    ] {
        let mut bad = vars.clone();
        bad.insert(key, value);
        assert!(check(&bad).is_err())
    }
    vars.remove("CI_COMMIT_BRANCH");
    vars.insert("CI_COMMIT_TAG", "v0.0.0");
    assert!(check(&vars).is_err());
    vars.insert("CI_COMMIT_TAG", "v0.4.0");
    assert_eq!(check(&vars), Ok("prod"));
    vars.insert("VAULT_TOKEN", "fixture");
    assert!(!scheduled(|k| vars[k].into()));
    vars.insert("CI_PIPELINE_SOURCE", "schedule");
    assert!(scheduled(|k| vars[k].into()));
    assert!(check(&vars).is_err());
}
#[test]
fn scoped_reads_revoke_even_on_failure() {
    for fail in [false, true] {
        let mut calls = Vec::new();
        let result = credentials("dev", "fixture", |path, body, token| {
            calls.push(path.to_string());
            if path == LOGIN {
                assert!(token.is_none());
                assert_eq!(body.unwrap()["role"], "gcorboud-ci-dev");
                return Ok(json!({"auth":{"client_token":"fixture"}}));
            }
            assert!(token.is_some());
            if fail && path == MIRROR {
                return Err("unavailable");
            }
            Ok(json!({"data":{"data":{}}}))
        });
        assert_eq!(result.is_err(), fail);
        assert_eq!(
            calls,
            [
                "/v1/auth/gitlab-ci/login",
                "/v1/gcorboud/data/gcorboud/harbor-ci",
                "/v1/gcorboud/data/gcorboud/github",
                "/v1/auth/token/revoke-self"
            ]
        );
    }
}
