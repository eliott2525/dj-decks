/* A stick that answers slowly, or not at all: what is under SLOW_DIR takes SLOW_MS longer for each opening and each read,
 * and waits for as long as the file SLOW_STOP exists. Only for the test slow_stick.sh:
 *   cc -shared -fPIC -O1 -o slow_stick.so slow_stick.c -ldl */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define FILES 65536
static atomic_char slow[FILES];
static atomic_long opened, reads;

static void answer_late(void) {
    const char *ms = getenv("SLOW_MS"), *stop = getenv("SLOW_STOP");
    long wait = ms ? atol(ms) : 0;
    struct timespec one = {wait / 1000, wait % 1000 * 1000000}, step = {0, 20000000};
    nanosleep(&one, NULL);
    while (stop && access(stop, F_OK) == 0) nanosleep(&step, NULL);
}

static int opens(const char *path, int file) {
    const char *dir = getenv("SLOW_DIR");
    if (file >= 0 && file < FILES) {
        int is = dir && strncmp(path, dir, strlen(dir)) == 0;
        atomic_store(&slow[file], is);
        if (is) {
            atomic_fetch_add(&opened, 1);
            answer_late();
        }
    }
    return file;
}

static void before_read(int file) {
    if (file >= 0 && file < FILES && atomic_load(&slow[file])) {
        atomic_fetch_add(&reads, 1);
        answer_late();
    }
}

static mode_t mode_of(int flags, va_list more) { return flags & (O_CREAT | O_TMPFILE) ? va_arg(more, mode_t) : 0; }

int open64(const char *path, int flags, ...) {
    static int (*real)(const char *, int, ...);
    if (!real) real = dlsym(RTLD_NEXT, "open64");
    va_list more;
    va_start(more, flags);
    mode_t mode = mode_of(flags, more);
    va_end(more);
    return opens(path, real(path, flags, mode));
}

int open(const char *path, int flags, ...) {
    static int (*real)(const char *, int, ...);
    if (!real) real = dlsym(RTLD_NEXT, "open");
    va_list more;
    va_start(more, flags);
    mode_t mode = mode_of(flags, more);
    va_end(more);
    return opens(path, real(path, flags, mode));
}

ssize_t read(int file, void *to, size_t many) {
    static ssize_t (*real)(int, void *, size_t);
    if (!real) real = dlsym(RTLD_NEXT, "read");
    before_read(file);
    return real(file, to, many);
}

ssize_t pread64(int file, void *to, size_t many, off64_t at) {
    static ssize_t (*real)(int, void *, size_t, off64_t);
    if (!real) real = dlsym(RTLD_NEXT, "pread64");
    before_read(file);
    return real(file, to, many, at);
}

__attribute__((destructor)) static void say(void) {
    if (opened) fprintf(stderr, "slow stick: %ld files opened, %ld reads, each %s ms late\n", opened, reads, getenv("SLOW_MS"));
}
