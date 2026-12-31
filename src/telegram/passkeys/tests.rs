use super::*;
use serde_json::json;

fn request() -> serde_json::Value {
    json!({"publicKey":{
        "rpId":"telegram.org","challenge":URL_SAFE.encode([0xF7;32]),
        "userVerification":"required","timeout":42_000,"allowCredentials":[{"type":"public-key","id":"AwQ"}]
    }})
}
fn sign_in() -> Challenge {
    Challenge::login(&request().to_string()).unwrap()
}

fn assertion(user: &str) -> Assertion {
    Assertion {
        id: vec![3, 4],
        signature: vec![7, 8],
        authenticator_data: vec![6],
        user_handle: user.as_bytes().to_vec(),
    }
}

#[test]
fn only_service_options_and_allowed_credentials() {
    for bad in [
        json!({"rpId":"telegram.org.example"}),
        json!({"rpId":"https://telegram.org"}),
        json!({"challenge":""}),
        json!({"challenge":"--!"}),
        json!({"timeout":0}),
        json!({"allowCredentials":[{"type":"public-key","id":"?!"}]}),
        json!({"userVerification":"off"}),
    ] {
        let mut v = request();
        for (k, x) in bad.as_object().unwrap() {
            v["publicKey"][k] = x.clone();
        }
        assert!(Challenge::login(&v.to_string()).is_none());
    }
    let c = sign_in();
    assert!(matches!(c.verification, Verification::Required));
    assert_eq!(c.timeout, 42_000);
    assert_eq!(c.credentials, [vec![3, 4]]);
    let mut other = assertion("3:89");
    other.id.push(100);
    assert!(finish_request(c, other, 2, 100).is_err());
}
#[test]
fn routes_by_handle_retaining_initial_session_and_signed_bytes() {
    for bad in [
        "", "1", "0:9", "1:", "3:12:3", "x:20", "12345:1", "1:0", "2:-8",
    ] {
        assert!(finish_request(sign_in(), assertion(bad), 2, 101).is_err());
    }
    let challenge = sign_in();
    let original = challenge.client_data.clone();
    let (dc, finish) = finish_request(challenge, assertion("4:999"), 2, -22).unwrap();
    assert_eq!(
        (dc, finish.from_dc_id, finish.from_auth_key_id),
        (4, Some(2), Some(-22))
    );
    let e::InputPasskeyCredential::PublicKey(key) = finish.credential;
    assert_eq!(key.id, "AwQ");
    assert_eq!(key.raw_id, key.id);
    let e::InputPasskeyResponse::Login(response) = key.response else {
        panic!()
    };
    assert_eq!(response.signature, [7, 8]);
    assert_eq!(response.authenticator_data, [6]);
    assert_eq!(response.user_handle, "4:999");
    let e::DataJson::Json(data) = response.client_data;
    assert_eq!(data.data, original);
    let json = serde_json::from_str::<serde_json::Value>(&original).unwrap();
    assert_eq!(json["type"], "webauthn.get");
    assert_eq!(json["challenge"], URL_SAFE_NO_PAD.encode([0xF7; 32]));
}
#[test]
fn pending_challenge_bound_to_dc_and_timeout() {
    let issued = Instant::now();
    let pending = Pending {
        dc: 1,
        issued,
        challenge: sign_in(),
    };
    assert!(pending.valid(1, issued + Duration::from_secs(41)));
    assert!(!pending.valid(2, issued));
    assert!(!pending.valid(1, issued + Duration::from_secs(42)));
}
#[test]
fn registration_keeps_server_parameters_and_attestation() {
    let mut v = json!({"publicKey":{
        "rp":{"id":"telegram.org","name":"Telegram"},
        "challenge":URL_SAFE_NO_PAD.encode([0x45;32]),
        "user":{"id":STANDARD.encode("2:1"),"name":"test","displayName":"Test"},
        "pubKeyCredParams":[{"type":"public-key","alg":-7}],
        "authenticatorSelection":{"residentKey":"required","userVerification":"required"},
        "excludeCredentials":[{"type":"public-key","id":"MTIz"}]
    }});
    let r = Registration::parse(&v.to_string()).unwrap();
    assert!(r.resident && matches!(r.challenge.verification, Verification::Required));
    assert_eq!(r.user_id, b"2:1");
    assert_eq!(r.algorithms, [-7]);
    assert!(
        register_request(
            r.challenge.clone(),
            Attestation {
                id: b"123".to_vec(),
                data: vec![1]
            }
        )
        .is_err()
    );
    let reply = register_request(
        r.challenge,
        Attestation {
            id: vec![1],
            data: vec![2, 3],
        },
    )
    .unwrap();
    let e::InputPasskeyCredential::PublicKey(cred) = reply.credential;
    assert_eq!(cred.id, cred.raw_id);
    let e::InputPasskeyResponse::Register(response) = cred.response else {
        panic!()
    };
    assert_eq!(response.attestation_data, [2, 3]);
    let e::DataJson::Json(data) = response.client_data;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&data.data).unwrap()["type"],
        "webauthn.create"
    );
    v["publicKey"]["user"]["name"] = json!("test\0truncated");
    assert!(Registration::parse(&v.to_string()).is_none());
}
