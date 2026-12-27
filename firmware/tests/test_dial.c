/* Where the endpoint dials next (chorus/dial.h).
 *
 * The steps are fixtures/dial, the files crates/discovery/tests/dial_steps.rs
 * holds the Linux client's rule to: each `.steps` file is one story told as
 * events, with the address the next attempt goes to after each. The directory
 * is walked, not listed, so a story added there is graded here with no
 * registration, and a file this reader cannot read fails. */

#include "chorus/dial.h"
#include "fixture_text.h"
#include "harness.h"

#include <dirent.h>

#define MAX_FILES 32
static char files[MAX_FILES][96];
static size_t file_count;

static int by_name(const void *a, const void *b)
{
    return strcmp((const char *)a, (const char *)b);
}

static void walk_the_directory(void)
{
    char path[512];
    chorus_repo_path(path, sizeof(path), "fixtures/dial");
    DIR *dir = opendir(path);
    file_count = 0;
    if (dir == NULL) {
        return;
    }
    struct dirent *entry;
    while ((entry = readdir(dir)) != NULL) {
        if (entry->d_name[0] != '.' && file_count < MAX_FILES &&
            strlen(entry->d_name) < sizeof(files[0])) {
            snprintf(files[file_count], sizeof(files[0]), "%.95s", entry->d_name);
            file_count++;
        }
    }
    closedir(dir);
    qsort(files, file_count, sizeof(files[0]), by_name);
}

/* The next line that is not empty and not a comment, or NULL. `*cursor` moves
 * past it. */
static char *next_line(char **cursor)
{
    while (**cursor != '\0') {
        char *line = *cursor;
        char *end = strchr(line, '\n');
        if (end == NULL) {
            *cursor = line + strlen(line);
        } else {
            *end = '\0';
            *cursor = end + 1;
        }
        if (line[0] != '\0' && line[0] != '#') {
            return line;
        }
    }
    return NULL;
}

static long read_file(const char *name, char *out, size_t cap)
{
    char relative[160];
    char path[512];
    snprintf(relative, sizeof(relative), "fixtures/dial/%.95s", name);
    chorus_repo_path(path, sizeof(path), relative);
    return fixture_read(path, out, cap);
}

static void run_the_steps(const char *name)
{
    static char text[16384];
    if (read_file(name, text, sizeof(text)) < 0) {
        chorus_check(0, "%s is readable", name);
        return;
    }
    chorus_dial_t dial;
    memset(&dial, 0, sizeof(dial));
    char *cursor = text;
    char *line;
    unsigned steps = 0;
    unsigned held = 0;
    while ((line = next_line(&cursor)) != NULL) {
        char event[32];
        char argument[CHORUS_DIAL_ADDRESS_MAX];
        char dials[CHORUS_DIAL_ADDRESS_MAX];
        char looks[8];
        char avoids[CHORUS_DIAL_ADDRESS_MAX];
        steps++;
        if (sscanf(line, "%31s %127s %127s %7s %127s", event, argument, dials, looks, avoids) !=
            5) {
            chorus_check(0, "%s step %u has its five columns: %s", name, steps, line);
            return;
        }
        int look = 0;
        if (strcmp(event, "begin") == 0) {
            chorus_dial_begin(&dial, argument);
        } else if (strcmp(event, "opened") == 0) {
            chorus_dial_opened(&dial);
        } else if (strcmp(event, "missed") == 0) {
            look = chorus_dial_missed(&dial, 0);
        } else if (strcmp(event, "key-changed") == 0) {
            look = chorus_dial_missed(&dial, 1);
        } else if (strcmp(event, "offered") == 0) {
            chorus_dial_offered(&dial, argument);
        } else if (strcmp(event, "nothing") != 0) {
            chorus_check(0, "%s step %u is an event this reader knows: %s", name, steps, event);
            return;
        }
        const char *avoid = (dial.avoid[0] == '\0') ? "-" : dial.avoid;
        int right = strcmp(dial.at, dials) == 0 && look == (strcmp(looks, "yes") == 0) &&
                    strcmp(avoid, avoids) == 0;
        if (!right) {
            chorus_check(0, "%s step %u (%s %s): dials %s looks %s avoids %s, wanted %s %s %s",
                         name, steps, event, argument, dial.at, look ? "yes" : "no", avoid, dials,
                         looks, avoids);
        }
        held += (unsigned)right;
    }
    chorus_check(steps > 0 && held == steps, "%s: %u of %u steps go where the file says", name,
                 held, steps);
}

