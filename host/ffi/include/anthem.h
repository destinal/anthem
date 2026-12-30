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
char *anthem_new_settings_json(const char *source); /* a disk image, or "installer" */
char *anthem_set_settings_json(const char *id, const char *changes_json);

typedef void (*anthem_line_cb)(const char *line, void *user);
char *anthem_create_json(const char *options_json, anthem_line_cb line, void *user);
char *anthem_disk_json(const char *id, const char *size); /* the virtual disk; size "200G": increased, the machine powered off; NULL or "": only asked */

char *anthem_start_json(const char *id);
char *anthem_stop_json(const char *id);
char *anthem_pause_json(const char *id, int on);
/* the guest's whole state saved to the machine's folder, its QEMU ended (no processor, no memory taken); a start
   resumes it. State "suspended". discard: its saved state thrown away, it is off. */
char *anthem_suspend_json(const char *id);
char *anthem_discard_json(const char *id);
char *anthem_delete_json(const char *id);
void anthem_keep_running(void);
void anthem_tie_starts(int on);

char *anthem_log_json(const char *id, const char *which, uint64_t bytes);
char *anthem_qmp_json(const char *id, const char *command, const char *args_json);

/* this computer, the engine, set-up (a job of its own, followed by its events) */
char *anthem_doctor_json(void);
char *anthem_resources_json(const char *wanted_json); /* vCPUs, RAM and virtual disk size of a new machine here: min, max, default, warn_above; "warnings" for wanted {"cpus", "memory", "disk_size"}; NULL or "": for the defaults */
char *anthem_versions_json(void);
char *anthem_setup_plan_json(void);
char *anthem_setup_channel_json(const char *channel); /* the release channel: "stable" or "experimental" chooses, NULL or "" asks: {"chosen", "channels":[{"id","name","about","warning","release","installed","available","why_not"}]} */
char *anthem_setup_release_json(const char *account_json); /* starts it, with the account of the new system; NULL or "": only the installer is fetched */
char *anthem_setup_parts_json(const char *choice_json); /* {"build":true,"checkout":"/folder"}: Anathema's own parts built here; NULL or "": only asked. "missing": the programs that lack; {"look":true}: "offered": can what is published be built here */
char *anthem_setup_stop_json(void);
char *anthem_setup_events_json(uint64_t from);
char *anthem_setup_answer_json(const char *sha256, int agree);

/* A laptop (laptop=on): its battery, power adapter, lid, brightness and touchpad.
 *   state: {"ok":true,"laptop":null or {"running":true,"charge":42,"battery":"in|out","ac":"on|off","lid":"open|closed",
 *           "brightness":70,"display_off":false,"auto":"off","speed":1,"touchpad":"mouse|precision",
 *           "told":{"status":"charging|discharging|full|idle|absent","minutes":145 (-1: not known),"cycles":120,
 *                   "design_capacity":57000,"full_capacity":52000,"rate":9000,"low":10,"critical":4}}}
 *           (a part the machine does not have is left out; "starting":true alone: its QEMU was not asked yet). Read
 *           from a file the machine's run keeps: cheap enough for a window to ask ten times a second.
 *   set: any of charge ac battery lid brightness auto speed, and "press" ("sleep", "power", "brightness-up",
 *           "brightness-down"); answers the state after it. On a machine that is off: what it starts with.
 *   touch: the fingers on the touchpad at one moment, [{"slot":0,"what":"begin|move|end","x":0..1,"y":0..1}] */
char *anthem_identity_json(const char *id);
char *anthem_identity_random_json(void);
char *anthem_identity_set_json(const char *id, const char *values_json); /* NULL or "": taken out */
char *anthem_laptop_json(const char *id);
char *anthem_laptop_set_json(const char *id, const char *changes_json);
char *anthem_laptop_touch_json(const char *id, const char *fingers_json);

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
/* The D-Bus display (screen=native): the picture is a dma-buf the window imports (EGL) and draws. */
typedef struct anthem_dmabuf {
    int fd;              /* a new descriptor for the caller, who closes it */
    uint32_t width, height, x, y;    /* the picture: this rectangle of the buffer */
    uint32_t offset, stride, backing_width, backing_height;   /* the buffer in the dma-buf */
    uint32_t fourcc;
    uint64_t modifier;
    int y0_top;          /* 0: upside down (GL's row order) */
    uint64_t serial;     /* goes up with every new buffer */
} anthem_dmabuf;
int anthem_screen_native(const anthem_screen *s);
int anthem_screen_dmabuf(const anthem_screen *s, uint64_t have, anthem_dmabuf *out);
void anthem_screen_notify(const anthem_screen *s, void (*notify)(void *), void *context);
int anthem_screen_rate(const anthem_screen *s);
/* Pass the generation sampled before reading the frame, once GL has finished drawing it. */
void anthem_screen_drawn(const anthem_screen *s, uint64_t generation);
/* The guest's own pointer picture (D-Bus display, hardware cursor): its serial, 0 when there is none; the picture
   (width * height * 4 bytes, blue green red alpha) is copied into `to` when cap is enough (to may be NULL). */
