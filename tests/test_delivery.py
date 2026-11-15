"""Offline production boundary and exact Vault audience/read-set contracts."""
import json
import ipaddress
import os
from pathlib import Path
import secrets
import unittest
from unittest.mock import patch
from ci import delivery

ROOT = Path(__file__).resolve().parents[1]


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        self.config = json.loads((ROOT / "ci/site.json").read_text())
        self.site = self.config["site"]
        self.environment = {"CI_PROJECT_ID": str(self.config["project_id"]), "CI_PROJECT_PATH": "gcorboud/" + self.site,
            "CI_COMMIT_REF_PROTECTED": "true", "CI_PIPELINE_SOURCE": "push", "CI_COMMIT_BRANCH": "dev",
            "VAULT_ID_TOKEN": secrets.token_urlsafe(24), "VAULT_TOKEN": ""}

    def test_exact_scoped_reads_then_self_revoke(self):
        calls = []
        def request(host, path, *args, **kwargs):
            calls.append(path)
            return {"auth": {"client_token": secrets.token_urlsafe(24)}} if path.endswith("/login") else {"data": {"data": {}}}
        with patch.dict(os.environ, self.environment, clear=True), patch.object(delivery, "request", side_effect=request):
            delivery.credentials(self.site, "dev", self.config)
        self.assertEqual(calls, ["/v1/auth/gitlab-ci/login", "/v1/gcorboud/data/" + self.config["harbor_path"],
            "/v1/gcorboud/data/" + self.site + "/github", "/v1/auth/token/revoke-self"])

    def test_unprotected_other_project_mr_and_main_denied(self):
        for changes in [{"CI_COMMIT_REF_PROTECTED": "false"}, {"CI_PROJECT_ID": "9999"},
                {"CI_PIPELINE_SOURCE": "merge_request_event"}, {"CI_COMMIT_BRANCH": "main"}, {"VAULT_TOKEN": secrets.token_urlsafe(24)}]:
            with self.subTest(changes=list(changes)), patch.dict(os.environ, dict(self.environment, **changes), clear=True), \
                    patch.object(delivery, "request") as req, self.assertRaises(RuntimeError):
                delivery.credentials(self.site, "dev", self.config)
            req.assert_not_called()

    def test_wrong_version_tag_denied(self):
        with patch.dict(os.environ, dict(self.environment, CI_COMMIT_TAG="v0.0.0"), clear=True), self.assertRaises(RuntimeError):
            delivery.credentials(self.site, "prod", self.config)

    def test_production_no_automated_sync(self):
        prod = json.loads((ROOT / "argocd/prod-app.yaml").read_text())
        self.assertEqual(prod["spec"]["source"]["targetRevision"], "main")
        self.assertNotIn("automated", prod["spec"]["syncPolicy"])

    def test_no_production_job_writes_main(self):
        source = (ROOT / "ci/delivery.py").read_text()
        self.assertNotIn("HEAD:main", source)
        self.assertNotIn("sslVerify=false", source)
        self.assertIn("--password-stdin", source)
        self.assertIn("production-receipt.json", source)

    def test_private_api_not_routed_in_nginx(self):
        if self.site == "gcorboud":
            config = (ROOT / "deploy/nginx.conf").read_text()
            self.assertIn("location ^~ /v1/ { return 404; }", config)
            self.assertNotIn("8443", config)

    def test_scoped_keycloak_aliases_keep_public_tls_name(self):
        if self.site == "gcorboud":
            resources = json.loads((ROOT / "k8s/prod/publishing.json").read_text())["items"]
            deployment = next(r for r in resources if r["kind"] == "Deployment")
            aliases = deployment["spec"]["template"]["spec"]["hostAliases"]
            self.assertEqual(len(aliases), 2)
            self.assertTrue(all(ipaddress.ip_address(a["ip"]).is_global for a in aliases))
            self.assertTrue(all(a["hostnames"] == ["keycloak.downops.win"] for a in aliases))


if __name__ == "__main__":
    unittest.main()
