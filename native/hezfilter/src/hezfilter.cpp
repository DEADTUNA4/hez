#include "hezfilter.h"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <cstring>
#include <string>
#include <unordered_set>
#include <vector>

namespace {

std::string to_lower(std::string s) {
  for (char& c : s) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
  return s;
}

std::string trim(const std::string& s) {
  size_t b = 0, e = s.size();
  while (b < e && (s[b] == ' ' || s[b] == '\t' || s[b] == '\r')) ++b;
  while (e > b && (s[e - 1] == ' ' || s[e - 1] == '\t' || s[e - 1] == '\r')) --e;
  return s.substr(b, e - b);
}

bool valid_host_char(char c) {
  return std::isalnum(static_cast<unsigned char>(c)) || c == '.' || c == '-' || c == '_';
}

bool looks_like_host(const std::string& h) {
  if (h.empty() || h.size() > 253) return false;
  if (h.front() == '.' || h.back() == '.') return false;
  if (h.front() == '-' || h.back() == '-') return false;
  if (h.find('.') == std::string::npos) return false;
  for (char c : h)
    if (!valid_host_char(c)) return false;
  return true;
}

/* Hosts-file style lines: "0.0.0.0 ads.example.com" / "127.0.0.1 foo.bar" */
bool parse_hosts_line(const std::string& line, std::string& out) {
  size_t sp = line.find_first_of(" \t");
  if (sp == std::string::npos) return false;
  std::string first = line.substr(0, sp);
  if (first != "0.0.0.0" && first != "127.0.0.1" && first != "::1") return false;
  std::string rest = trim(line.substr(sp));
  size_t sp2 = rest.find_first_of(" \t");
  if (sp2 != std::string::npos) rest = rest.substr(0, sp2);
  rest = to_lower(rest);
  if (!looks_like_host(rest)) return false;
  out = rest;
  return true;
}

/* Options we are willing to ignore while still blocking the whole host.
 * Anything else (script, third-party, domain=...) makes the rule too narrow:
 * treating it as a host block would over-block and break sites. */
bool options_are_broad(const std::string& opts) {
  if (opts.empty()) return true;
  static const char* allowed[] = {"document", "popup", "all", "elemhide"};
  size_t start = 0;
  while (start <= opts.size()) {
    size_t comma = opts.find(',', start);
    std::string tok = trim(opts.substr(start, comma == std::string::npos ? std::string::npos : comma - start));
    if (!tok.empty()) {
      bool ok = false;
      for (const char* a : allowed)
        if (tok == a) ok = true;
      if (!ok) return false;
    }
    if (comma == std::string::npos) break;
    start = comma + 1;
  }
  return true;
}

/* Turn one filter line into a hostname, or return false to skip the line. */
bool extract_host(std::string rule, std::string& host) {
  rule = trim(rule);
  if (rule.empty()) return false;

  /* comments / metadata */
  if (rule[0] == '!' || rule[0] == '[' || rule[0] == '#' || rule[0] == '@') return false;
  /* cosmetic filters */
  if (rule.find("##") != std::string::npos || rule.find("#@#") != std::string::npos ||
      rule.find("#?#") != std::string::npos || rule.find("#$#") != std::string::npos)
    return false;
  /* regex filters */
  if (rule.size() > 2 && rule.front() == '/' && rule.back() == '/') return false;

  /* strip $options */
  size_t dollar = rule.rfind('$');
  if (dollar != std::string::npos && dollar > 0) {
    std::string opts = rule.substr(dollar + 1);
    if (opts.find('/') == std::string::npos) {
      if (!options_are_broad(opts)) return false;
      rule = rule.substr(0, dollar);
    }
  }

  if (rule.rfind("||", 0) == 0) {
    std::string rest = rule.substr(2);
    size_t cut = rest.find_first_of("^/|?*");
    // A `/` or `?` right after the host makes this a path rule (e.g.
    // `||cdn.site.com/ads.js`). Blocking the entire host for those would break
    // shared CDNs, so only accept rules that target the host as a whole.
    if (cut != std::string::npos && (rest[cut] == '/' || rest[cut] == '?' || rest[cut] == '*'))
      return false;
    if (cut != std::string::npos) rest = rest.substr(0, cut);
    rest = to_lower(rest);
    if (!looks_like_host(rest)) return false;
    host = rest;
    return true;
  }

  if (rule[0] == '|') {
    std::string rest = rule.substr(1);
    size_t scheme = rest.find("://");
    if (scheme == std::string::npos) return false;
    rest = rest.substr(scheme + 3);
    size_t cut = rest.find_first_of("^/|?*");
    if (cut != std::string::npos) {
      char marker = rest[cut];
      std::string tail = rest.substr(cut);
      // Only `https://host`, `https://host/` and `https://host^` describe a
      // whole host. Anything longer is a path/query rule.
      bool whole_host = marker == '^' || (marker == '/' && tail == "/");
      if (!whole_host) return false;
      rest = rest.substr(0, cut);
    }
    rest = to_lower(rest);
    if (!looks_like_host(rest)) return false;
    host = rest;
    return true;
  }

  /* plain hostname rule ("ads.example.com") */
  if (rule.find_first_of("/*^?=") == std::string::npos) {
    std::string h = to_lower(rule);
    if (!looks_like_host(h)) return false;
    host = h;
    return true;
  }
  return false;
}

/* hostname of an absolute URL, lowercased */
std::string url_host(const std::string& url) {
  size_t scheme = url.find("://");
  size_t begin = (scheme == std::string::npos) ? 0 : scheme + 3;
  size_t end = url.find_first_of("/?#", begin);
  if (end == std::string::npos) end = url.size();
  std::string authority = url.substr(begin, end - begin);
  size_t at = authority.rfind('@');
  if (at != std::string::npos) authority = authority.substr(at + 1);
  size_t close = authority.rfind(']');
  if (close != std::string::npos) {
    authority = authority.substr(0, close + 1);
  } else {
    size_t colon = authority.find(':');
    if (colon != std::string::npos) authority = authority.substr(0, colon);
  }
  return to_lower(authority);
}

bool host_in_set(const std::unordered_set<std::string>& set, const std::string& host) {
  if (host.empty()) return false;
  if (set.count(host)) return true;
  size_t dot = host.find('.');
  while (dot != std::string::npos) {
    if (set.count(host.substr(dot + 1))) return true;
    dot = host.find('.', dot + 1);
  }
  return false;
}

std::string json_escape(const std::string& s) {
  std::string out;
  out.reserve(s.size() + 8);
  for (char c : s) {
    if (c == '"' || c == '\\') out.push_back('\\');
    out.push_back(c);
  }
  return out;
}

std::string regex_escape(const std::string& s) {
  std::string out;
  out.reserve(s.size() + 8);
  for (char c : s) {
    if (c == '.' || c == '-' || c == '+' || c == '*' || c == '?' || c == '(' || c == ')' ||
        c == '[' || c == ']' || c == '{' || c == '}' || c == '^' || c == '$' || c == '|' ||
        c == '\\' || c == '/') {
      // Two backslashes: one survives JSON decoding, the other escapes the
      // character for the regex engine.
      out.push_back('\\');
      out.push_back('\\');
    }
    out.push_back(c);
  }
  return out;
}

char* dup_string(const std::string& s) {
  char* p = static_cast<char*>(std::malloc(s.size() + 1));
  if (!p) return nullptr;
  std::memcpy(p, s.data(), s.size());
  p[s.size()] = '\0';
  return p;
}

}  // namespace

