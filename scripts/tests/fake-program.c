// Stands in for the app, the service and a holder; which one, its name says.
#include <fcntl.h>
#include <libgen.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#include <util.h>

extern char **environ;

int main(int argc, char **argv) {
  alarm(300); // never outlives a broken test run by much
  char *name = basename(argv[0]);
  if (!strcmp(name, "cthux-app")) {
    char path[1024], tmp[1024];
    const char *home = getenv("CTHUX_HOME");
    mkdir(home, 0700);
    snprintf(path, sizeof path, "%s/env", home);
    snprintf(tmp, sizeof tmp, "%s/env.%d", home, getpid());
    FILE *f = fopen(tmp, "w");
    for (char **e = environ; *e; e++) fprintf(f, "%s\n", *e);
    fclose(f);
    rename(tmp, path);
    snprintf(path, sizeof path, "%s/rlyehd", dirname(argv[0]));
    if (fork() == 0) {
      setsid();
      execl(path, path, (char *)0);
      _exit(1);
    }
  } else if (!strncmp(name, "cthux-holder-", 13)) {
    int tty;
    if (forkpty(&tty, 0, 0, 0) == 0) {
      execl("/bin/sh", "sh", "-c", argc > 1 ? argv[1] : "sleep 300; :", (char *)0);
      _exit(1);
    }
  }
  for (;;) pause();
}
