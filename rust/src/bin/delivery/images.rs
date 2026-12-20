use super::*;
const PUSH: &str = "registry.downops.win/gcorboud/gcorboud";
const PULL: &str = "registry.int.downops.win/gcorboud/gcorboud";
fn pin(publisher: bool, tag: &str, digest: &str) -> Result<Value> {
    require(
        regex::Regex::new("^sha256:[a-f0-9]{64}$")
            .unwrap()
            .is_match(digest),
        "invalid pushed digest",
    )?;
    Ok(
        json!({"name":if publisher{"gcorboud-publisher"}else{PULL},"newName":PULL,"newTag":tag,"digest":digest}),
    )
}
pub fn publish(tmp: &Path, robot: &Value, base: &str, tag: &str, sha: &str) -> Result<Value> {
    let docker = |args: &[&str], data: Option<&str>| {
        let operation = match args.first().copied() {
            Some("build") => "build",
            Some("pull") => "pull",
            Some("push") => "push",
            Some("run") => "smoke",
            Some("image") => "verify",
            Some("manifest") => "manifest",
            Some("login") => "login",
            _ => "docker",
        };
        eprintln!("Image operation: {operation}");
        run(
            command("docker")
                .args(args)
                .env("DOCKER_CONFIG", tmp.join("docker"))
                .env("DOCKER_HOST", var("DOCKER_HOST"))
                .env("DOCKER_TLS_CERTDIR", ""),
            data,
        )
    };
    docker(
        &[
            "login",
            "registry.downops.win",
            "--username",
            string(&robot["HARBOR_ROBOT_NAME"])?,
            "--password-stdin",
        ],
        Some(string(&robot["HARBOR_ROBOT_SECRET"])?),
    )?;
    let mut images = Vec::new();
    for publisher in [false, true] {
        eprintln!("Component: {}", if publisher { "publisher" } else { "web" });
        let image_tag = if publisher {
            format!("publisher-{tag}")
        } else {
            tag.to_string()
        };
        let image = format!("{PUSH}:{image_tag}");
        let exists = docker(&["manifest", "inspect", &image], None).is_ok();
        if exists {
            docker(&["pull", &image], None)?;
        } else {
            let url = format!("HUGO_BASEURL={base}/");
            let rev = format!("SOURCE_REVISION={sha}");
            let mut args = vec![
                "build",
                "--build-arg",
                &url,
                "--build-arg",
                &rev,
                "-t",
                &image,
            ];
            if publisher {
                args.extend(["--target", "publisher"])
            }
            args.push(".");
            docker(&args, None)?;
        }
        let revision = docker(
            &[
                "image",
                "inspect",
                "--format",
                r#"{{index .Config.Labels "org.opencontainers.image.revision"}}"#,
                &image,
            ],
            None,
        )?;
        require(revision == sha, "immutable image source mismatch")?;
        if publisher {
            docker(
                &[
                    "run",
                    "--rm",
                    "--network=none",
                    "--read-only",
                    "--cap-drop=ALL",
                    "--security-opt=no-new-privileges",
                    "--tmpfs",
                    "/tmp:rw,noexec,nosuid,size=32m",
                    "-e",
                    "DATA_DIR=/tmp",
                    &image,
                    "--self-test",
                ],
                None,
            )?;
        } else {
            docker(&["run", "--rm", &image, "nginx", "-t"], None)?;
            docker(
                &[
                    "run",
                    "--rm",
                    &image,
                    "grep",
                    "-Fq",
                    base,
                    "/usr/share/nginx/html/index.html",
                ],
                None,
            )?;
        }
        if !exists {
            docker(&["push", &image], None)?;
        }
        let reference = docker(
            &[
                "image",
                "inspect",
                "--format",
                "{{index .RepoDigests 0}}",
                &image,
            ],
            None,
        )?;
        images.push(pin(
            publisher,
            &image_tag,
            reference
                .strip_prefix(&format!("{PUSH}@"))
                .ok_or("unexpected repository digest")?,
        )?);
    }
    Ok(Value::Array(images))
}
#[test]
fn immutable_pair() {
    let digest = format!("sha256:{}", "a".repeat(64));
    assert_eq!(pin(false, "web", &digest).unwrap()["name"], PULL);
    assert_eq!(
        pin(true, "publisher-tag", &digest).unwrap()["name"],
        "gcorboud-publisher"
    );
    assert!(pin(true, "publisher-tag", "latest").is_err())
}
