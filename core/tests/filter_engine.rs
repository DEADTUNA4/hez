//! Exercises the real C++ engine (`native/hezfilter`) through `hez_core::ffi`.

use hez_core::ffi::RuleEngine;

#[test]
fn blocks_hosts_and_subdomains_with_exceptions() {
    let list = r#"
||doubleclick.net^
0.0.0.0 ads.example.com
@@||ok.doubleclick.net^
"#;
    let engine = RuleEngine::compile(list);

    assert!(engine.is_blocked("https://doubleclick.net/ad.js"));
    assert!(engine.is_blocked("https://stats.g.doubleclick.net/pixel"));
    assert!(engine.is_blocked("http://ads.example.com/banner.png"));

    assert!(!engine.is_blocked("https://ok.doubleclick.net/x"));
    assert!(!engine.is_blocked("https://example.com/"));
    assert!(!engine.is_blocked("https://notdoubleclick.net/"));
    assert_eq!(engine.host_count(), 2);
}

#[test]
fn skips_rules_that_would_over_block() {
    let list = r#"
||cdn.site.com/ads.js
|https://cdn.site.com/ads.js|
||tracker.io^$third-party
||pixel.net^$script,domain=example.com
##.banner
/ads[0-9]+/
@@||good.com^
||good.com^
||blocked.io^$document
|https://whole.net/
|https://path.net/ads/
"#;
    let engine = RuleEngine::compile(list);

    // Path rules and narrow options must not turn into whole-host blocks.
    assert!(!engine.is_blocked("https://cdn.site.com/app.js"));
    assert!(!engine.is_blocked("https://tracker.io/pixel"));
    assert!(!engine.is_blocked("https://pixel.net/x"));
    assert!(!engine.is_blocked("https://path.net/ads/"));
    assert!(!engine.is_blocked("https://good.com/"));

    // Host-level rules (with or without a broad option) do block.
    assert!(engine.is_blocked("https://blocked.io/"));
    assert!(engine.is_blocked("https://whole.net/x"));
    assert!(engine.is_blocked("https://sub.whole.net/x"));
}

#[test]
fn webkit_rules_output_is_valid_json_with_escaped_hosts() {
    let engine = RuleEngine::compile("||ads.example.com^\n||tracker.io^\n@@||tracker.io^\n");
    let json = engine.webkit_rules_json();
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON rule list");
    let rules = parsed.as_array().expect("array");
    assert_eq!(rules.len(), 1, "excepted host must be left out");
    let filter = rules[0]["trigger"]["url-filter"].as_str().unwrap();
    // JSON decoding yields the regex text, which must contain an escaped dot.
    assert!(filter.contains(r"ads\.example\.com"), "got {filter}");
    assert_eq!(rules[0]["action"]["type"], "block");
}

#[test]
fn hosts_json_lists_blocked_hosts() {
    let engine = RuleEngine::compile("||ads.example.com^\n||tracker.io^\n@@||tracker.io^\n");
    let parsed: serde_json::Value =
        serde_json::from_str(&engine.hosts_json()).expect("valid JSON");
    assert_eq!(parsed, serde_json::json!(["ads.example.com"]));
}

#[test]
fn bundled_list_is_loaded() {
    let bundled = include_str!("../../apps/bundled-filters.txt");
    let engine = RuleEngine::compile(bundled);
    assert!(engine.host_count() >= 40);
    assert!(engine.is_blocked("https://www.google-analytics.com/collect"));
    assert!(engine.is_blocked("https://securepubads.g.doubleclick.net/tag/js/gpt.js"));
    assert!(!engine.is_blocked("https://github.com/"));
}
