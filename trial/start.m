// Starts an app in one of several ways, tells what of it was on the screen and who was in front, lets it crash, and tells that again.
#import <AppKit/AppKit.h>
#include <mach/mach.h>
#include <servers/bootstrap.h>
#include <spawn.h>
#include <sys/wait.h>
extern char **environ;
static double now(void) { return CFAbsoluteTimeGetCurrent() * 1000; }

static void serve(mach_port_t port) {
  [NSThread detachNewThreadWithBlock:^{
    for (;;) {
      struct { mach_msg_header_t head; char rest[4096]; } message = {0};
      if (mach_msg(&message.head, MACH_RCV_MSG, 0, sizeof message, port, 0, MACH_PORT_NULL)) continue;
      struct { mach_msg_header_t head; NDR_record_t ndr; kern_return_t code; } answer = {0};
      answer.head.msgh_bits = MACH_MSGH_BITS(MACH_MSGH_BITS_REMOTE(message.head.msgh_bits), 0);
      answer.head.msgh_size = sizeof answer;
      answer.head.msgh_remote_port = message.head.msgh_remote_port;
      answer.head.msgh_id = message.head.msgh_id + 100;
      answer.ndr = NDR_record;
      printf("  CAUGHT id %d, answered %x\n", message.head.msgh_id, mach_msg(&answer.head, MACH_SEND_MSG, sizeof answer, 0, 0, 0, 0));
    }
  }];
}

static pid_t newest(NSString *name) {
  FILE *out = popen([NSString stringWithFormat:@"pgrep -n -x '%@'", name].UTF8String, "r");
  int pid = 0;
  if (fscanf(out, "%d", &pid) != 1) pid = 0;
  pclose(out);
  return pid;
}

static void watch(const char *what, pid_t pid, NSString *name, double limit, BOOL hides) {
  double begin = now(), first = 0, last = 0, hidden = 0, lost = 0, before = begin;
  NSString *who = @"";
  int hid = 0;
  NSString *mine = NSWorkspace.sharedWorkspace.frontmostApplication.localizedName;
  while (now() - begin < limit) {
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    if (hides && app && !app.isHidden) hid += [app hide];
    if (app.isHidden && !hidden) hidden = now();
    NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, 0));
    for (NSDictionary *window in windows)
      if ([window[@"kCGWindowOwnerName"] isEqual:name]) { if (!first) first = now(); last = now(); break; }
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.001, false);
    NSString *front = NSWorkspace.sharedWorkspace.frontmostApplication.localizedName;
    if (![front isEqual:@"TextEdit"]) { lost += now() - before; who = front; }
    before = now();
  }
  printf("  %s: on the screen after %.0f ms for %.0f ms; hidden after %.0f ms (asked %d times); front %s, not TextEdit for %.0f ms %s\n", what,
         first ? first - begin : -1, last - first, hidden ? hidden - begin : -1, hid, mine.UTF8String, lost, who.UTF8String);
}

static int reports(NSString *name) {
  NSString *folder = [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Logs/DiagnosticReports"];
  NSArray *all = [NSFileManager.defaultManager contentsOfDirectoryAtPath:folder error:nil];
  return (int)[all filteredArrayUsingPredicate:[NSPredicate predicateWithFormat:@"SELF BEGINSWITH %@", name]].count;
}

int main(int count, char **words) {
  @autoreleasepool {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (count == 2 && !strcmp(words[1], "-")) return 1;
    mach_port_t port = 0;
    posix_spawnattr_t how;
    posix_spawnattr_init(&how);
    if (getenv("START_PORT")) {
      // What macOS started becomes the app, and keeps its number.
      kern_return_t found = bootstrap_look_up(bootstrap_port, getenv("START_PORT"), &port);
      if (found) { fprintf(stderr, "no port: %d\n", found); return 91; }
      char *program = getenv("START_PROGRAM");
      posix_spawnattr_setflags(&how, POSIX_SPAWN_SETEXEC);
      posix_spawnattr_setexceptionports_np(&how, EXC_MASK_CRASH, port, EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES, THREAD_STATE_NONE);
      char *given[] = {program, NULL};
      int error = posix_spawn(NULL, program, NULL, &how, given, environ);
      fprintf(stderr, "not started: %d\n", error);
      return 92;
    }
    NSString *mode = @(words[1]), *app = @(words[2]);
    NSString *name = app.lastPathComponent.stringByDeletingPathExtension;
    NSString *program = [app stringByAppendingFormat:@"/Contents/MacOS/%@", name];
    mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &port);
    mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND);
    serve(port);
    printf("TRY %s %s\n", words[1], name.UTF8String);
    pid_t pid = 0;
    int before = reports(name);
    double begin = now();
    if ([mode isEqual:@"spawn"] || [mode isEqual:@"hide"]) {
      posix_spawnattr_setexceptionports_np(&how, EXC_MASK_CRASH, port, EXCEPTION_DEFAULT | MACH_EXCEPTION_CODES, THREAD_STATE_NONE);
      char *given[] = {(char *)program.UTF8String, NULL};
      printf("  started: %d\n", posix_spawn(&pid, program.UTF8String, NULL, &how, given, environ));
    } else {
      NSTask *open = [NSTask new];
      open.executableURL = [NSURL fileURLWithPath:@"/usr/bin/open"];
      if ([mode isEqual:@"stub"]) {
        NSString *service = [NSString stringWithFormat:@"dev.everytest.crash.%d", getpid()];
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        printf("  registered: %d\n", bootstrap_register(bootstrap_port, (char *)service.UTF8String, port));
        open.arguments = @[@"-n", @"-g", @"-j", @"-a", @(words[3]), @"--stderr", @"/tmp/stub.log", @"--env", [@"START_PORT=" stringByAppendingString:service],
                           @"--env", [@"START_PROGRAM=" stringByAppendingString:program]];
      } else open.arguments = @[@"-n", @"-g", @"-j", @"-a", app];
      [open launchAndReturnError:nil];
      while (!(pid = newest(name)) && now() - begin < 5000) usleep(2000);
    }
    printf("  pid %d after %.0f ms\n", pid, now() - begin);
    if (!pid) return 1;
    watch("start", pid, name, 3000, [mode isEqual:@"hide"]);
    NSRunningApplication *known = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    printf("  known as %s, policy %ld\n", known.bundleIdentifier.UTF8String, (long)known.activationPolicy);
    AXUIElementRef element = AXUIElementCreateApplication(pid);
    CFTypeRef windows = NULL;
    AXError asked = AXUIElementCopyAttributeValue(element, kAXWindowsAttribute, &windows);
    printf("  windows for us: %d, error %d\n", windows ? (int)CFArrayGetCount(windows) : -1, asked);
    kill(pid, SIGTRAP);
    watch("crash", pid, name, 5000, NO);
    int status = 0;
    if (waitpid(pid, &status, WNOHANG) == pid) printf("  ended by signal %d\n", WTERMSIG(status));
    printf("  still runs: %d; reports: %d\n", newest(name) == pid && status == 0, reports(name) - before);
    kill(pid, SIGKILL);
  }
}
