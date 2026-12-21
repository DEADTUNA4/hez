use crate::model::AppEntry;

/// Extract a lowercase hostname from an absolute URL without pulling in a URL
/// parser dependency.
pub fn host_of(url: &str) -> Option<String> {
    let rest = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    // Drop `user:pass@`, then the port. Bracketed IPv6 is kept whole.
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    let host = if let Some(close) = hostport.rfind(']') {
        &hostport[..=close]
    } else {
        match hostport.find(':') {
            Some(colon) => &hostport[..colon],
            None => hostport,
        }
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        None
    } else {
        Some(host)
    }
}

fn host_matches(host: &str, allowed: &str) -> bool {
    host == allowed || host.ends_with(&format!(".{allowed}"))
}

/// Should a webview for `app` be allowed to navigate to `url`?
///
/// With `lock_domain` on, the allowed hosts are the primary URL's host, the
/// fallback URL's host, and every entry in `extra_hosts` (subdomains included).
pub fn is_allowed(app: &AppEntry, url: &str) -> bool {
    if url.starts_with("about:") || url.starts_with("data:") || url.starts_with("blob:") {
        return true;
    }
    if !app.lock_domain {
        return true;
    }
    let Some(host) = host_of(url) else {
        return false;
    };
    for candidate in std::iter::once(&app.url).chain(app.fallback_url.iter()) {
        if let Some(own) = host_of(candidate) {
            if host_matches(&host, &own) {
                return true;
            }
        }
    }
    app.extra_hosts
        .iter()
        .any(|allowed| host_matches(&host, &allowed.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(url: &str, fallback: Option<&str>, lock: bool) -> AppEntry {
        AppEntry {
            id: "x".into(),
            name: "X".into(),
            url: url.into(),
            kind: None,
            native_exe: None,
            fallback_url: fallback.map(str::to_string),
            icon: String::new(),
            icon_url: None,
            accent: String::new(),
            lock_domain: lock,
            extra_hosts: vec!["accounts.example.net".into()],
        }
    }

    #[test]
    fn host_extraction() {
        assert_eq!(host_of("https://www.Example.com/a/b?c=1").as_deref(), Some("www.example.com"));
        assert_eq!(host_of("http://user:pw@host.tld:8080/").as_deref(), Some("host.tld"));
        assert_eq!(host_of("about:blank"), Some("about".to_string()));
    }

    #[test]
    fn locked_domains() {
        let mut entry = app("https://example.com", None, true);
        assert!(is_allowed(&entry, "https://example.com/foo"));
        assert!(is_allowed(&entry, "https://sub.example.com/foo"));
        assert!(is_allowed(&entry, "https://accounts.example.net/login"));
        assert!(!is_allowed(&entry, "https://evil.com/"));
        entry.lock_domain = false;
        assert!(is_allowed(&entry, "https://evil.com/"));
    }

    #[test]
    fn locked_domains_allow_fallback_host() {
        let entry = app("https://nflixtv.eu", Some("https://nflixtv.org"), true);
        assert!(is_allowed(&entry, "https://nflixtv.eu/browse"));
        assert!(is_allowed(&entry, "https://nflixtv.org/browse"));
        assert!(is_allowed(&entry, "https://www.nflixtv.org/"));
        assert!(!is_allowed(&entry, "https://nflixtv.evil.com/"));
        assert!(!is_allowed(&entry, "https://notnflixtv.org/"));
    }
}
