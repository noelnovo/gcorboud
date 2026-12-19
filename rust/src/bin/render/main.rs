//! Rebuild non-secret resources only. Image pins belong to delivery, not templates.
use serde_json::{Value, json};
use std::{env, fs, path::Path};
fn load(path: &str) -> Value {
    serde_json::from_slice(&fs::read(path).expect("read manifest")).expect("invalid manifest")
}
fn template(text: &str, target: &str) -> Value {
    serde_json::from_str(&text.replace("@env@", target)).unwrap()
}
fn render(cfg: &Value, target: &str) -> (Value, Value) {
    let mut resources = template(include_str!("resources.json"), target);
    let mut deployment = template(include_str!("pod.json"), target);
    let pod = &mut deployment["spec"]["template"]["spec"];
    let publisher = &mut pod["containers"][1];
    for item in publisher["env"].as_array_mut().unwrap() {
        let value = match item["name"].as_str().unwrap() {
            "OIDC_PUBLISHER_CLIENT" => &cfg["publishers"][target]["client_id"],
            "OIDC_PUBLISHER_SUB" => &cfg["publishers"][target]["subject"],
            "PUBLIC_BASE_URL" => &cfg[format!("{target}_url")],
            _ => continue,
        };
        assert!(value.as_str().is_some_and(|s| !s.is_empty()));
        item["value"] = value.clone();
    }
    if target == "prod" {
        let extra = template(include_str!("production.json"), target);
        publisher["env"]
            .as_array_mut()
            .unwrap()
            .extend_from_slice(extra["env"].as_array().unwrap());
        publisher["volumeMounts"]
            .as_array_mut()
            .unwrap()
            .push(extra["mount"].clone());
        pod["volumes"]
            .as_array_mut()
            .unwrap()
            .push(extra["volume"].clone());
        pod["containers"][0]["image"] =
            json!("registry.int.downops.win/gcorboud/gcorboud:bootstrap");
        let items = resources["items"].as_array_mut().unwrap();
        items.iter_mut().find(|v| v["kind"] == "Role").unwrap()["rules"][0]["resourceNames"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!("gcorboud-prod-pull"));
        let mut policy = items.pop().unwrap();
        assert_eq!(policy["kind"], "NetworkPolicy");
        for field in ["ingress", "egress"] {
            policy["spec"][field]
                .as_array_mut()
                .unwrap()
                .push(extra[field].clone());
        }
        items.splice(0..0, extra["resources"].as_array().unwrap().iter().cloned());
        items.push(deployment.clone());
        items.push(policy);
    }
    (resources, deployment)
}
fn emit(path: &str, data: &Value, check: bool) {
    if check {
        assert!(load(path) == *data, "render drift: {path}");
    } else {
        fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
        fs::write(path, format!("{data:#}\n")).unwrap();
    }
}
fn main() {
    let check = match env::args().nth(1).as_deref() {
        Some("--check") => true,
        Some("--write") => false,
        _ => panic!("specify --check or --write from repository root"),
    };
    let cfg = load("ci/site.json");
    assert_eq!(cfg["site"], "gcorboud");
    for target in ["dev", "prod"] {
        let (resources, deployment) = render(&cfg, target);
        let path = format!("k8s/{target}/kustomization.yaml");
        let mut k = json!({"apiVersion":"kustomize.config.k8s.io/v1beta1","kind":"Kustomization","resources":["publishing.json"]});
        if target == "dev" {
            k["resources"] = json!([
                "publishing.json",
                "namespace.yaml",
                "deployment.yaml",
                "service.yaml",
                "vault-auth.yaml",
                "harbor-pull.yaml"
            ]);
            emit("k8s/dev/deployment.yaml", &deployment, check);
        }
        if Path::new(&path).exists() {
            let mut existing = load(&path);
            if existing.get("images").is_some() {
                k["images"] = existing["images"].take();
            }
        }
        emit(&format!("k8s/{target}/publishing.json"), &resources, check);
        emit(&path, &k, check);
    }
    emit(
        "argocd/prod-app.yaml",
        &template(include_str!("app.json"), "prod"),
        check,
    );
    emit(
        "argocd/prod-project.yaml",
        &template(include_str!("project.json"), "prod"),
        check,
    );
}
#[test]
fn isolated_environments() {
    let cfg = json!({"dev_url":"dev","prod_url":"prod","publishers":{"dev":{"client_id":"dev","subject":"dev"},"prod":{"client_id":"prod","subject":"prod"}}});
    for target in ["dev", "prod"] {
        let prod = target == "prod";
        let (resources, d) = render(&cfg, target);
        let pod = &d["spec"]["template"]["spec"];
        assert_eq!(pod["containers"][1]["env"][3]["value"], target);
        assert_eq!(
            pod["volumes"][1]["persistentVolumeClaim"]["claimName"],
            "buenos-dias"
        );
        assert_eq!(pod["volumes"][2]["secret"]["secretName"], "publisher-tls");
        assert_eq!(d.to_string().contains("OPENCODE_URL"), prod);
        assert!(!resources.to_string().contains("@env@"));
        assert_eq!(
            resources["items"].as_array().unwrap().len(),
            if prod { 14 } else { 8 }
        );
        let aliases = pod["hostAliases"].as_array().unwrap();
        assert_eq!(aliases.len(), 2);
        for alias in aliases {
            assert_eq!(alias["hostnames"], json!(["keycloak.downops.win"]));
            assert!(matches!(
                alias["ip"].as_str(),
                Some("104.21.48.118" | "172.67.151.14")
            ));
        }
    }
    let app = template(include_str!("app.json"), "prod");
    assert_eq!(app["spec"]["source"]["targetRevision"], "main");
    assert!(app["spec"]["syncPolicy"].get("automated").is_none());
}
