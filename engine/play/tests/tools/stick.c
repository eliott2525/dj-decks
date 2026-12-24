/* A stick with a speed, for tests: what is under STICK_DIR comes with STICK_SPEED MB per second (1 MB is 1,000,000 bytes),
 * all files together. It never comes from the memory of the computer, so each byte costs its time each time.
 *   STICK_GONE  after so many bytes, the stick is pulled out: each reading and opening fails from then on.
 *   STICK_HANG  after so many bytes, it never answers again.
 * It is put in front of a program with LD_PRELOAD. Linux only:
 *   cc -shared -fPIC -O1 -o stick.so stick.c -ldl -lpthread */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define FILES 65536
static atomic_char on_stick[FILES];
static atomic_llong given;
static pthread_mutex_t one = PTHREAD_MUTEX_INITIALIZER;
/* When the stick has given everything that it was asked for until now, in nanoseconds. */
static long long ready;

static long long number(const char *name) {
    const char *text = getenv(name);
    return text ? atoll(text) : -1;
}

static long long now(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec * 1000000000LL + time.tv_nsec;
}

/* Waits for as long as the stick needs for so many bytes. */
static void take_time(long long many) {
    long long speed = number("STICK_SPEED");
    if (speed <= 0) return;
    pthread_mutex_lock(&one);
    long long begins = now();
    ready = (ready > begins ? ready : begins) + many * 1000 / speed;
    long long until = ready;
    pthread_mutex_unlock(&one);
    struct timespec time = {until / 1000000000, until % 1000000000};
    while (clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, &time, NULL) == EINTR) {}
}

/* Whether the stick still gives something. */
static int is_there(void) {
    long long hang = number("STICK_HANG"), gone = number("STICK_GONE"), so_far = atomic_load(&given);
    while (hang >= 0 && so_far >= hang) pause();
    return gone < 0 || so_far < gone;
}

static int is_on_stick(const char *path) {
    const char *dir = getenv("STICK_DIR");
    return dir && strncmp(path, dir, strlen(dir)) == 0;
}

static int opens(const char *path, int file) {
    if (file >= 0 && file < FILES) atomic_store(&on_stick[file], is_on_stick(path));
    return file;
}

static mode_t mode_of(int flags, va_list more) { return flags & (O_CREAT | O_TMPFILE) ? va_arg(more, mode_t) : 0; }

#define OPEN(name)                                                      \
    int name(const char *path, int flags, ...) {                        \
        static int (*real)(const char *, int, ...);                     \
        if (!real) real = dlsym(RTLD_NEXT, #name);                      \
        va_list more;                                                   \
        va_start(more, flags);                                          \
        mode_t mode = mode_of(flags, more);                             \
        va_end(more);                                                   \
        if (is_on_stick(path) && !is_there()) return errno = EIO, -1;   \
        return opens(path, real(path, flags, mode));                    \
    }
OPEN(open)
OPEN(open64)

ssize_t read(int file, void *to, size_t many) {
    static ssize_t (*real)(int, void *, size_t);
    if (!real) real = dlsym(RTLD_NEXT, "read");
    if (file < 0 || file >= FILES || !atomic_load(&on_stick[file])) return real(file, to, many);
    if (!is_there()) return errno = EIO, -1;
    ssize_t got = real(file, to, many);
    if (got > 0) {
        take_time(got);
        atomic_fetch_add(&given, got);
    }
    return got;
}
