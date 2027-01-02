// Writes down which functions of a program run, for record.ts: `ran ADDRESSES OUT PROGRAM ARGS…`.
//
// Each function's first byte is made a breakpoint before the program starts. The first to reach one puts its byte back,
// writes its address on a line of OUT and goes on, so a function costs one stop in the program's whole life. Its
// standard streams are the program's, whose driver is asked through them. Linux on x86-64 alone, and as root: the app
// closes its memory to other processes of its user as it starts (`PR_SET_DUMPABLE`), its tracer among them.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/personality.h>
#include <sys/ptrace.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

#define BREAKPOINT 0xcc

// The functions' addresses in the program's file, ascending, the byte each starts with, and whether it ran.
static unsigned long *starts;
static unsigned char *bytes;
static char *ran;
static long count;

static void fail(const char *what) {
  perror(what);
  exit(1);
}

static void read_starts(const char *path) {
  FILE *file = fopen(path, "r");
  if (!file) fail(path);
  char line[64];
  long room = 0;
  while (fgets(line, sizeof line, file)) {
    if (count == room) {
      room = room ? room * 2 : 1 << 16;
      starts = realloc(starts, room * sizeof *starts);
      if (!starts) fail("addresses");
    }
    starts[count++] = strtoul(line, NULL, 16);
  }
  fclose(file);
  bytes = malloc(count);
  ran = calloc(count, 1);
  if (!count || !bytes || !ran) fail("addresses");
}

static long function_at(unsigned long address) {
  long low = 0, high = count - 1;
  while (low <= high) {
    long middle = (low + high) / 2;
    if (starts[middle] == address) return middle;
    if (starts[middle] < address) low = middle + 1;
    else high = middle - 1;
  }
  return -1;
}

// Where the program is in the memory of `pid`, stopped before its first instruction.
static unsigned long base_of(pid_t pid, const char *program) {
  char path[64], line[4096];
  char *real = realpath(program, NULL);
  snprintf(path, sizeof path, "/proc/%d/maps", pid);
  FILE *maps = fopen(path, "r");
  if (!maps || !real) fail(program);
  unsigned long base = 0;
  while (!base && fgets(line, sizeof line, maps))
    if (strstr(line, real)) base = strtoul(line, NULL, 16);
  fclose(maps);
  if (!base) fail(program);
  return base;
}

// Makes every function's first byte a breakpoint, the program's code read and written back whole.
static void place(pid_t pid, unsigned long base) {
  char path[64];
  snprintf(path, sizeof path, "/proc/%d/mem", pid);
  int memory = open(path, O_RDWR);
  unsigned long from = base + starts[0], length = starts[count - 1] - starts[0] + 1;
  unsigned char *code = malloc(length);
  if (memory < 0 || !code) fail(path);
  for (unsigned long done = 0; done < length;) {
    ssize_t some = pread(memory, code + done, length - done, from + done);
    if (some <= 0) fail("reading the code");
    done += some;
  }
  // Every byte is kept before any is changed.
  for (long i = 0; i < count; i++) bytes[i] = code[starts[i] - starts[0]];
  for (long i = 0; i < count; i++) code[starts[i] - starts[0]] = BREAKPOINT;
  for (unsigned long done = 0; done < length;) {
    ssize_t some = pwrite(memory, code + done, length - done, from + done);
    if (some <= 0) fail("writing the code");
    done += some;
  }
  free(code);
  close(memory);
}

// Whether `pid` stopped at a function's breakpoint: it is taken out, and the function starts again. A process forked
// off has pages of its own and meets it again, and so may a thread that reached it just before it was taken out.
static int passed(pid_t pid, pid_t program, unsigned long base, FILE *out) {
  struct user_regs_struct registers;
  if (ptrace(PTRACE_GETREGS, pid, 0, &registers)) return 0;
  unsigned long address = registers.rip - 1;
  long i = function_at(address - base);
  if (i < 0) return 0;
  unsigned long word = address & ~7UL;
  errno = 0;
  long held = ptrace(PTRACE_PEEKTEXT, pid, word, 0);
  ((unsigned char *)&held)[address & 7] = bytes[i];
  // Left in, it would be met again for ever.
  if (errno || ptrace(PTRACE_POKETEXT, pid, word, held)) {
    int gone = errno == ESRCH;
    if (!gone) {
      fprintf(stderr, "ran: a breakpoint can't be taken out (%s): the program's memory is closed to its tracer, unless that is root.\n",
              strerror(errno));
      kill(program, SIGKILL);
      exit(1);
    }
    return 1;
  }
  registers.rip = address;
  ptrace(PTRACE_SETREGS, pid, 0, &registers);
  if (!ran[i]) {
    ran[i] = 1;
    fprintf(out, "%lx\n", starts[i]);
    fflush(out);
  }
  return 1;
}

int main(int argc, char **argv) {
  if (argc < 4) {
    fprintf(stderr, "ran ADDRESSES OUT PROGRAM ARGS...\n");
    return 2;
  }
  read_starts(argv[1]);
  FILE *out = fopen(argv[2], "w");
  if (!out) fail(argv[2]);

  pid_t program = fork();
  if (program < 0) fail("fork");
  if (!program) {
    personality(ADDR_NO_RANDOMIZE);
    ptrace(PTRACE_TRACEME, 0, 0, 0);
    execv(argv[3], argv + 3);
    _exit(127);
  }
  int status;
  if (waitpid(program, &status, 0) != program || !WIFSTOPPED(status)) fail(argv[3]);
  unsigned long base = base_of(program, argv[3]);
  place(program, base);
  ptrace(PTRACE_SETOPTIONS, program, 0,
         PTRACE_O_TRACECLONE | PTRACE_O_TRACEFORK | PTRACE_O_TRACEVFORK | PTRACE_O_TRACEEXEC);
  ptrace(PTRACE_CONT, program, 0, 0);

  for (pid_t pid; (pid = waitpid(-1, &status, __WALL)) > 0;) {
    if (!WIFSTOPPED(status)) {
      if (pid == program) return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
      continue;
    }
    int given = WSTOPSIG(status), event = status >> 16;
    if (event == PTRACE_EVENT_EXEC) {
      // Another program now: none of its concern.
      ptrace(PTRACE_DETACH, pid, 0, 0);
      continue;
    }
    // A thread or a process just made stops once, for its tracer alone.
    if (event || given == SIGSTOP || (given == SIGTRAP && passed(pid, program, base, out))) given = 0;
    ptrace(PTRACE_CONT, pid, 0, given);
  }
  return 0;
}
