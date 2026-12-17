// anthem-render-server: starts virglrenderer's Venus render server with one capability, CAP_SYS_NICE, so that the
// guest's Vulkan may have the host's graphics driver give it high-priority queues (NVIDIA's driver grants
// VK_QUEUE_GLOBAL_PRIORITY_HIGH/REALTIME only to a process with CAP_SYS_NICE effective).
//
// Installed by `anthem install-qemu`, root-owned, with the file capability cap_sys_nice+p, next to a root-owned copy
// of the render server (virgl_render_server). QEMU's virglrenderer starts the render server through it
// (RENDER_SERVER_EXEC_PATH); QEMU itself never holds the capability.
//
// What it does, and why:
// - It runs only the render server beside it, by the path of this program itself (/proc/self/exe), never one named
//   by its arguments or the environment; and only when that program and every folder above it are root's and not
//   writable by anyone else, so that no one but root can put another program there.
// - It keeps CAP_SYS_NICE alone (permitted, inheritable and ambient: ambient is how a capability passes exec to a
//   program without file capabilities), sets no_new_privs (nothing it runs gains more), and runs as the user who
//   started it.
// - It builds the render server's environment from a short list: variables that make a library load code (LD_*,
//   Vulkan layer and driver paths, Mesa's and the EGL vendor's) would otherwise run the user's code with the
//   capability. The Vulkan driver list Anthem sets (VK_DRIVER_FILES) is kept only where each file is root's and in
//   root's folders. HOME and the XDG folders point at an empty root-owned folder, so no per-user configuration is read.
// - Without the capability (installed without setcap, or a file system that drops file capabilities) it runs the
//   render server all the same, at normal priority, and says so.
//
// Build: cc -O2 -Wall -o anthem-render-server render-server-launch.c (no libraries). MIT, as Anthem.

#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <linux/capability.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#define SERVER "virgl_render_server"

static void say(const char *what)
{
    fprintf(stderr, "anthem-render-server: %s\n", what);
}

// path, and each folder above it, belongs to root and is writable by no one else (no symbolic link either: lstat)
static int root_owned(const char *path)
{
    char p[PATH_MAX];
    if (strlen(path) >= sizeof p || path[0] != '/')
        return 0;
    strcpy(p, path);
    for (;;) {
        struct stat st;
        if (lstat(p[0] ? p : "/", &st) != 0 || S_ISLNK(st.st_mode) || st.st_uid != 0 || (st.st_mode & (S_IWGRP | S_IWOTH)))
            return 0;
        char *slash = strrchr(p, '/');
        if (!slash)
            return 0;
        if (slash == p) {
            if (p[1] == 0)
                return 1;   // (was "/")
            p[1] = 0;       // the root itself next
            continue;
        }
        *slash = 0;
    }
}

// a list of files separated by ':' where every one is a root-owned regular file
static int root_files(const char *list)
{
    char *copy = strdup(list), *save = NULL;
    int ok = copy && *copy;
    for (char *f = copy ? strtok_r(copy, ":", &save) : NULL; f && ok; f = strtok_r(NULL, ":", &save)) {
        struct stat st;
        ok = root_owned(f) && stat(f, &st) == 0 && S_ISREG(st.st_mode);
    }
    free(copy);
    return ok;
}

static int keep(const char *entry)
{
    static const char *names[] = {"LANG=", "LANGUAGE=", "TZ=", "XDG_RUNTIME_DIR=", "TMPDIR=", "TERM=", NULL};
    for (int i = 0; names[i]; i++)
        if (strncmp(entry, names[i], strlen(names[i])) == 0)
            return 1;
    return strncmp(entry, "LC_", 3) == 0;
}

int main(int argc, char **argv)
{
    (void)argc;
    char self[PATH_MAX], server[PATH_MAX], empty[PATH_MAX];
    ssize_t n = readlink("/proc/self/exe", self, sizeof self - 1);
    if (n <= 0) {
        say("cannot tell where it is");
        return 127;
    }
    self[n] = 0;
    char *slash = strrchr(self, '/');
    *slash = 0;     // its folder: <prefix>/libexec
    if (snprintf(server, sizeof server, "%s/" SERVER, self) >= (int)sizeof server ||
        snprintf(empty, sizeof empty, "%s/../share/anthem-empty", self) >= (int)sizeof empty) {
        say("its path is too long");
        return 127;
    }
    if (!root_owned(server)) {
        say("the render server beside it is not root's alone (" SERVER " or a folder above it): not started");
        return 127;
    }

    // CAP_SYS_NICE alone: permitted, inheritable and then ambient (it passes exec to the render server)
    struct __user_cap_header_struct h = {_LINUX_CAPABILITY_VERSION_3, 0};
    struct __user_cap_data_struct d[2] = {{0}};
    int capable = 0;
    if (syscall(SYS_capget, &h, d) == 0 && (d[0].permitted & (1u << CAP_SYS_NICE))) {
        memset(d, 0, sizeof d);
        d[0].permitted = d[0].inheritable = 1u << CAP_SYS_NICE;
        capable = syscall(SYS_capset, &h, d) == 0 &&
                  prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_RAISE, CAP_SYS_NICE, 0, 0) == 0;
    }
    if (!capable) {
        // (nothing else may be kept either)
        memset(d, 0, sizeof d);
        syscall(SYS_capset, &h, d);
        say("no CAP_SYS_NICE (anthem install-qemu sets it): the render server runs at normal priority");
    }
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0) {
        say("no_new_privs could not be set: not started");
        return 127;
    }

    // the environment from the list above
    extern char **environ;
    size_t count = 0;
    while (environ[count])
        count++;
    char **env = calloc(count + 10, sizeof *env);
    size_t k = 0;
    for (size_t i = 0; i < count; i++) {
        const char *e = environ[i];
        if (keep(e))
            env[k++] = (char *)e;
        else if (strncmp(e, "VK_DRIVER_FILES=", 16) == 0 || strncmp(e, "VK_ICD_FILENAMES=", 17) == 0) {
            if (root_files(strchr(e, '=') + 1))
                env[k++] = (char *)e;
            else
                say("a Vulkan driver list that is not all root's files was left out");
        }
    }
    static char home[PATH_MAX + 32], config[PATH_MAX + 32], cache[PATH_MAX + 32], data[PATH_MAX + 32];
    char resolved[PATH_MAX];
    const char *quiet = realpath(empty, resolved) && root_owned(resolved) ? resolved : "/";
    snprintf(home, sizeof home, "HOME=%s", quiet);
    snprintf(config, sizeof config, "XDG_CONFIG_HOME=%s", quiet);
    snprintf(cache, sizeof cache, "XDG_CACHE_HOME=%s", quiet);
    snprintf(data, sizeof data, "XDG_DATA_HOME=%s", quiet);
    env[k++] = home;
    env[k++] = config;
    env[k++] = cache;
    env[k++] = data;
    env[k++] = "PATH=/usr/bin:/bin";
    env[k] = NULL;

    argv[0] = server;
    execve(server, argv, env);
    fprintf(stderr, "anthem-render-server: %s: %s\n", server, strerror(errno));
    return 127;
}
