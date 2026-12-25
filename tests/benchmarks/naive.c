/* Plain C reference for the benchmark. Precompute bracket jumps only. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "usage: naive FILE EOF TAPE_SIZE\n");
        return 2;
    }
    const char *eof = argv[2];
    char *end;
    long size = strtol(argv[3], &end, 10);
    if (*end || size < 1 || size > 1000000000) return 2;

    FILE *f = fopen(argv[1], "rb");
    if (!f) return 1;
    static char src[8 << 20];
    static int jump[8 << 20], stack[1 << 20];
    int n = 0, c, depth = 0;
    while ((c = fgetc(f)) != EOF) {
        if (!c || !strchr("+-<>.,[]", c)) continue;
        if (n == (int)sizeof(src)) return 1;
        if (c == '[') {
            if (depth == (int)(sizeof(stack) / sizeof(stack[0]))) return 1;
            stack[depth++] = n;
        }
        if (c == ']') {
            if (!depth) return 1;
            int start = stack[--depth];
            jump[start] = n;
            jump[n] = start;
        }
        src[n++] = c;
    }
    if (depth || ferror(f)) return 1;
    fclose(f);

    unsigned char *t = calloc(size, 1);
    if (!t) return 1;
    long p = 0;
    for (long i = 0; i < n; i++) {
        switch (src[i]) {
            case '+': t[p]++; break;
            case '-': t[p]--; break;
            case '>': if (++p == size) return 1; break;
            case '<': if (--p < 0) return 1; break;
            case '.': putchar(t[p]); break;
            case ',':
                c = getchar();
                if (c != EOF) t[p] = c;
                else if (*eof == '0') t[p] = 0;
                else if (*eof == '-') t[p] = 255;
                break;
            case '[': if (!t[p]) i = jump[i]; break;
            case ']': if (t[p]) i = jump[i]; break;
        }
    }
    free(t);
    return ferror(stdin) || fflush(stdout) == EOF || ferror(stdout);
}
