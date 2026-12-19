use crate::{Result, env_or};
use hyper::StatusCode as S;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::Read,
    sync::Mutex,
    time::{Duration, Instant},
};

pub fn client() -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Gcorboud-Publisher")
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|_| S::SERVICE_UNAVAILABLE)
}
pub fn fetch(request: RequestBuilder, limit: u64) -> Result<Value> {
    let err = S::SERVICE_UNAVAILABLE;
    let response = request.send().map_err(|_| err)?;
    if !response.status().is_success() {
        return Err(err);
    }
    let mut bytes = vec![];
    response
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| err)?;
    if bytes.len() as u64 > limit {
        return Err(err);
    }
    serde_json::from_slice(&bytes).map_err(|_| err)
}
#[derive(Default)]
struct Cache {
    keys: HashMap<String, DecodingKey>,
    fetched: Option<Instant>,
}
pub struct Auth {
    issuer: String,
    audience: String,
    client_id: String,
    subject: String,
    cache: Mutex<Cache>,
}
impl Auth {
    pub fn new() -> Self {
        let required = |key| {
            let s = env_or(key, "");
            assert!(!s.is_empty(), "Missing {key}");
            s
        };
        let issuer = required("OIDC_ISSUER");
        assert!(issuer.starts_with("https://"));
        Self {
            issuer,
            audience: required("OIDC_AUDIENCE"),
            client_id: required("OIDC_PUBLISHER_CLIENT"),
            subject: required("OIDC_PUBLISHER_SUB"),
            cache: Mutex::default(),
        }
    }
    fn key(&self, kid: &str) -> Result<DecodingKey> {
        let err = S::SERVICE_UNAVAILABLE;
        let mut cache = self.cache.lock().map_err(|_| err)?;
        let age = cache.fetched.map(|i| i.elapsed()).unwrap_or(Duration::MAX);
        if age > Duration::from_secs(300)
            || (!cache.keys.contains_key(kid) && age > Duration::from_secs(30))
        {
            let data = fetch(
                client()?
                    .get(format!("{}/protocol/openid-connect/certs", self.issuer))
                    .header("User-Agent", "Mozilla/5.0 Gcorboud-Publisher"),
                262144,
            )?;
            let mut keys = HashMap::new();
            for k in data["keys"].as_array().ok_or(err)? {
                if k["kty"] == "RSA" && k["use"] == "sig" {
                    keys.insert(
                        k["kid"].as_str().ok_or(err)?.to_owned(),
                        DecodingKey::from_rsa_components(
                            k["n"].as_str().ok_or(err)?,
                            k["e"].as_str().ok_or(err)?,
                        )
                        .map_err(|_| err)?,
                    );
                }
            }
            *cache = Cache {
                keys,
                fetched: Some(Instant::now()),
            };
        }
        cache.keys.get(kid).cloned().ok_or(S::UNAUTHORIZED)
    }
    pub fn verify(&self, token: &str) -> Result<()> {
        let bad = S::UNAUTHORIZED;
        if token.len() > 16384 {
            return Err(bad);
        }
        let h = decode_header(token).map_err(|_| bad)?;
        if h.alg != Algorithm::RS256 {
            return Err(bad);
        }
        let key = self.key(&h.kid.ok_or(bad)?)?;
        let mut v = Validation::new(Algorithm::RS256);
        v.leeway = 5;
        v.validate_nbf = true;
        v.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        v.set_issuer(&[&self.issuer]);
        v.set_audience(&[&self.audience]);
        let c = decode::<Value>(token, &key, &v).map_err(|_| bad)?.claims;
        if c["iat"].as_u64().ok_or(bad)? > jsonwebtoken::get_current_timestamp() + 5
            || c["azp"].as_str().is_none()
            || c["iss"] != self.issuer
            || c.get("nbf").is_some_and(|n| !n.is_u64())
        {
            return Err(bad);
        }
        if c["azp"] != self.client_id
            || c["sub"] != self.subject
            || c["gcorboud_permissions"] != json!(["buenosdias:publish"])
        {
            return Err(S::FORBIDDEN);
        }
        Ok(())
    }
}

#[tokio::test]
async fn signed_claims() {
    use jsonwebtoken::{EncodingKey, Header, encode};
    use rsa::{RsaPrivateKey, pkcs1::EncodeRsaPrivateKey, traits::PublicKeyParts};
    let private = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).unwrap();
    let signing = EncodingKey::from_rsa_der(private.to_pkcs1_der().unwrap().as_bytes());
    let key = DecodingKey::from_rsa_raw_components(
        &private.n().to_bytes_be(),
        &private.e().to_bytes_be(),
    );
    let auth = Auth {
        issuer: "https://issuer.invalid".into(),
        audience: "api".into(),
        client_id: "client".into(),
        subject: "sender".into(),
        cache: Mutex::new(Cache {
            keys: HashMap::from([("one".into(), key)]),
            fetched: Some(Instant::now()),
        }),
    };
    let now = jsonwebtoken::get_current_timestamp();
    let claims = json!({"iat":now,"exp":now+120,"iss":auth.issuer,"aud":["api"],"azp":"client","sub":"sender","gcorboud_permissions":["buenosdias:publish"]});
    let mut h = Header::new(Algorithm::RS256);
    h.kid = Some("one".into());
    let check = |c: &Value, h: &Header| auth.verify(&encode(h, c, &signing).unwrap());
    assert_eq!(check(&claims, &h), Ok(()));
    for (field, value, status) in [
        ("iat", json!(now + 60), 401),
        ("exp", json!(now - 60), 401),
        ("aud", json!("other"), 401),
        ("iss", json!("other"), 401),
        ("azp", json!("other"), 403),
        ("sub", json!("other"), 403),
        ("gcorboud_permissions", json!([]), 403),
    ] {
        let mut c = claims.clone();
        c[field] = value;
        assert_eq!(check(&c, &h).unwrap_err().as_u16(), status);
    }
    let mut forged = encode(&h, &claims, &signing).unwrap().into_bytes();
    let i = forged.len() - 10;
    forged[i] ^= 1;
    assert_eq!(
        auth.verify(std::str::from_utf8(&forged).unwrap()),
        Err(S::UNAUTHORIZED)
    );
    let valid = encode(&h, &claims, &signing).unwrap();
    h.kid = Some("unknown".into());
    assert_eq!(check(&claims, &h), Err(S::UNAUTHORIZED));

    crate::tests::private_endpoint(auth, valid).await;
}
