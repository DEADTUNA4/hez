/*
 * hezfilter — tiny C ABI filter engine used by Hezflix.
 *
 * It is deliberately dependency-free (no regex, no ICU) so it can be built with
 * nothing but a C++17 compiler. The engine answers one question very fast:
 * "should this URL be blocked?" and can also emit a WebKit content-blocker rule
 * list for macOS / Linux webviews.
 */
#ifndef HEZFILTER_H
#define HEZFILTER_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct HezFilterList HezFilterList;

/* Compile filter-list text (uBO / ABP / hosts-file syntax mixed together).
 * Never returns NULL: on bad input it returns an empty list. */
HezFilterList* hez_filter_compile(const char* text, size_t len);

/* 1 if the URL matches a blocking rule, 0 otherwise. Thread-safe: the list is
 * immutable after compilation. */
int hez_filter_is_blocked(const HezFilterList* list, const char* url, size_t len);

/* Number of distinct hostnames in the blocking set. */
size_t hez_filter_host_count(const HezFilterList* list);

/* All blocked hostnames as a JSON array, e.g. ["a.com","b.net"].
 * Caller owns the string and must release it with hez_filter_string_free. */
char* hez_filter_hosts_json(const HezFilterList* list);

/* WebKit content-blocker rule list (WKContentRuleList on macOS,
 * WebKitUserContentFilter on Linux). Caller frees with hez_filter_string_free. */
char* hez_filter_webkit_rules_json(const HezFilterList* list);

void hez_filter_free(HezFilterList* list);
void hez_filter_string_free(char* s);

#ifdef __cplusplus
}
#endif

#endif /* HEZFILTER_H */
