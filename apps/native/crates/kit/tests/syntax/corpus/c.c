#include <stdio.h>
#include "store.h"

#define LIMIT 1000
#define MAX(a, b) ((a) > (b) ? (a) : (b))

/* A thread's item. */
typedef struct item {
    const char *id;
    unsigned int kind : 2;
    struct item *next;
} item_t;

static int count(const item_t *head) {
    int n = 0;
    for (const item_t *at = head; at != NULL && n < LIMIT; at = at->next) {
        n++;
    }
    return n;
}

int main(int argc, char **argv) {
    item_t one = { .id = "one", .kind = 1, .next = NULL };
    char c = '\n';
    float ratio = 1.5e-3f;
    long big = 0xFFL;
#ifdef DEBUG
    printf("%s has %d items, %c %f %ld\n", argv[0], count(&one), c, ratio, big);
#endif
    return argc > 1 ? 0 : MAX(1, 2);
}
