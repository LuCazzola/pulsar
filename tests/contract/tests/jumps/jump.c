/* The clock on the wall of the program that loads this is as many seconds ahead as the file $CLOCK_JUMP says, or behind.
   The clock since the start of the computer stays as it is: it is the one that nobody can move. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

int clock_gettime(clockid_t clock, struct timespec *time) {
    static int (*real)(clockid_t, struct timespec *);
    if (!real) real = (int (*)(clockid_t, struct timespec *))dlsym(RTLD_NEXT, "clock_gettime");
    int done = real(clock, time);
    const char *path = getenv("CLOCK_JUMP");
    if (done == 0 && clock == CLOCK_REALTIME && path) {
        FILE *file = fopen(path, "r");
        long jump = 0;
        if (file) {
            if (fscanf(file, "%ld", &jump) == 1) time->tv_sec += jump;
            fclose(file);
        }
    }
    return done;
}
