"""Scoped OIDC -> tested immutable images -> environment-only GitOps writeback.

Production only publishes on a protected version tag and explicit manual job;
its non-secret receipt is pinned through a reviewed MAIN MR by the operator.
"""
import http.client
import json
import os
from pathlib import Path
import re
import socket
import ssl
import subprocess
import tempfile


def command(args, env=None, data=None):
    r = subprocess.run(args, env=env, input=data, capture_output=True)
    if r.returncode:
        raise RuntimeError(args[0] + " operation failed; private diagnostics withheld")
    return r.stdout.decode().strip()


def request(host, path, method="GET", data=None, headers=None):
    class Connection(http.client.HTTPSConnection):
        def connect(self):
            address = "10.2.0.10" if self.host in {"vault.int.downops.win", "argocd.int.downops.win"} else self.host
            self.sock = self._context.wrap_socket(socket.create_connection((address, 443), timeout=30), server_hostname=self.host)
    connection = Connection(host, context=ssl.create_default_context(), timeout=30)
    try:
        connection.request(method, path, body=None if data is None else json.dumps(data).encode(),
            headers={"Content-Type": "application/json", "User-Agent": "Mozilla/5.0 Gcorboud-CI", **(headers or {})})
        r = connection.getresponse()
        raw = r.read(1048576)
        if not 200 <= r.status < 300:
            raise RuntimeError("HTTPS request rejected: " + str(r.status))
        return json.loads(raw) if raw else {}
    finally:
        connection.close()


def credentials(site, env, config):
    expected = {"CI_PROJECT_ID": str(config["project_id"]), "CI_PROJECT_PATH": "gcorboud/" + site,
        "CI_COMMIT_REF_PROTECTED": "true", "CI_PIPELINE_SOURCE": "push"}
    if any(os.environ.get(k) != v for k, v in expected.items()):
        raise RuntimeError("Protected exact-project push required")
    if env == "dev" and os.environ.get("CI_COMMIT_BRANCH") != "dev":
        raise RuntimeError("DEV branch required")
    if env == "prod" and os.environ.get("CI_COMMIT_TAG") != "v" + Path("VERSION").read_text().strip():
        raise RuntimeError("Exact version tag required")
    if os.environ.get("VAULT_TOKEN"):
        raise RuntimeError("Legacy Vault token input must be dropped; scoped OIDC only")
    token = request("vault.int.downops.win", "/v1/auth/gitlab-ci/login", "POST",
        {"role": site + "-ci-" + env, "jwt": os.environ["VAULT_ID_TOKEN"]})["auth"]["client_token"]
    try:
        return {key: request("vault.int.downops.win", "/v1/gcorboud/data/" + path,
            headers={"X-Vault-Token": token})["data"]["data"] for key, path in {
                "harbor": config["harbor_path"], "mirror": site + "/github"}.items()}
    finally:
        request("vault.int.downops.win", "/v1/auth/token/revoke-self", "POST", {}, {"X-Vault-Token": token})


