/* One planted fault for each detector of the sanitizer build, so that the build
 * shows it can go red before its green means anything. Built with the flags of
 * every suite (firmware/Makefile, `sanitize`) and run first by
 * firmware/tests/sanitized.sh, which requires each fault to end this program
 * with its detector's own report, and `none` to end it with 0.
 *
 *   sanitizer_canary none|heap-read|leak|signed-overflow|float-cast <n>
 *
 * The faults are made from <n> (16), which neither the compiler nor cppcheck
 * can see. */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* The block in hand. Volatile, so that the compiler does not know its size: with
 * the size in sight UBSan's object-size check reports the read first, and the
 * canary would say nothing about AddressSanitizer. */
static uint8_t *volatile block;

/* A payload of `len` bytes, read at `at`: a decoder that believed a length. */
static unsigned read_at(size_t len, size_t at)
{
    block = malloc(len);
    if (block == NULL) {
        return 0;
    }
    memset(block, 1, len);
    unsigned got = block[at];
    free(block);
    block = NULL;
    return got;
}

int main(int argc, char **argv)
{
    long n = (argc == 3) ? strtol(argv[2], NULL, 10) : 0;
    if (n < 2 || n > 64) {
        fprintf(stderr, "usage: sanitizer_canary none|heap-read|leak|signed-overflow|float-cast"
                        " <n, 2 to 64>\n");
        return 64;
    }
    const char *fault = argv[1];
    size_t len = (size_t)n;
    size_t at = len - 1;
    int32_t near_the_top = INT32_MAX - (int32_t)n;
    double seconds = (double)n;
    if (strcmp(fault, "heap-read") == 0) {
        at = len;
    } else if (strcmp(fault, "leak") == 0) {
        /* Each loses the one before: more than a stale register could still name. */
        for (size_t i = 0; i < len; i++) {
            block = malloc(len);
        }
        block = NULL;
    } else if (strcmp(fault, "signed-overflow") == 0) {
        near_the_top = INT32_MAX;
    } else if (strcmp(fault, "float-cast") == 0) {
        seconds = (double)n * 1e30;
    } else if (strcmp(fault, "none") != 0) {
        fprintf(stderr, "sanitizer_canary: no fault is called %s\n", fault);
        return 64;
    }
    unsigned got = read_at(len, at);
    int32_t sum = near_the_top + (int32_t)n;
    int64_t whole = (int64_t)seconds;
    printf("sanitizer_canary: %s ran to its end: %u %ld %lld\n", fault, got, (long)sum,
           (long long)whole);
    return 0;
}
