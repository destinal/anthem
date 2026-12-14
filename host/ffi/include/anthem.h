/* C interface to anthem-core (host/ffi). Every char* returned is JSON, {"ok":true,...} or
 * {"ok":false,"error":"..."}, and is given back to anthem_string_free. The calls block: run them on
 * a worker thread. host/ffi/src/lib.rs says what each returns. */
#ifndef ANTHEM_H
#define ANTHEM_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void anthem_string_free(char *s);

char *anthem_about_json(void);
char *anthem_machines_json(void);
char *anthem_status_json(const char *id);
char *anthem_settings_json(const char *id); /* id NULL or "": the catalogue alone */
char *anthem_set_settings_json(const char *id, const char *changes_json);

typedef void (*anthem_line_cb)(const char *line, void *user);
char *anthem_create_json(const char *options_json, anthem_line_cb line, void *user);

char *anthem_start_json(const char *id);
char *anthem_stop_json(const char *id);
char *anthem_pause_json(const char *id, int on);
char *anthem_delete_json(const char *id);
void anthem_keep_running(void);
void anthem_tie_starts(int on);

char *anthem_log_json(const char *id, const char *which, uint64_t bytes);
char *anthem_qmp_json(const char *id, const char *command, const char *args_json);

typedef struct anthem_screen anthem_screen;
anthem_screen *anthem_screen_open(const char *id, int display);
void anthem_screen_close(anthem_screen *s);
uint64_t anthem_screen_generation(const anthem_screen *s);
int anthem_screen_connected(const anthem_screen *s);
void anthem_screen_size(const anthem_screen *s, int *width, int *height);
int anthem_screen_copy(const anthem_screen *s, uint8_t *to, uint64_t cap);
void anthem_screen_pointer(const anthem_screen *s, int x, int y, int buttons);
void anthem_screen_wheel(const anthem_screen *s, int x, int y, int steps);
int anthem_screen_key(const anthem_screen *s, int evdev, int keysym, int down);

#ifdef __cplusplus
}
#endif

#endif
