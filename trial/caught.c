// Starts a program whose crash comes to us and not to macOS, tells it, and ends.
#include <mach/mach.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
extern char **environ;
int main(int count, char **words) {
  (void)count;
  mach_port_t port;
  if (mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port) || mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND)) return 90;
  posix_spawnattr_t how;
  posix_spawnattr_init(&how);
  int no = posix_spawnattr_setexceptionports_np(&how, EXC_MASK_CRASH, port, EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES, THREAD_STATE_NONE);
  pid_t pid;
  int error = posix_spawn(&pid, words[1], NULL, &how, words + 1, environ);
  printf("CAUGHT port %d, start %d, pid %d\n", no, error, pid);
  fflush(stdout);
  struct { mach_msg_header_t head; char rest[4096]; } message = {0};
  kern_return_t got = mach_msg(&message.head, MACH_RCV_MSG | MACH_RCV_TIMEOUT, 0, sizeof message, port, 20000, MACH_PORT_NULL);
  printf("CAUGHT message %x id %d\n", got, message.head.msgh_id);
  if (got == KERN_SUCCESS) {
    struct { mach_msg_header_t head; NDR_record_t ndr; kern_return_t code; } answer = {0};
    answer.head.msgh_bits = MACH_MSGH_BITS(MACH_MSGH_BITS_REMOTE(message.head.msgh_bits), 0);
    answer.head.msgh_size = sizeof answer;
    answer.head.msgh_remote_port = message.head.msgh_remote_port;
    answer.head.msgh_id = message.head.msgh_id + 100;
    answer.ndr = NDR_record;
    answer.code = KERN_SUCCESS;
    printf("CAUGHT answered %x\n", mach_msg(&answer.head, MACH_SEND_MSG, sizeof answer, 0, MACH_PORT_NULL, 0, MACH_PORT_NULL));
  }
  int status = 0;
  waitpid(pid, &status, 0);
  printf("CAUGHT ended by signal %d\n", WTERMSIG(status));
  return 0;
}
