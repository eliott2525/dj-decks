/* A stick that a test can hang or pull out at any moment, for hostile/stick.rs and for pulled.rs of the shelf. Each reading
 * takes STICK_SLOW milliseconds longer. What is under STICK_DIR waits for as long as
 * the file STICK_HANGS exists, and gives errors for as long as STICK_GONE exists, as Linux does without the stick:
 *   cc -shared -fPIC -O1 -o stick.so stick.c -ldl */
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define FILES 65536
static atomic_char on_it[FILES];

static int exists(const char *name) {
    const char *file = getenv(name);
    return file && access(file, F_OK) == 0;
}

static void slowly(void) {
    const char *slow = getenv("STICK_SLOW");
    long ms = slow ? atol(slow) : 0;
    struct timespec wait = {ms / 1000, ms % 1000 * 1000000};
    if (ms > 0) nanosleep(&wait, NULL);
}

/* Whether it is gone, after it has waited. */
static int gone(void) {
    struct timespec step = {0, 5000000};
    while (exists("STICK_HANGS") && !exists("STICK_GONE")) nanosleep(&step, NULL);
    return exists("STICK_GONE");
}

static int is_on_it(const char *path) {
    const char *dir = getenv("STICK_DIR");
    return dir && path && strncmp(path, dir, strlen(dir)) == 0;
}

static int opens(const char *path, int flags, mode_t mode, const char *name) {
    int (*real)(const char *, int, ...) = dlsym(RTLD_NEXT, name);
    int is = is_on_it(path);
    if (is && gone()) {
        errno = ENOENT;
        return -1;
    }
    int file = real(path, flags, mode);
    if (file >= 0 && file < FILES) atomic_store(&on_it[file], is);
    return file;
}

int open64(const char *path, int flags, ...) {
    va_list more;
    va_start(more, flags);
    mode_t mode = flags & (O_CREAT | O_TMPFILE) ? va_arg(more, mode_t) : 0;
    va_end(more);
    return opens(path, flags, mode, "open64");
}

int open(const char *path, int flags, ...) {
    va_list more;
    va_start(more, flags);
    mode_t mode = flags & (O_CREAT | O_TMPFILE) ? va_arg(more, mode_t) : 0;
    va_end(more);
    return opens(path, flags, mode, "open");
}

ssize_t read(int file, void *to, size_t many) {
    static ssize_t (*real)(int, void *, size_t);
    if (!real) real = dlsym(RTLD_NEXT, "read");
    if (file >= 0 && file < FILES && atomic_load(&on_it[file])) {
        slowly();
        if (gone()) {
            errno = EIO;
            return -1;
        }
    }
    return real(file, to, many);
}

int statx(int dir, const char *path, int flags, unsigned mask, struct statx *to) {
    static int (*real)(int, const char *, int, unsigned, struct statx *);
    if (!real) real = dlsym(RTLD_NEXT, "statx");
    if (is_on_it(path) && gone()) {
        errno = ENOENT;
        return -1;
    }
    return real(dir, path, flags, mask, to);
}

DIR *opendir(const char *path) {
    static DIR *(*real)(const char *);
    if (!real) real = dlsym(RTLD_NEXT, "opendir");
    if (is_on_it(path) && gone()) {
        errno = ENOENT;
        return NULL;
    }
    return real(path);
}