static void the_addresses_that_may_be_dialled(const char *name)
{
    static char text[16384];
    if (read_file(name, text, sizeof(text)) < 0) {
        chorus_check(0, "%s is readable", name);
        return;
    }
    char *cursor = text;
    char *line;
    unsigned read = 0;
    while ((line = next_line(&cursor)) != NULL) {
        unsigned p[4];
        char may[16];
        if (sscanf(line, "%u.%u.%u.%u %15s", &p[0], &p[1], &p[2], &p[3], may) != 5) {
            chorus_check(0, "%s: `%s` is an address and a word", name, line);
            return;
        }
        read++;
        uint8_t address[4] = {(uint8_t)p[0], (uint8_t)p[1], (uint8_t)p[2], (uint8_t)p[3]};
        char written[32];
        snprintf(written, sizeof(written), "%u.%u.%u.%u:4010", p[0], p[1], p[2], p[3]);
        int elsewhere = strcmp(may, "always") == 0;
        int here = elsewhere || strcmp(may, "same-machine") == 0;
        chorus_check((elsewhere || here || strcmp(may, "never") == 0) &&
                         chorus_dial_may(address, 0) == elsewhere &&
                         chorus_dial_may(address, 1) == here &&
                         chorus_dial_may_text(written, 0) == elsewhere &&
                         chorus_dial_may_text(written, 1) == here,
                     "%s may be dialled: %s", written, may);
    }
    chorus_check(read > 0, "%s names %u addresses", name, read);
}

static void what_a_person_types(void)
{
    chorus_section("an address a person wrote");
    chorus_check(
        !chorus_dial_may_text("localhost:4010", 0) && !chorus_dial_may_text("LocalHost:4010", 0) &&
            !chorus_dial_may_text("127.0.0.1:4010", 0) &&
            !chorus_dial_may_text("127.8.9.10:1", 0) && chorus_dial_may_text("localhost:4010", 1),
        "loopback is 127.0.0.0/8 and `localhost`, whatever its case");
    chorus_check(chorus_dial_may_text("192.0.2.40:4010", 0) &&
                     chorus_dial_may_text("chorus.local:4010", 0) &&
                     chorus_dial_may_text("localhost2:4010", 0) &&
                     chorus_dial_may_text("1270.example:1", 0) &&
                     chorus_dial_may_text("0.example:4010", 0) &&
                     chorus_dial_may_text("127.0.0.1.example:4010", 0),
                 "and a name is not an address: what it means is for the look-up to say");
}

int main(void)
{
    walk_the_directory();
    chorus_section("the steps both endpoints follow (fixtures/dial)");
    size_t stories = 0;
    size_t tables = 0;
    for (size_t i = 0; i < file_count; i++) {
        const char *dot = strrchr(files[i], '.');
        if (dot != NULL && strcmp(dot, ".steps") == 0) {
            stories++;
            run_the_steps(files[i]);
        } else if (dot != NULL && strcmp(dot, ".table") == 0) {
            tables++;
            the_addresses_that_may_be_dialled(files[i]);
        } else {
            chorus_check(0, "fixtures/dial/%s is a file this reader reads", files[i]);
        }
    }
    chorus_check(stories > 0 && tables > 0, "fixtures/dial holds %zu stories and %zu table(s)",
                 stories, tables);
    what_a_person_types();
    return chorus_test_report("test_dial");
}