uint64_t anthem_screen_cursor(const anthem_screen *s, int *width, int *height, int *hot_x, int *hot_y, int *visible,
                              uint8_t *to, uint64_t cap);

/* ---- terminals, adb, files ---- */

/* The terminals a machine has: "console" (the kernel's serial console) always, "adb" (a root shell in the
 * guest through its adb daemon) where the machine has adb.
 * {"ok":true,"terminals":[{"id":"console","name":"Console"},{"id":"adb","name":"adb"}]} */
char *anthem_terminals_json(const char *id);

/* One terminal, until closed. "console" shows the port's log as QEMU writes it and takes the port itself
 * only when asked: anthem_term_attach asks once (the
 * emulator serves one client a port: `anthem console` and scripts can have it otherwise);
 * a refusal, a machine that is off, a connection that ends or anthem_term_detach leave it alone
 * again until the next anthem_term_attach. "adb" is connected whenever its connection is.
 * The terminal itself - escape sequences, the grid, the scrollback - is in the library; a
 * window paints the cells and sends keys. */
typedef struct anthem_term anthem_term;
anthem_term *anthem_term_open(const char *id, const char *which);
void anthem_term_close(anthem_term *t);
void anthem_term_attach(const anthem_term *t);
void anthem_term_detach(const anthem_term *t);
/* Goes up with every change of what there is to show (cells, cursor, state, scrolling). */
uint64_t anthem_term_generation(const anthem_term *t);
/* 0: not connected (the log is shown), 1: connected, 2: another program has the port (for
 * "console": had it when last asked), 3: being attached. {"ok":true,"state":2,
 * "holder":"who has it","why":"in state 0, why the last attach failed or ended, if not detached"} */
int anthem_term_state(const anthem_term *t);
char *anthem_term_state_json(const anthem_term *t);

/* A cell: ch a Unicode code point (0 in the second half of a wide character), fg and bg
 * 0xRRGGBB unless the attribute says the terminal's own colour is meant. */
typedef struct anthem_cell { uint32_t ch, fg, bg, attrs; } anthem_cell;
enum { ANTHEM_BOLD = 1, ANTHEM_DIM = 2, ANTHEM_ITALIC = 4, ANTHEM_UNDERLINE = 8, ANTHEM_INVERSE = 16, ANTHEM_WIDE = 32, ANTHEM_WIDE_REST = 64,
       ANTHEM_FG_DEFAULT = 0x100, ANTHEM_BG_DEFAULT = 0x200 };
/* scrollback: lines above the screen; offset: by how many of them the view is scrolled back.
 * alternate: a full-screen program has the screen. */
typedef struct anthem_term_view {
    uint16_t rows, cols, cursor_row, cursor_col;
    uint8_t cursor_visible, alternate, application_cursor, bracketed_paste;
    uint32_t scrollback, offset;
} anthem_term_view;
/* The grid's size is the window's to choose (the far end is a serial line and is not told). */
void anthem_term_resize(const anthem_term *t, int rows, int cols);
/* The view and its rows*cols cells, row after row. Returns 0 (and only the view) if cap is too
 * small; cells may be NULL to ask for the view alone. */
int anthem_term_snapshot(const anthem_term *t, anthem_term_view *view, anthem_cell *cells, uint64_t cap);
void anthem_term_scroll_to(const anthem_term *t, uint32_t offset);
/* The text from (line0, col0) to (line1, col1), both included; lines are counted from the top
 * of the scrollback (the view's first row is line scrollback - offset): {"ok":true,"text":"..."} */
