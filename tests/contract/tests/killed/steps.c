/* Loaded into the program under test with LD_PRELOAD by `tests/contract/tests/killed.rs`. It acts in `pulsar run` alone.
 *
 * It names each step: a request to GitHub over plain HTTP, and each file of the state folder that is renamed into place
 * or opened for writing. Each name goes into the file STEPS_LOG. At the step STEPS_AT, the time number STEPS_NTH that it
 * comes, the program gets SIGKILL, `before` or `after` it as STEPS_SIDE says.
 */
#define _GNU_SOURCE
#include <ctype.h>
#include <dlfcn.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/types.h>
#include <unistd.h>

#define LONG 1024
#define SOCKETS 1024

static int on;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* The step whose answer a socket still waits for. */
static char *waiting[SOCKETS];

static int (*real_open)(const char *, int, ...);
static ssize_t (*real_write)(int, const void *, size_t);

__attribute__((constructor)) static void begin(void) {
    real_open = dlsym(RTLD_NEXT, "open64");
    real_write = dlsym(RTLD_NEXT, "write");
    char line[LONG] = {0};
    int file = real_open("/proc/self/cmdline", O_RDONLY);
    if (file < 0) return;
    ssize_t length = read(file, line, sizeof line - 1);
    close(file);
    if (length <= 0 || !getenv("STEPS_LOG")) return;
    /* The words end with a zero each: the second one is the command. */
    size_t first = strlen(line) + 1;
    on = first < (size_t)length && strcmp(line + first, "run") == 0;
}

/* What differs from one run to the next becomes `*`: a commit, a date with a time, and the number of a new file. */
static void plain(const char *from, char *into) {
    size_t out = 0;
    while (*from && out < LONG - 2) {
        size_t hex = strspn(from, "0123456789abcdef"), digits = strspn(from, "0123456789");
        if (hex == 40) {
            into[out++] = '*';
            from += 40;
        } else if (digits == 8 && from[8] == '-' && strspn(from + 9, "0123456789") == 6) {
            into[out++] = '*';
            from += 15;
            while (*from == 'x') from++;
        } else {
            size_t copy = hex ? hex : 1;
            while (copy-- && out < LONG - 2) into[out++] = *from++;
        }
    }
    into[out] = 0;
}

/* Note that the step comes `before` or `after`, and end the program when the case asks for that. */
static void step(const char *name, const char *side) {
    const char *at = getenv("STEPS_AT"), *when = getenv("STEPS_SIDE"), *nth = getenv("STEPS_NTH");
    const char *log = getenv("STEPS_LOG");
    pthread_mutex_lock(&lock);
    static int seen;
    if (strcmp(side, "before") == 0) {
        int file = real_open(log, O_WRONLY | O_APPEND | O_CREAT, 0600);
        if (file >= 0) {
            char line[LONG + 1];
            int length = snprintf(line, sizeof line, "%s\n", name);
            real_write(file, line, (size_t)length);
            close(file);
        }
        if (at && strcmp(at, name) == 0) seen++;
    }
    int now = at && when && nth && strcmp(at, name) == 0 && strcmp(when, side) == 0 && seen == atoi(nth);
    pthread_mutex_unlock(&lock);
    if (now) kill(getpid(), SIGKILL);
}

/* The name of the step for a path in the state folder, or false. A part that is not yet in place has a name with a dot. */
static int in_state(const char *path, const char *what, char *name) {
    const char *state = getenv("PULSAR_HOME");
    if (!on || !state || !path) return 0;
    size_t length = strlen(state);
    if (strncmp(path, state, length) != 0 || path[length] != '/') return 0;
    const char *last = strrchr(path, '/') + 1;
    if (*last == '.') return 0;
    char whole[LONG];
    snprintf(whole, sizeof whole, "file %s %s", what, path + length + 1);
    plain(whole, name);
    /* The key file of the desk has a new name each time. */
    char *random = strstr(name, "desk/login-");
    if (random) strcpy(random, "desk/login-*");
    return 1;
}

int rename(const char *from, const char *to) {
    static int (*real)(const char *, const char *);
    if (!real) real = dlsym(RTLD_NEXT, "rename");
    char name[LONG];
    int ours = in_state(to, "put", name);
    if (ours) step(name, "before");
    int done = real(from, to);
    if (ours) step(name, "after");
    return done;
}

static int opened(const char *symbol, const char *path, int flags, mode_t mode) {
    int (*real)(const char *, int, ...) = dlsym(RTLD_NEXT, symbol);
    char name[LONG];
    int ours = (flags & O_ACCMODE) != O_RDONLY && (flags & (O_CREAT | O_TRUNC | O_APPEND)) && in_state(path, "write", name);
    if (ours) step(name, "before");
    int file = real(path, flags, mode);
    if (ours) step(name, "after");
    return file;
}

#define OPEN(symbol)                                  \
    int symbol(const char *path, int flags, ...) {    \
        va_list more;                                 \
        va_start(more, flags);                        \
        mode_t mode = va_arg(more, mode_t);           \
        va_end(more);                                 \
        return opened(#symbol, path, flags, mode);    \
    }
OPEN(open)
OPEN(open64)

/* A request starts with its method and its path. */
static int request(const char *bytes, size_t length, char *name) {
    const char *methods[] = {"GET /", "POST /", "PUT /", "PATCH /", "DELETE /"};
    for (size_t at = 0; at < sizeof methods / sizeof *methods; at++) {
        size_t start = strlen(methods[at]);
        if (length <= start || memcmp(bytes, methods[at], start) != 0) continue;
        size_t end = start;
        while (end < length && end < LONG / 2 && bytes[end] != ' ' && bytes[end] != '?' && bytes[end] != '\r') end++;
        char whole[LONG];
        snprintf(whole, sizeof whole, "request %.*s", (int)end, bytes);
        plain(whole, name);
        return 1;
    }
    return 0;
}

ssize_t send(int socket, const void *bytes, size_t length, int flags) {
    static ssize_t (*real)(int, const void *, size_t, int);
    if (!real) real = dlsym(RTLD_NEXT, "send");
    char name[LONG];
    int ours = on && socket >= 0 && socket < SOCKETS && request(bytes, length, name);
    if (ours) step(name, "before");
    ssize_t done = real(socket, bytes, length, flags);
    if (ours && done > 0) {
        free(waiting[socket]);
        waiting[socket] = strdup(name);
    }
    return done;
}

/* The answer came, so GitHub did what was asked. */
ssize_t recv(int socket, void *bytes, size_t length, int flags) {
    static ssize_t (*real)(int, void *, size_t, int);
    if (!real) real = dlsym(RTLD_NEXT, "recv");
    ssize_t done = real(socket, bytes, length, flags);
    if (on && done > 0 && socket >= 0 && socket < SOCKETS && waiting[socket]) {
        char *name = waiting[socket];
        waiting[socket] = NULL;
        step(name, "after");
        free(name);
    }
    return done;
}
