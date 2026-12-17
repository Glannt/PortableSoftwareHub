use super::*;
use crate::error::PortalError;
use std::sync::Mutex;

/// Ghi lại các lần gọi admin, trả lời theo hàng đợi.
/// method, path, vé, body.
type Call = (String, String, String, Option<Value>);

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Call>>,
    replies: Mutex<Vec<(u16, Value)>>,
}
impl Fake {
    fn reply(status: u16, body: Value) -> Self {
        let f = Self::default();
        f.replies.lock().unwrap().push((status, body));
        f
    }
}
impl PortalHttp for Fake {
    async fn post_json(&self, _: &str, _: Value) -> Result<(u16, Value), PortalError> {
        unreachable!()
    }
    async fn get_worker(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        unreachable!()
    }
    async fn get_bytes(&self, _: &str, _: usize) -> Result<Vec<u8>, PortalError> {
        unreachable!()
    }
    async fn admin_json(
        &self,
        method: &str,
        path: &str,
        ticket: &str,
        body: Option<Value>,
    ) -> Result<(u16, Value), PortalError> {
        self.calls
            .lock()
            .unwrap()
            .push((method.into(), path.into(), ticket.into(), body));
        Ok(self.replies.lock().unwrap().remove(0))
    }
}

async fn pool_with_session() -> (SqlitePool, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let pool = crate::infrastructure::database::init_pool(&dir.path().join("t.db"))
        .await
        .unwrap();
    sqlx::query("INSERT INTO portal_session (id, ticket, account_id, received_at) VALUES (1, 'TK', 'boss', 'x')")
        .execute(&pool)
        .await
        .unwrap();
    (pool, dir)
}

#[tokio::test]
async fn create_without_password_returns_activation_key_and_sends_ticket() {
    let (pool, _d) = pool_with_session().await;
    let http = Fake::reply(
        201,
        json!({ "account": {}, "activation": { "key": "ABCD-EFGH-JKMN-PQRS", "expiresAt": "2026-12-23T00:00:00Z" } }),
    );
    let a = create_account(
        &pool,
        &http,
        "ann",
        "Ann",
        None,
        &["acc-soft:ledger.read".into()],
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(a.key, "ABCD-EFGH-JKMN-PQRS");
    let (method, path, ticket, body) = http.calls.lock().unwrap()[0].clone();
    assert_eq!(
        (method.as_str(), path.as_str(), ticket.as_str()),
        ("POST", "/v1/admin/accounts", "TK")
    );
    assert!(body.unwrap().get("password").is_none());
    let meta: Vec<String> = sqlx::query_scalar("SELECT metadata_json FROM audit_events")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(
        meta.iter().all(|m| !m.contains("ABCD")),
        "key never audited"
    );
}

#[tokio::test]
async fn worker_errors_map_to_codes() {
    let (pool, _d) = pool_with_session().await;
    for (status, code, expected) in [
        (403, "FORBIDDEN", "PORTAL_FORBIDDEN"),
        (403, "ACCOUNT_BLOCKED", "PORTAL_ACCOUNT_BLOCKED"),
        (401, "LOGIN_FAILED", "PORTAL_SIGNED_OUT"),
        (400, "BAD_REQUEST", "PORTAL_BAD_REQUEST"),
        (404, "NOT_FOUND", "PORTAL_SERVER_OUTDATED"),
        (500, "INTERNAL", "PORTAL_NETWORK_UNAVAILABLE"),
    ] {
        let http = Fake::reply(status, json!({ "code": code }));
        let err = list_accounts(&pool, &http).await.unwrap_err();
        assert_eq!(err.code(), expected);
    }
}

#[tokio::test]
async fn ids_with_path_characters_are_refused_before_sending() {
    let (pool, _d) = pool_with_session().await;
    let http = Fake::default();
    for bad in ["a/b", "a?x", "", "../x"] {
        let err = new_activation_key(&pool, &http, bad).await.unwrap_err();
        assert_eq!(err.code(), "PORTAL_BAD_REQUEST");
    }
    assert!(http.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn product_list_keeps_scope_flag_and_patch_omits_id() {
    let (pool, _d) = pool_with_session().await;
    let product = json!({
        "id": "acc-soft", "appDataId": "com.x.y", "displayName": "Sổ Cái",
        "manifestUrl": "https://example.test/m.json", "releaseKey": URL_SAFE_NO_PAD.encode([3u8; 32]),
        "permissions": [], "roleTemplates": {}
    });
    let mut listed = product.clone();
    listed["inWorkerScope"] = json!(false);
    let http = Fake::reply(200, json!({ "products": [listed] }));
    let items = list_products(&pool, &http).await.unwrap();
    assert!(!items[0].in_worker_scope);

    let http = Fake::reply(200, json!({ "product": product }));
    save_product(&pool, &http, &items[0].product, false, false)
        .await
        .unwrap();
    let calls = http.calls.lock().unwrap();
    assert_eq!(calls[0].1, "/v1/admin/products/acc-soft");
    let sent = calls[0].3.as_ref().unwrap();
    assert!(sent.get("id").is_none() && sent.get("releaseKey").is_none());
}

#[test]
fn release_key_file_holds_seed_matching_public_key() {
    let dir = tempfile::tempdir().unwrap();
    let (public, path) = generate_release_key(dir.path(), "acc-soft").unwrap();
    let seed: [u8; 32] = URL_SAFE_NO_PAD
        .decode(std::fs::read_to_string(&path).unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(
        SigningKey::from_bytes(&seed).verifying_key().to_bytes(),
        public
    );
    assert!(generate_release_key(dir.path(), "a/b").is_err());
}

#[test]
fn product_text_fields_round_trip() {
    let perms = parse_permissions("ledger.read = Đọc sổ\n\n ledger.write=Ghi sổ ").unwrap();
    assert_eq!(perms.len(), 2);
    assert_eq!(
        (perms[1].code.as_str(), perms[1].label.as_str()),
        ("ledger.write", "Ghi sổ")
    );
    let roles = parse_roles("Kế toán: ledger.read, ledger.write\nXem: ledger.read").unwrap();
    assert_eq!(roles["Kế toán"], vec!["ledger.read", "ledger.write"]);
    assert!(parse_permissions("no-equals").is_err());
    assert!(parse_roles("no colon").is_err());
    let p = Product {
        id: "acc-soft".parse().unwrap(),
        app_data_id: "x".into(),
        display_name: "X".into(),
        manifest_url: "https://x".into(),
        release_key: [0; 32],
        permissions: perms,
        role_templates: roles,
    };
    assert_eq!(
        parse_permissions(&permissions_text(&p)).unwrap(),
        p.permissions
    );
    assert_eq!(parse_roles(&roles_text(&p)).unwrap(), p.role_templates);
}
