//! Checks ID tokens, the signed statements in which a provider says who signed in.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value};

/// How far the provider's clock may differ from this server's, in seconds.
const CLOCK_SKEW: f64 = 60.0;

/// The provider's published signing keys.
#[derive(Deserialize)]
pub(super) struct KeySet {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kty: String,
    kid: Option<String>,
    #[serde(rename = "use")]
    usage: Option<String>,
    alg: Option<String>,
    crv: Option<String>,
    n: Option<String>,
    e: Option<String>,
    x: Option<String>,
    y: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
    crit: Option<Value>,
}

/// What a token must say to count here and now.
pub(super) struct Expected<'a> {
    pub(super) issuer: &'a str,
    pub(super) client_id: &'a str,
    /// Ties the token to one sign-in attempt. A refreshed token has none to check.
    pub(super) nonce: Option<&'a str>,
    /// Unix seconds.
    pub(super) now: i64,
}

/// The token's claims, once its signature and every expectation hold. The message
/// says what failed without quoting the token.
pub(super) fn verify(
    token: &str,
    keys: &KeySet,
    expected: &Expected<'_>,
) -> Result<Map<String, Value>, String> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("the ID token is not a signed JWT".into());
    };
    let signed = &token[..header.len() + 1 + payload.len()];
    let header: Header = decode_json(header).ok_or("the ID token's header is invalid")?;
    if header.crit.is_some() {
        return Err("the ID token needs an extension this server does not know".into());
    }
    // The token names its algorithm, but anyone can write that. Only these two pass, and
    // each only with a public key of its own type, so `none` or an HMAC keyed with the
    // public key gets nowhere.
    if !matches!(header.alg.as_str(), "RS256" | "ES256") {
        return Err(format!(
            "the ID token is signed with {:?}; set the provider to RS256 or ES256",
            header.alg
        ));
    }
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_not_base64| "the ID token's signature is invalid")?;
    let trusted = keys
        .keys
        .iter()
        .filter(|key| key.fits(&header))
        .any(|key| key.signed(&header.alg, signed.as_bytes(), &signature));
    if !trusted {
        return Err("no current key of the provider signed the ID token".into());
    }
    let claims: Map<String, Value> =
        decode_json(payload).ok_or("the ID token's claims are invalid")?;
    check(&claims, expected)?;
    Ok(claims)
}

fn check(claims: &Map<String, Value>, expected: &Expected<'_>) -> Result<(), String> {
    let text = |name| claims.get(name).and_then(Value::as_str);
    if text("iss") != Some(expected.issuer) {
        return Err("the ID token is from another issuer".into());
    }
    let audiences: Vec<&str> = match claims.get("aud") {
        Some(Value::String(one)) => vec![one],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !audiences.contains(&expected.client_id) {
        return Err("the ID token is for another application".into());
    }
    // With several audiences, `azp` names the application that asked for the token.
    let requested_by = claims.get("azp");
    if (audiences.len() > 1 || requested_by.is_some())
        && requested_by.and_then(Value::as_str) != Some(expected.client_id)
    {
        return Err("another application asked for the ID token".into());
    }
    let now = expected.now as f64;
    let time = |name| claims.get(name).and_then(Value::as_f64);
    if time("exp").is_none_or(|at| at + CLOCK_SKEW <= now) {
        return Err("the ID token has expired; check this server's clock".into());
    }
    if time("iat").is_none_or(|at| at - CLOCK_SKEW > now)
        || (claims.contains_key("nbf") && time("nbf").is_none_or(|at| at - CLOCK_SKEW > now))
    {
        return Err("the ID token is not valid yet; check this server's clock".into());
    }
    if expected.nonce.is_some() && text("nonce") != expected.nonce {
        return Err("the ID token belongs to another sign-in".into());
    }
    // OpenID Connect limits subjects to 255 ASCII characters, and so does accounts.subject.
    if !text("sub").is_some_and(|sub| (1..=255).contains(&sub.len())) {
        return Err("the ID token names no user".into());
    }
    Ok(())
}

impl Key {
    /// Whether the token may have been signed with this key, before trying it.
    fn fits(&self, header: &Header) -> bool {
        self.usage.as_deref().is_none_or(|usage| usage == "sig")
            && self.alg.as_ref().is_none_or(|alg| *alg == header.alg)
            && (header.kid.is_none() || self.kid.is_none() || self.kid == header.kid)
    }

    fn signed(&self, alg: &str, message: &[u8], signature: &[u8]) -> bool {
        match (alg, self.kty.as_str()) {
            ("RS256", "RSA") => {
                let (Some(n), Some(e)) = (number(&self.n), number(&self.e)) else {
                    return false;
                };
                signature::RsaPublicKeyComponents { n, e }
                    .verify(&signature::RSA_PKCS1_2048_8192_SHA256, message, signature)
                    .is_ok()
            }
            ("ES256", "EC") if self.crv.as_deref() == Some("P-256") => {
                let (Some(x), Some(y)) = (bytes(&self.x), bytes(&self.y)) else {
                    return false;
                };
                // An uncompressed point: 4, then both coordinates at their full width.
                if x.len() != 32 || y.len() != 32 {
                    return false;
                }
                let point = [&[4], x.as_slice(), y.as_slice()].concat();
                signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, point)
                    .verify(message, signature)
                    .is_ok()
            }
            _ => false,
        }
    }
}

