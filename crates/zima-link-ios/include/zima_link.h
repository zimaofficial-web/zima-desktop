// Zima Link for iOS (crates/zima-link-ios). Strings are UTF-8; every returned string is freed with zl_free.
#ifndef ZIMA_LINK_H
#define ZIMA_LINK_H
#include <stdint.h>

char *zl_start(const char *data_dir, const char *name, const char *inbox);
char *zl_overview(void);
char *zl_show_code(void);
char *zl_hide_code(void);
char *zl_pair(const char *target, const char *code);
char *zl_remove(const char *id);
char *zl_send_text(const char *id, const char *text);
char *zl_send_files(const char *id, const char *paths_json);
char *zl_set_status(const char *status_json);
void zl_nearby_found(const char *id, const char *name, const char *kind, const char *addresses_json);
void zl_nearby_lost(const char *id);
char *zl_next_event(uint32_t timeout_ms);
void zl_free(char *s);

#endif