char *anthem_term_text_json(const anthem_term *t, uint32_t line0, uint32_t col0, uint32_t line1, uint32_t col1);
/* To the port; each returns 0 when the terminal is not connected. A key is one of ANTHEM_KEY_...
 * (or 0 and the character ch) with ANTHEM_SHIFT | ANTHEM_ALT | ANTHEM_CTRL held, sent as xterm sends it. */
enum { ANTHEM_KEY_ENTER = 1, ANTHEM_KEY_TAB, ANTHEM_KEY_BACKSPACE, ANTHEM_KEY_ESCAPE, ANTHEM_KEY_UP, ANTHEM_KEY_DOWN, ANTHEM_KEY_RIGHT, ANTHEM_KEY_LEFT,
       ANTHEM_KEY_HOME, ANTHEM_KEY_END, ANTHEM_KEY_PAGE_UP, ANTHEM_KEY_PAGE_DOWN, ANTHEM_KEY_INSERT, ANTHEM_KEY_DELETE, ANTHEM_KEY_BACKTAB,
       ANTHEM_KEY_F0 = 100 /* F1 is ANTHEM_KEY_F0 + 1 ... F12 */ };
enum { ANTHEM_SHIFT = 1, ANTHEM_ALT = 2, ANTHEM_CTRL = 4 };
int anthem_term_write(const anthem_term *t, const uint8_t *bytes, uint64_t len);
int anthem_term_key(const anthem_term *t, uint32_t key, uint32_t ch, uint32_t mods);
int anthem_term_paste(const anthem_term *t, const char *utf8);
/* Whether a line feed alone starts a new line on this port (a far end that leaves its line raw);
 * setting it shows what the port said so far anew that way. */
int anthem_term_bare_lf(const anthem_term *t);
void anthem_term_set_bare_lf(const anthem_term *t, int on);

/* The machine's adb daemon (a machine with adb=on: its terminals then list "adb"), spoken to
 * directly - no adb program is needed. One connection for each machine in this program, made
 * only when asked: anthem_adb_connect_json blocks for some seconds at most and answers
 * {"ok":true} or the reason; after the connection ended (the machine stopped, a disconnect)
 * it stays ended until asked again. State: {"ok":true,"state":0|1|2,"why":"..."} - not
 * connected (why: the reason, empty before the first try), connecting, connected.
 * anthem_term_open(id, "adb") is a shell on that connection: there whenever the connection is. */
char *anthem_adb_connect_json(const char *id);
void anthem_adb_disconnect(const char *id);
char *anthem_adb_state_json(const char *id);
/* adb's shell was left ("exit") while the connection lives: the terminal then opens no other by
 * itself (anthem_term_ended says so) until anthem_term_again. A new connection has a new shell. */
int anthem_term_ended(const anthem_term *t);
void anthem_term_again(const anthem_term *t);

/* Files on the machine, over that connection (adb's "sync:" service, and shell commands for
 * what it lacks). Paths on the machine are absolute, UTF-8. These wait for the machine: not for
 * the window's own thread.
 *   list:   {"ok":true,"path":"/x","entries":[{"name":"a","name_ok":true,"kind":"dir|file|link|other",
 *            "mode":16877,"mode_text":"drwxr-xr-x","size":0,"mtime":1750325160,"target":"where a link leads"}]}
 *            (name_ok false: the name is no UTF-8 and cannot be named back to the machine)
 *   places: {"ok":true,"places":[{"name":"Users","path":"/Users"}]} - folders worth a shortcut;
 *            while connected only those that are there
 *   do:     what = "mkdir" a | "rename" a b (refused when b is there) | "delete" a (a folder with all
 *            in it) | "count" a -> {"entries":N,"more":true if counting stopped} | "space" a ->
 *            {"total":bytes,"free":bytes} | "stat" a -> {"there":false} or an entry with "there":true */
char *anthem_files_list_json(const char *id, const char *path);
char *anthem_files_places_json(const char *id);
char *anthem_files_do_json(const char *id, const char *what, const char *a, const char *b);

