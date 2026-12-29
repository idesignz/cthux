// Serves the update of a trial (release.sh trial) to this Mac only. The account
// that tries it may have nothing but macOS, so it comes there compiled.
//   update-server <folder> <port>
#include <arpa/inet.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

// A client that hangs up ends only its own answer.
static int send_all(int client, const char *data, size_t length) {
  while (length > 0) {
    ssize_t sent = write(client, data, length);
    if (sent <= 0) return -1;
    data += sent;
    length -= (size_t)sent;
  }
  return 0;
}

static void answer(int client, int folder) {
  static const char *const names[] = {"latest.json", "cthux.app.tar.gz"};
  char request[8192];
  size_t length = 0;
  // All of it: closing with some of it unread would cut off the answer.
  do {
    ssize_t n = read(client, request + length, sizeof request - 1 - length);
    if (n <= 0) return;
    length += (size_t)n;
    request[length] = 0;
  } while (!strstr(request, "\r\n\r\n") && length < sizeof request - 1);

  // Only these names are opened, never one from the request.
  int file = -1;
  for (size_t i = 0; i < sizeof names / sizeof *names && file < 0; i++) {
    char line[64];
    int n = snprintf(line, sizeof line, "GET /%s ", names[i]);
    if (!strncmp(request, line, (size_t)n)) file = openat(folder, names[i], O_RDONLY);
  }
  struct stat info;
  if (file < 0 || fstat(file, &info) != 0) {
    const char *none = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    send_all(client, none, strlen(none));
  } else {
    char data[65536];
    int n = snprintf(data, sizeof data, "HTTP/1.1 200 OK\r\nContent-Length: %lld\r\nConnection: close\r\n\r\n",
                     (long long)info.st_size);
    ssize_t got = n;
    while (got > 0 && send_all(client, data, (size_t)got) == 0) got = read(file, data, sizeof data);
  }
  if (file >= 0) close(file);
}

int main(int argc, char **argv) {
  if (argc != 3) {
    fprintf(stderr, "usage: update-server <folder> <port>\n");
    return 2;
  }
  signal(SIGPIPE, SIG_IGN);
  int folder = open(argv[1], O_RDONLY | O_DIRECTORY);
  if (folder < 0) {
    perror(argv[1]);
    return 1;
  }
  int listener = socket(AF_INET, SOCK_STREAM, 0);
  int yes = 1;
  struct sockaddr_in address = {.sin_family = AF_INET,
                                .sin_port = htons((uint16_t)atoi(argv[2])),
                                .sin_addr.s_addr = htonl(INADDR_LOOPBACK)};
  // Without it, a restart has to wait for the port.
  if (listener < 0 || setsockopt(listener, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes) != 0 ||
      bind(listener, (struct sockaddr *)&address, sizeof address) != 0 || listen(listener, 16) != 0) {
    perror("update-server");
    return 1;
  }
  puts("ready");
  fflush(stdout);
  for (;;) {
    int client = accept(listener, NULL, NULL);
    if (client < 0) continue;
    // One at a time: a client that stops talking or reading must not hold up the others.
    struct timeval limit = {.tv_sec = 10};
    setsockopt(client, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    setsockopt(client, SOL_SOCKET, SO_SNDTIMEO, &limit, sizeof limit);
    answer(client, folder);
    close(client);
  }
}
