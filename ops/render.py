"""Deterministic non-secret publishing resources; existing DEV auth is retained."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def obj(kind, name, ns, spec=None, api="v1", **extra):
    out = {"apiVersion": api, "kind": kind, "metadata": {"name": name, "namespace": ns}}
    if spec is not None:
        out["spec"] = spec
    out.update(extra)
    return out


def write(path, data):
    p = ROOT / path
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(json.dumps(data, indent=2) + "\n")


def auth(name, ns):
    return [obj("ServiceAccount", name, ns, automountServiceAccountToken=False), obj("VaultAuth", name, ns,
        {"vaultConnectionRef": "vault-secrets-operator/default", "method": "jwt", "mount": "jwt",
         "jwt": {"role": name, "serviceAccount": name, "audiences": ["vault-vso"], "tokenExpirationSeconds": 600}}, "secrets.hashicorp.com/v1beta1")]


def rbac(names, ns):
    name = "publisher-token-request"
    return [obj("Role", name, ns, api="rbac.authorization.k8s.io/v1", rules=[{"apiGroups": [""], "resources": ["serviceaccounts/token"], "resourceNames": names, "verbs": ["create"]}]),
        obj("RoleBinding", name, ns, api="rbac.authorization.k8s.io/v1", roleRef={"apiGroup": "rbac.authorization.k8s.io", "kind": "Role", "name": name},
            subjects=[{"kind": "ServiceAccount", "name": "vault-secrets-operator-controller-manager", "namespace": "vault-secrets-operator"}])]


def pull(site, ns):
    name = ns + "-pull"
    template = '{{- $a := printf "%s:%s" .Secrets.HARBOR_ROBOT_NAME .Secrets.HARBOR_ROBOT_SECRET | b64enc -}}{{ dict "auths" (dict "registry.int.downops.win" (dict "username" .Secrets.HARBOR_ROBOT_NAME "password" .Secrets.HARBOR_ROBOT_SECRET "auth" $a)) | toJson }}'
    return auth(name, ns) + [obj("VaultStaticSecret", "harbor-pull", ns,
        {"vaultAuthRef": name, "mount": "gcorboud", "path": site + ("/delivery/harbor-pull" if site == "siarmonia" else "/harbor-pull"),
         "type": "kv-v2", "refreshAfter": "60s", "hmacSecretData": True,
         "destination": {"name": "harbor-pull", "create": True, "type": "kubernetes.io/dockerconfigjson",
             "transformation": {"excludeRaw": True, "excludes": [".*"], "templates": {".dockerconfigjson": {"text": template}}}}}, "secrets.hashicorp.com/v1beta1")]


def main():
    config = json.loads((ROOT / "ci/site.json").read_text())
    site = config["site"]
    for env in (["dev", "prod"] if site == "gcorboud" else ["prod"]):
        ns = site + "-" + env
        resources = []
        names = []
        if env == "prod":
            namespace = {"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": ns, "labels": {"pod-security.kubernetes.io/enforce": "restricted", "pod-security.kubernetes.io/enforce-version": "latest"}}}
            resources += [namespace] + pull(site, ns)
            names += [ns + "-pull"]
            resources += [obj("Service", site, ns, {"type": "ClusterIP", "selector": {"app": site}, "ports": [{"name": "http", "port": 80, "targetPort": 8080}]})]
        if site == "gcorboud":
            name = ns + "-tls"
            resources += auth(name, ns)
            names += [name]
            resources += [obj("VaultPKISecret", "publisher-tls", ns, {"vaultAuthRef": name, "mount": "gcorboud-pki", "role": "publisher-" + env,
                "commonName": "gcorboud-publisher." + ns + ".svc.cluster.local", "ttl": "168h", "expiryOffset": "24h", "revoke": True,
                "destination": {"name": "publisher-tls", "create": True, "type": "kubernetes.io/tls", "transformation": {"excludeRaw": True, "excludes": [".*"],
                    "templates": {"tls.crt": {"text": "{{ .Secrets.certificate }}"}, "tls.key": {"text": "{{ .Secrets.private_key }}"}}}}}, "secrets.hashicorp.com/v1beta1"),
                obj("Service", "gcorboud-publisher", ns, {"type": "ClusterIP", "selector": {"app": site}, "ports": [{"name": "https", "port": 8443, "targetPort": 8443}]}),
                obj("PersistentVolumeClaim", "buenos-dias", ns, {"accessModes": ["ReadWriteOnce"], "storageClassName": "local-path", "resources": {"requests": {"storage": "256Mi"}}})]
        resources += rbac(names, ns)
        security = {"allowPrivilegeEscalation": False, "readOnlyRootFilesystem": True, "capabilities": {"drop": ["ALL"]}}
        web = {"name": "web", "image": "registry.int.downops.win/gcorboud/" + site + ":bootstrap", "imagePullPolicy": "IfNotPresent",
            "ports": [{"name": "http", "containerPort": 8080}], "securityContext": {**security, "runAsUser": 101, "runAsGroup": 101},
            "readinessProbe": {"httpGet": {"path": "/healthz", "port": "http"}, "periodSeconds": 5},
            "livenessProbe": {"httpGet": {"path": "/healthz", "port": "http"}, "periodSeconds": 20},
            "resources": {"requests": {"cpu": "25m", "memory": "32Mi"}, "limits": {"cpu": "200m", "memory": "128Mi"}},
            "volumeMounts": [{"name": "nginx-tmp", "mountPath": "/tmp"}]}
        containers, volumes = [web], [{"name": "nginx-tmp", "emptyDir": {"sizeLimit": "32Mi"}}]
        if site == "gcorboud":
            containers += [{"name": "publisher", "image": "gcorboud-publisher:bootstrap", "imagePullPolicy": "IfNotPresent", "ports": [{"name": "publisher-https", "containerPort": 8443}],
                "securityContext": {**security, "runAsUser": 10001, "runAsGroup": 10001},
                "env": [{"name": k, "value": v} for k, v in {"OIDC_ISSUER": "https://keycloak.downops.win/realms/downops", "OIDC_AUDIENCE": "gcorboud-posts-api",
                    "OIDC_PUBLISHER_CLIENT": config["publishers"][env]["client_id"], "OIDC_PUBLISHER_SUB": config["publishers"][env]["subject"], "PUBLIC_BASE_URL": config[env + "_url"]}.items()],
                "readinessProbe": {"exec": {"command": ["python3", "-c", "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8081/healthz',timeout=2).read()"]}, "periodSeconds": 10, "timeoutSeconds": 3},
                "livenessProbe": {"tcpSocket": {"port": 8443}, "periodSeconds": 20},
                "resources": {"requests": {"cpu": "10m", "memory": "40Mi"}, "limits": {"cpu": "300m", "memory": "128Mi"}},
                "volumeMounts": [{"name": "posts", "mountPath": "/data"}, {"name": "tls", "mountPath": "/run/publisher-tls", "readOnly": True}]}]
            volumes += [{"name": "posts", "persistentVolumeClaim": {"claimName": "buenos-dias"}}, {"name": "tls", "secret": {"secretName": "publisher-tls", "defaultMode": 288}}]
        deployment = obj("Deployment", site, ns, {"replicas": 1, "strategy": {"type": "Recreate", "rollingUpdate": None}, "selector": {"matchLabels": {"app": site}},
            "template": {"metadata": {"labels": {"app": site}}, "spec": {"automountServiceAccountToken": False,
                "securityContext": {"runAsNonRoot": True, "fsGroup": 10001, "seccompProfile": {"type": "RuntimeDefault"}},
                "imagePullSecrets": [{"name": "harbor-pull"}], "containers": containers, "volumes": volumes}}}, "apps/v1")
        if site == "gcorboud":
            # Cluster DNS intermittently returns the NPM IP for this PUBLIC
            # issuer. Public A records independently verified via HTTPS DNS.
            # Scope transport selection to these pods; retain original Host,
            # issuer, SNI and full public certificate/hostname verification.
            deployment["spec"]["template"]["spec"]["hostAliases"] = [
                {"ip": ip, "hostnames": ["keycloak.downops.win"]} for ip in ["104.21.48.118", "172.67.151.14"]]
        if env == "dev":
            web["image"] = "registry.int.downops.win/gcorboud/gcorboud:dev-0.2.0-e3a54888"
            write("k8s/dev/deployment.yaml", deployment)
        else:
            resources += [deployment]
        ingress = [{"ports": [{"protocol": "TCP", "port": 8080}]}]
        if site == "gcorboud":
            ingress += [{"from": [{"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "whatsapp-bot"}}, "podSelector": {"matchLabels": {"app": "whatsapp-bot"}}}],
                "ports": [{"protocol": "TCP", "port": 8443}]}] if env == "prod" else []
        resources += [obj("NetworkPolicy", "web-and-publisher", ns, {"podSelector": {"matchLabels": {"app": site}}, "policyTypes": ["Ingress", "Egress"], "ingress": ingress,
            "egress": [{"to": [{"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "kube-system"}}}], "ports": [{"protocol": "UDP", "port": 53}, {"protocol": "TCP", "port": 53}]},
                {"to": [{"ipBlock": {"cidr": "0.0.0.0/0", "except": ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16"]}}], "ports": [{"protocol": "TCP", "port": 443}]}]}, "networking.k8s.io/v1")]
        if site == "gcorboud" and env == "prod":
            # Keep the existing production OpenCode route and Vault/VSO projection
            # when replacing the temporary publisher code mount with a release image.
            publisher = containers[1]
            publisher["env"] += [
                {"name": "OPENCODE_URL", "value": "http://10.2.0.9:4096"},
                {"name": "OPENCODE_CLIENT_ID", "value": "prompt-gateway-automation"},
                # Production model verified through the publisher's stateless OpenCode call.
                {"name": "OPENCODE_TITLE_MODEL", "value": "github-copilot/gpt-6.2-sol"},
            ]
            publisher["volumeMounts"].append({"name": "opencode", "mountPath": "/run/secrets/opencode", "readOnly": True})
            volumes.append({"name": "opencode", "secret": {"secretName": "opencode", "defaultMode": 288}})
            resources[-1]["spec"]["egress"].append({"to": [{"ipBlock": {"cidr": "10.2.0.9/32"}}],
                "ports": [{"protocol": "TCP", "port": 4096}]})
        for r in resources:
            if r["kind"] in {"ServiceAccount", "VaultAuth", "VaultStaticSecret", "VaultPKISecret", "Role", "RoleBinding"}:
                r["metadata"]["annotations"] = {"argocd.argoproj.io/sync-wave": "-10"}
        write("k8s/" + env + "/publishing.json", {"apiVersion": "v1", "kind": "List", "items": resources})
        k = {"apiVersion": "kustomize.config.k8s.io/v1beta1", "kind": "Kustomization", "resources": ["publishing.json"]}
        if env == "dev":
            k["resources"] += ["namespace.yaml", "deployment.yaml", "service.yaml", "vault-auth.yaml", "harbor-pull.yaml"]
        existing = ROOT / ("k8s/" + env + "/kustomization.yaml")
        if existing.exists():
            try:
                images = json.loads(existing.read_text()).get("images")
                if images:
                    k["images"] = images
            except json.JSONDecodeError:
                pass  # Original pre-release DEV file was plain YAML, no pins.
        write("k8s/" + env + "/kustomization.yaml", k)
    project = obj("AppProject", site + "-prod", "argocd", {"sourceRepos": ["ssh://git@10.2.0.11:2222/gcorboud/" + site + ".git"],
        "destinations": [{"server": "https://kubernetes.default.svc", "namespace": site + "-prod"}],
        "clusterResourceWhitelist": [{"group": "", "kind": "Namespace"}],
        "namespaceResourceWhitelist": [{"group": group, "kind": kind} for group, kind in [
            ("", "ServiceAccount"), ("", "Service"), ("", "PersistentVolumeClaim"), ("apps", "Deployment"),
            ("rbac.authorization.k8s.io", "Role"), ("rbac.authorization.k8s.io", "RoleBinding"),
            ("networking.k8s.io", "NetworkPolicy"), ("secrets.hashicorp.com", "VaultAuth"),
            ("secrets.hashicorp.com", "VaultStaticSecret"), ("secrets.hashicorp.com", "VaultPKISecret")]]}, "argoproj.io/v1alpha1")
    write("argocd/prod-project.yaml", project)
    prod = obj("Application", site + "-prod", "argocd", {"project": site + "-prod",
        "source": {"repoURL": "ssh://git@10.2.0.11:2222/gcorboud/" + site + ".git", "targetRevision": "main", "path": "k8s/prod"},
        "destination": {"server": "https://kubernetes.default.svc", "namespace": site + "-prod"},
        "syncPolicy": {"syncOptions": ["CreateNamespace=true"]}}, "argoproj.io/v1alpha1")
    write("argocd/prod-app.yaml", prod)


if __name__ == "__main__":
    main()
