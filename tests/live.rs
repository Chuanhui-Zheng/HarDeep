use hardeep::host::*;
use hardeep::provider::*;
use serde_json::json;

#[test]
fn update_version_comparison() {
    assert!(hardeep::update::is_newer("0.9.2", "0.9.1"));
    assert!(hardeep::update::is_newer("v1.0.0", "0.9.1"));
    assert!(!hardeep::update::is_newer("0.9.1", "0.9.1"));
    assert!(!hardeep::update::is_newer("0.8.9", "0.9.1"));
    assert!(hardeep::update::is_newer("0.10.0", "0.9.1"));
}

/// Opt-in live provider smoke. Without HARDEEP_LIVE_TEST=1 it returns without
/// touching the network so the regular test suite stays offline.
#[tokio::test]
async fn live_provider_models_and_minimal_completion() {
    if std::env::var("HARDEEP_LIVE_TEST").as_deref() != Ok("1") { return; }
    let host = Host::create(HostOptions::default()).await.unwrap();
    assert!(host.selection().is_some(), "configure a provider/model before enabling the live test");
    let sel = host.selection().unwrap();
    let client = host.make_client(&sel, Some("ses_live_smoke"));
    let models = client.list_models().await.expect("provider returned a model list");
    assert!(!models.is_empty());
    let body = build_chat_body(&sel.model, &[Message::user("Reply with the single word OK.")], None, Some(16), None, "", false, false, false);
    let result = client.complete(&body).await.expect("minimal completion");
    assert!(!result.message.text().is_empty());
    assert!(result.usage.is_some());
    let _ = json!({"models": models.len()});
    host.shutdown().await;
}