def main():
    config = json.loads(Path("ci/site.json").read_text())
    site = config["site"]
    sha, version = os.environ["CI_COMMIT_SHA"], Path("VERSION").read_text().strip()
    if not re.fullmatch("[a-f0-9]{40}", sha) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise RuntimeError("Invalid revision/version")
    env = "prod" if os.environ.get("CI_COMMIT_TAG") else "dev"
    creds = credentials(site, env, config)
    tag = ("dev-" if env == "dev" else "") + version + "-" + sha
    push = "registry.downops.win/gcorboud/" + site
    pull = "registry.int.downops.win/gcorboud/" + site
    base = config[env + "_url"]
    repo = "https://gitlab.int.downops.win/gcorboud/" + site + ".git"
    with tempfile.TemporaryDirectory(prefix=site + "-delivery-") as temporary:
        tmp = Path(temporary)
        child = dict(os.environ, DOCKER_CONFIG=str(tmp / "docker"), GIT_TERMINAL_PROMPT="0")
        robot = creds["harbor"]
        command(["docker", "login", "registry.downops.win", "--username", robot["HARBOR_ROBOT_NAME"], "--password-stdin"], child, robot["HARBOR_ROBOT_SECRET"].encode())
        images = []
        for component in (["web", "publisher"] if site == "gcorboud" else ["web"]):
            image_tag = ("publisher-" if component == "publisher" else "") + tag
            image = push + ":" + image_tag
            exists = subprocess.run(["docker", "manifest", "inspect", image], env=child, capture_output=True).returncode == 0
            if exists:
                command(["docker", "pull", image], child)
            else:
                args = ["docker", "build", "--build-arg", "HUGO_BASEURL=" + base + "/", "--build-arg", "SOURCE_REVISION=" + sha, "-t", image]
                if component == "publisher":
                    args += ["--target", "publisher"]
                command(args + ["."], child)
            revision = command(["docker", "image", "inspect", "--format", '{{index .Config.Labels "org.opencontainers.image.revision"}}', image], child)
            if revision != sha:
                raise RuntimeError("Immutable image source mismatch")
            if component == "publisher":
                command(["docker", "run", "--rm", "-i", "--read-only", "--cap-drop=ALL", "--security-opt=no-new-privileges",
                    "--tmpfs", "/tmp:rw,noexec,nosuid,size=32m", "-e", "PYTHONPATH=/app", image, "python3", "-"], child, Path("publisher/test_app.py").read_bytes())
            else:
                command(["docker", "run", "--rm", image, "nginx", "-t"], child)
                # Verify the served Hugo build contains the correct canonical origin.
                command(["docker", "run", "--rm", image, "sh", "-c", "grep -F '" + base + "' /usr/share/nginx/html/index.html >/dev/null"], child)
            if not exists:
                command(["docker", "push", image], child)
            ref = command(["docker", "image", "inspect", "--format", "{{index .RepoDigests 0}}", image], child)
            digest = ref.split("@", 1)[1]
            if not re.fullmatch("sha256:[a-f0-9]{64}", digest):
                raise RuntimeError("Invalid pushed digest")
            images.append({"name": "gcorboud-publisher" if component == "publisher" else pull,
                "newName": pull, "newTag": image_tag, "digest": digest})
        ask = tmp / "askpass"
        ask.write_text('#!/usr/bin/env python3\nimport os,sys\nprint("gitlab-ci-token" if "username" in sys.argv[1].lower() else os.environ["CI_JOB_TOKEN"])\n')
        ask.chmod(0o700)
        child["GIT_ASKPASS"] = str(ask)
        git = ["git", "-c", "http.curloptResolve=gitlab.int.downops.win:443:10.2.0.10", "-c", "credential.helper="]
        if env == "dev":
            command(git + ["fetch", repo, "dev"], child)
            head = command(["git", "rev-parse", "FETCH_HEAD"])
            manifest = "k8s/dev/kustomization.yaml"
            if head != sha:
                changed = set(command(["git", "diff", "--name-only", sha, head]).splitlines())
                current = json.loads(command(["git", "show", head + ":" + manifest]))
                if changed - {manifest} or current.get("images") != images:
                    raise RuntimeError("Superseded source; refusing stale GitOps writeback")
            command(["git", "checkout", "-B", "gitops-writeback", "FETCH_HEAD"])
            p = Path(manifest)
            current = json.loads(p.read_text())
            already = current.get("images") == images
            current["images"] = images
            p.write_text(json.dumps(current, indent=2) + "\n")
            command(["git", "config", "user.name", site + " GitOps CI"])
            command(["git", "config", "user.email", site + "-ci@downops.win"])
            command(["git", "add", manifest])
            if not already:
                command(["git", "commit", "-m", "[gitops] " + site + " " + tag])
                command(git + ["push", "-o", "ci.skip", repo, "HEAD:dev"], child)
            request("argocd.int.downops.win", "/api/webhook", "POST", {"object_kind": "push", "ref": "refs/heads/dev",
                "project": {"web_url": "https://10.2.0.11/gcorboud/" + site},
                "repository": {"url": "ssh://git@10.2.0.11:2222/gcorboud/" + site + ".git"}}, {"X-Gitlab-Event": "Push Hook"})
        else:
            command(git + ["fetch", repo, "main"], child)
            if command(["git", "rev-parse", "FETCH_HEAD"]) != sha:
                raise RuntimeError("Production tag must equal current approved MAIN")
            Path("production-receipt.json").write_text(json.dumps({"site": site, "source_revision": sha, "tag": "v" + version,
                "images": images, "pipeline_id": os.environ["CI_PIPELINE_ID"], "job_id": os.environ["CI_JOB_ID"]}, indent=2) + "\n")
        key, known = tmp / "mirror-key", tmp / "known_hosts"
        key.write_text(creds["mirror"]["GITHUB_SSH_PRIVATE_KEY"])
        known.write_text(Path("ci/github_known_hosts").read_text())
        key.chmod(0o600)
        child["GIT_SSH_COMMAND"] = "ssh -i " + str(key) + " -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=" + str(known)
        mirror_ref = "HEAD:dev" if env == "dev" else "refs/tags/v" + version + ":refs/tags/v" + version
        command(["git", "push", "git@github.com:noelnovo/" + site + ".git", mirror_ref], child)
        print(json.dumps({"site": site, "environment": env, "source_revision": sha, "images": images,
            "gitops_revision": command(["git", "rev-parse", "HEAD"]) if env == "dev" else None, "production_sync": "operator-only"}))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(json.dumps({"delivery_failed": True, "error_class": type(error).__name__,
            "detail": str(error) if isinstance(error, RuntimeError) else "private diagnostics withheld"}))
        raise SystemExit(1)
