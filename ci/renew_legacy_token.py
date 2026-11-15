"""Preserve the pre-existing scoped periodic-token schedule, not app delivery."""
import os
from delivery import request

if os.environ.get("CI_PIPELINE_SOURCE") != "schedule" or os.environ.get("CI_COMMIT_REF_PROTECTED") != "true":
    raise SystemExit("Protected legacy renewal schedule required")
token = os.environ.get("VAULT_TOKEN")
if not token:
    raise SystemExit("Existing legacy renewal input is absent")
result = request("vault.int.downops.win", "/v1/auth/token/renew-self", "POST", {}, {"X-Vault-Token": token})
if not result.get("auth", {}).get("renewable"):
    raise SystemExit("Existing token was not renewable")
print("Existing scoped periodic token renewed; new publication uses OIDC only")
