// Which programs tell us about their crash, asked in which way, on this macOS.
#include <mach/mach.h>
#include <mach/exception_types.h>
#include <servers/bootstrap.h>
#include <spawn.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
extern char **environ;
int pid_for_task(mach_port_t, int *);
typedef struct { mach_msg_header_t header; char body[2048]; } In;
#pragma pack(4)
typedef struct { mach_msg_header_t header; NDR_record_t ndr; kern_return_t result; } Out;
#pragma pack()
static void once(const char *name, char **words, int kill_with, exception_behavior_t behavior, const char *how) {
  mach_port_t port;
  mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port);
  mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND);
  posix_spawnattr_t attr;
  posix_spawnattr_init(&attr);
  int refused = posix_spawnattr_setexceptionports_np(&attr, EXC_MASK_CRASH, port, behavior, THREAD_STATE_NONE);
  pid_t pid = 0;
  int spawned = refused ? -1 : posix_spawn(&pid, words[0], NULL, &attr, words, environ);
  printf("CRASH %-20s %-10s set %d spawn %d", name, how, refused, spawned);
  if (spawned == 0) {
    if (kill_with) { usleep(1500000); kill(pid, kill_with); }
    In in;
    memset(&in, 0, sizeof in);
    kern_return_t got = mach_msg(&in.header, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof in, port, 3000, 0);
    printf(" message %#x", got);
    if (!got) {
      printf(" id %d size %d", in.header.msgh_id, in.header.msgh_size);
      if (in.header.msgh_bits & MACH_MSGH_BITS_COMPLEX) {
        mach_msg_port_descriptor_t *ports = (void *)(in.body + 4);
        int of = 0, answer = pid_for_task(ports[1].name, &of);
        printf(" task answers %d ours %d", answer, of == pid);
      }
      Out out = { { MACH_MSGH_BITS(MACH_MSGH_BITS_REMOTE(in.header.msgh_bits), 0), sizeof out, in.header.msgh_remote_port, 0, 0, in.header.msgh_id + 100 }, NDR_record, 0 };
      printf(" reply %#x", mach_msg(&out.header, MACH_SEND_MSG, sizeof out, 0, 0, 0, 0));
    }
    int status = 0;
    for (int i = 0; i < 300 && waitpid(pid, &status, WNOHANG) == 0; i++) usleep(10000);
    printf(" ended by %d", WIFSIGNALED(status) ? WTERMSIG(status) : -1);
    kill(pid, SIGKILL);
  }
  printf("\n");
  fflush(stdout);
  posix_spawnattr_destroy(&attr);
}
int main(int argc, char **argv) {
  struct { exception_behavior_t behavior; const char *how; } ways[] = {
    { EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES, "default" },
    { EXCEPTION_STATE_IDENTITY | MACH_EXCEPTION_CODES, "state" },
    { EXCEPTION_IDENTITY_PROTECTED | MACH_EXCEPTION_CODES, "protected" },
  };
  for (int way = 0; way < 3; way++) {
    char *sh[] = { "/bin/sh", "-c", "kill -ABRT $$", NULL };
    once("/bin/sh", sh, 0, ways[way].behavior, ways[way].how);
    for (int i = 1; i < argc; i++) {
      char *words[] = { argv[i], NULL };
      int is_app = strstr(argv[i], ".app/") != NULL;
      once(strrchr(argv[i], '/') + 1, words, is_app ? SIGTRAP : 0, ways[way].behavior, ways[way].how);
    }
  }
}
