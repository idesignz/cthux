// The main program of a signoff build's bundle. The app itself falls back to
// the installed cthux's state folder, or to the one of the session it is
// opened from, and would replace the service there. So the build's own folder
// is set here, however it is opened: by signoff.sh, from the Dock, by a plain
// `open` in a session, or by macOS after a restart. The address of an update to
// try is set here for the same reason.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

extern char **environ;

int main(int argc, char **argv) {
  (void)argc;
  for (char **e = environ; *e;) {
    char name[256];
    size_t n = strcspn(*e, "=");
    int leaked = !strncmp(*e, "CTHUX_", 6) || !strncmp(*e, "CLAUDE", 6) || !strncmp(*e, "CMUX_", 5);
    if (leaked && n < sizeof name) {
      memcpy(name, *e, n);
      name[n] = 0;
      unsetenv(name);
      e = environ;
    } else {
      e++;
    }
  }
  if (setenv("CTHUX_HOME", SIGNOFF_HOME, 1) != 0) return 1;
#ifdef SIGNOFF_UPDATE_URL
  if (setenv("CTHUX_UPDATE_URL", SIGNOFF_UPDATE_URL, 1) != 0) return 1;
#endif
  argv[0] = SIGNOFF_APP;
  execv(SIGNOFF_APP, argv);
  perror(SIGNOFF_APP);
  return 1;
}