/* A copy of files and folders (with all in them) between this computer and the machine, on a
 * thread of its own: upload != 0 - sources_json is a JSON array of paths of this computer, dest
 * a folder of the machine; else the other way round. anthem_copy_start returns at once.
 *   state: {"ok":true,"over":false,"phase":"looking|copying|done","current":"the file being copied",
 *           "bytes":N,"bytes_total":N,"files":N,"files_total":N,
 *           "items":[{"name":"a","state":"waiting|copying|done|failed|skipped|cancelled","bytes":N,
 *                     "bytes_total":N,"files":N,"files_total":N,"skipped":N,"errors":["..."],"notes":["..."]}],
 *           "asking":null or {"from":"...","to":"a file that is there already"},
 *           "cancelled":false,"left":"what a cancel left, in words","fatal":"why it ended early",
 *           "error":"why it could not begin"}   ("over": its thread is done, nothing changes any more)
 * While "asking" is set the copy waits for anthem_copy_answer (0 replace, 1 leave, 2 stop the copy;
 * for_all: the same answer to every later question). anthem_copy_cancel stops it (the stream is
 * closed under it); anthem_copy_free also does, waits up to two seconds for it to end, and ends the
 * handle. */
typedef struct anthem_copy anthem_copy;
anthem_copy *anthem_copy_start(const char *id, int upload, const char *sources_json, const char *dest);
char *anthem_copy_state_json(const anthem_copy *c);
void anthem_copy_answer(const anthem_copy *c, int answer, int for_all);
void anthem_copy_cancel(const anthem_copy *c);
void anthem_copy_free(anthem_copy *c);

/* PCI and USB passthrough. All of them block: call them on a worker thread. "text" and "name" are ready to be shown.
 * id: the machine; in the two lists it may be NULL (then nothing is "attached").
 * host_pci: {"iommu":{"on":bool,"text":""},"memory":{"locked_bytes":N,"limit_bytes":N or null (unlimited),"text":""},
 *   "devices":[{"address":"0000:03:00.0","name":"","vendor":"8086","device":"15f3","class":"Ethernet controller",
 *     "class_code":"020000","group":N or null,"driver":"igc" or null,"group_with":[addresses attached together with it],
 *     "attached":bool,"refused":[{"code":"","text":""}],"warnings":[{"code":"","text":""}]}],
 *   "missing":[{"address":"","name":"","text":""}] (attached, but not in this host now)}
 * attach: options {"address":"0000:03:00.0","accept":["default-route"]}: the whole IOMMU group, from the next power-on.
 *   {"ok":true,"attached":[...],"note":""}; {"ok":false,"error":"","warnings":[...]}: ask the user, then call it again
 *   with their codes in "accept"; {"ok":false,"error":"","refused":[...]}: not possible.
 * Codes. refused: iommu-off, no-group, bridge, display, disk, in-use, group. warnings: default-route, network, boot-vga,
 *   input (a keyboard or mouse), bluetooth, unmounted-disk.
 * detach: the whole group again; a running guest keeps it until the power-off. {"ok":true,"detached":[...],"note":""}
 * With a PCI device attached anthem_start_json asks for the administrator's password (polkit's dialog) and blocks
 * until it is answered, at most 5 minutes; anthem_suspend_json refuses.
 * host_usb: {"devices":[{"port":"1-4.2","bus":N,"address":N,"vendor":"","product":"","name":"","speed_mbps":N,"class":"",
 *     "drivers":[...],"refused":[...],"warnings":[...],"attached":bool (this machine's list has it),"connected":bool (the
 *     running guest has it),"at_power_on":bool,"key":"" or null}],
 *   "assigned":[{"key":"","vendor":"","product":"","port":"" or null (any port),"name":"","present":bool,"connected":bool,
 *     "at_power_on":bool,"error":"" or null}]}
 * attach: options {"port":"1-4.2","any_port":bool (by vendor and product at any port),"at_power_on":bool,"accept":[...]}:
 *   to the running machine at once (polkit may ask). {"ok":true,"key":"","note":""}, or ok false as for PCI.
 * detach: by its key, now and from the machine's list. */
char *anthem_host_pci_json(const char *id);
char *anthem_pci_attach_json(const char *id, const char *options_json);
char *anthem_pci_detach_json(const char *id, const char *address);
char *anthem_host_usb_json(const char *id);
char *anthem_usb_attach_json(const char *id, const char *options_json);
char *anthem_usb_detach_json(const char *id, const char *key);

#ifdef __cplusplus
}
#endif

#endif