struct HezFilterList {
  std::unordered_set<std::string> block;
  std::unordered_set<std::string> allow;
  std::vector<std::string> ordered;  // stable order for JSON output
};

extern "C" {

HezFilterList* hez_filter_compile(const char* text, size_t len) {
  HezFilterList* list = new HezFilterList();
  if (!text || len == 0) return list;

  std::string body(text, len);
  size_t pos = 0;
  while (pos <= body.size()) {
    size_t nl = body.find('\n', pos);
    std::string line = body.substr(pos, nl == std::string::npos ? std::string::npos : nl - pos);
    if (nl == std::string::npos) pos = body.size() + 1; else pos = nl + 1;

    line = trim(line);
    if (line.empty()) continue;

    bool exception = line.rfind("@@", 0) == 0;
    std::string payload = exception ? line.substr(2) : line;

    std::string host;
    if (!parse_hosts_line(payload, host)) {
      if (!extract_host(payload, host)) continue;
    }

    if (exception) {
      list->allow.insert(host);
    } else if (!list->block.count(host)) {
      list->block.insert(host);
      list->ordered.push_back(host);
    }
  }
  return list;
}

int hez_filter_is_blocked(const HezFilterList* list, const char* url, size_t len) {
  if (!list || !url || len == 0) return 0;
  std::string host = url_host(std::string(url, len));
  if (host.empty()) return 0;
  if (host_in_set(list->allow, host)) return 0;
  return host_in_set(list->block, host) ? 1 : 0;
}

size_t hez_filter_host_count(const HezFilterList* list) {
  return list ? list->block.size() : 0;
}

char* hez_filter_hosts_json(const HezFilterList* list) {
  if (!list) return dup_string("[]");
  std::string out = "[";
  bool first = true;
  for (const std::string& h : list->ordered) {
    if (list->allow.count(h)) continue;
    if (!first) out.push_back(',');
    first = false;
    out.push_back('"');
    out += json_escape(h);
    out.push_back('"');
  }
  out.push_back(']');
  return dup_string(out);
}

char* hez_filter_webkit_rules_json(const HezFilterList* list) {
  if (!list) return dup_string("[]");
  std::string out = "[";
  bool first = true;
  for (const std::string& h : list->ordered) {
    if (list->allow.count(h)) continue;
    if (!first) out.push_back(',');
    first = false;
    out += "{\"trigger\":{\"url-filter\":\"^[a-zA-Z][a-zA-Z0-9+.-]*://([^/]+\\\\.)?";
    out += regex_escape(h);
    out += "([:/]|$)\",\"url-filter-is-case-sensitive\":false},\"action\":{\"type\":\"block\"}}";
  }
  out.push_back(']');
  return dup_string(out);
}

void hez_filter_free(HezFilterList* list) { delete list; }

void hez_filter_string_free(char* s) { std::free(s); }

}  // extern "C"