fn bytes(value: &Option<String>) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(value.as_deref()?).ok()
}

/// Some providers pad numbers with leading zeros, which ring rejects.
fn number(value: &Option<String>) -> Option<Vec<u8>> {
    let mut number = bytes(value)?;
    let zeros = number.iter().take_while(|byte| **byte == 0).count();
    number.drain(..zeros);
    Some(number)
}

fn decode_json<T: DeserializeOwned>(part: &str) -> Option<T> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
    };
    use serde_json::json;

    const NOW: i64 = 1_800_000_000;

    struct Signer(EcdsaKeyPair);
    impl Signer {
        fn new() -> Self {
            let random = SystemRandom::new();
            let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
            let document = EcdsaKeyPair::generate_pkcs8(alg, &random).unwrap();
            Self(EcdsaKeyPair::from_pkcs8(alg, document.as_ref(), &random).unwrap())
        }

        fn key(&self) -> Value {
            let point = self.0.public_key().as_ref();
            json!({"kty": "EC", "crv": "P-256", "kid": "one", "use": "sig",
                "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
                "y": URL_SAFE_NO_PAD.encode(&point[33..])})
        }

        fn sign(&self, header: &Value, claims: &Value) -> String {
            let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
            let signed = format!("{}.{}", part(header), part(claims));
            let signature = self
                .0
                .sign(&SystemRandom::new(), signed.as_bytes())
                .unwrap();
            format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
        }
    }

    fn header() -> Value {
        json!({"alg": "ES256", "kid": "one", "typ": "JWT"})
    }

    fn claims() -> Value {
        json!({"iss": "https://id.example", "aud": "cms", "sub": "anna", "nonce": "n",
            "iat": NOW - 5, "exp": NOW + 300})
    }

    fn try_token(token: &str, keys: Vec<Value>) -> Result<Map<String, Value>, String> {
        let keys = serde_json::from_value(json!({"keys": keys})).unwrap();
        let expected = Expected {
            issuer: "https://id.example",
            client_id: "cms",
            nonce: Some("n"),
            now: NOW,
        };
        verify(token, &keys, &expected)
    }

    #[test]
    fn claims_must_name_this_provider_application_attempt_and_moment() {
        let signer = Signer::new();
        let with = |changes: Value| {
            let mut claims = claims();
            for (name, value) in changes.as_object().unwrap() {
                claims[name] = value.clone();
            }
            try_token(&signer.sign(&header(), &claims), vec![signer.key()])
        };
        for good in [
            json!({}),
            json!({"exp": NOW - 59}),
            json!({"iat": NOW + 60, "nbf": NOW + 60}),
            json!({"aud": ["cms"]}),
            json!({"aud": ["cms", "api"], "azp": "cms"}),
        ] {
            assert!(with(good.clone()).is_ok(), "{good}");
        }
        for bad in [
            json!({"iss": "https://id.example/"}),
            json!({"iss": null}),
            json!({"aud": "other"}),
            json!({"aud": []}),
            json!({"aud": ["cms", "api"]}),
            json!({"aud": ["cms", "api"], "azp": "api"}),
            json!({"azp": "api"}),
            json!({"azp": null}),
            json!({"exp": NOW - 60}),
            json!({"exp": null}),
            json!({"exp": "9999999999"}),
            json!({"iat": NOW + 61}),
            json!({"iat": null}),
            json!({"nbf": NOW + 61}),
            json!({"nbf": "soon"}),
            json!({"nonce": "another"}),
            json!({"nonce": null}),
            json!({"sub": ""}),
            json!({"sub": 7}),
            json!({"sub": "x".repeat(256)}),
        ] {
            assert!(with(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_providers_own_signing_key_counts() {
        let signer = Signer::new();
        let token = signer.sign(&header(), &claims());
        let key = |changes: Value| {
            let mut key = signer.key();
            for (name, value) in changes.as_object().unwrap() {
                key[name] = value.clone();
            }
            key
        };
        assert!(try_token(&token, vec![Signer::new().key(), signer.key()]).is_ok());
        assert!(try_token(&token, vec![key(json!({"kid": null}))]).is_ok());
        for keys in [
            vec![],
            vec![Signer::new().key()],
            vec![key(json!({"kid": "two"}))],
            vec![key(json!({"use": "enc"}))],
            vec![key(json!({"alg": "RS256"}))],
            vec![key(json!({"crv": "P-384"}))],
            vec![key(json!({"kty": "RSA"}))],
            vec![key(json!({"x": "AA"}))],
        ] {
            assert!(try_token(&token, keys.clone()).is_err(), "{keys:?}");
        }
    }

    #[test]
    fn changed_or_unsigned_tokens_fail() {
        let signer = Signer::new();
        let token = signer.sign(&header(), &claims());
        let parts: Vec<&str> = token.split('.').collect();
        let part = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let mut admin = claims();
        admin["sub"] = json!("admin");
        let forged = part(admin);
        // The classic confusion: an HMAC whose key is the provider's public key.
        let hmac_header = part(json!({"alg": "HS256", "kid": "one"}));
        let public = signer.0.public_key().as_ref();
        let hmac_key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, public);
        let hmac = ring::hmac::sign(&hmac_key, format!("{hmac_header}.{forged}").as_bytes());
        for bad in [
            format!("{}.{forged}.{}", parts[0], parts[2]),
            format!("{}.{}.", parts[0], parts[1]),
            format!("{}.{}", parts[0], parts[1]),
            format!("{token}.{}", parts[2]),
            format!("{token}="),
            format!("{}.{forged}.", part(json!({"alg": "none"}))),
            format!("{}.{forged}.", part(json!({"alg": "None", "kid": "one"}))),
            format!("{hmac_header}.{forged}.{}", URL_SAFE_NO_PAD.encode(hmac)),
            signer.sign(&json!({"alg": "RS256", "kid": "one"}), &claims()),
            signer.sign(&json!({"alg": "ES256", "crit": ["exp"]}), &claims()),
            String::new(),
        ] {
            assert!(try_token(&bad, vec![signer.key()]).is_err(), "{bad}");
        }
    }

    /// The RS256 example of RFC 7515, appendix A.2. Its key and signature come from
    /// the standard, not from this code.
    #[test]
    fn rsa_signatures_match_the_standards_example() {
        let key: Key = serde_json::from_value(json!({
            "kty": "RSA",
            "n": "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ",
            "e": "AQAB",
        }))
        .unwrap();
        let signed = "eyJhbGciOiJSUzI1NiJ9.eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ";
        let signature = URL_SAFE_NO_PAD.decode("cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw").unwrap();
        assert!(key.signed("RS256", signed.as_bytes(), &signature));
        assert!(!key.signed("RS256", &signed.as_bytes()[1..], &signature));
        assert!(!key.signed("ES256", signed.as_bytes(), &signature));
    }
}
