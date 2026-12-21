// Hezflix for macOS.
//
// The window host is shared with the other platforms. The one macOS-specific
// piece still to wire up is the native content blocker: WKWebView cannot load
// Chrome extensions, so instead we compile the C++ engine's output into a
// `WKContentRuleList` and add it to the webview's user content controller:
//
//     let json = filters.webkit_rules_json();
//     let controller = WKUserContentController::new();
//     controller.add_content_rule_list_encoded(&json)   // async
//     webview.configuration().user_content_controller().add_content_rule_list(&list)
//
// `FilterService::webkit_rules_json()` already emits exactly the JSON that
// `WKContentRuleList` expects, so this is plumbing, not parsing.

use hez_core::host::{self, Launch};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    host::run(Launch {
        title: "Hezflix",
        width: 1240.0,
        height: 800.0,
        platform: "apple",
        // No Chrome extensions on WKWebView; the built-in engine does the work.
        extensions_dir: None,
    })
}
