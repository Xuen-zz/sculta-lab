#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <unistd.h>

static pid_t viewer_pid = 0;

static void die(const char *message) {
    fprintf(stderr, "Sculta Lab: %s\n", message);
    exit(1);
}

static void join_path(char *dst, size_t dst_size, const char *a, const char *b) {
    if (snprintf(dst, dst_size, "%s/%s", a, b) >= (int)dst_size) {
        die("path is too long");
    }
}

static int run_wait(char *const argv[]) {
    pid_t pid = fork();
    if (pid < 0) {
        return -1;
    }
    if (pid == 0) {
        execvp(argv[0], argv);
        _exit(127);
    }
    int status = 0;
    if (waitpid(pid, &status, 0) < 0) {
        return -1;
    }
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}

static bool files_equal(const char *a, const char *b) {
    FILE *fa = fopen(a, "rb");
    FILE *fb = fopen(b, "rb");
    if (!fa || !fb) {
        if (fa) fclose(fa);
        if (fb) fclose(fb);
        return false;
    }
    bool same = true;
    while (same) {
        unsigned char ba[4096];
        unsigned char bb[4096];
        size_t na = fread(ba, 1, sizeof(ba), fa);
        size_t nb = fread(bb, 1, sizeof(bb), fb);
        if (na != nb || memcmp(ba, bb, na) != 0) {
            same = false;
        }
        if (na == 0 || nb == 0) {
            break;
        }
    }
    fclose(fa);
    fclose(fb);
    return same;
}

static bool port_open(const char *host, int port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return false;
    }
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    if (inet_pton(AF_INET, host, &addr.sin_addr) != 1) {
        close(fd);
        return false;
    }
    int rc = connect(fd, (struct sockaddr *)&addr, sizeof(addr));
    close(fd);
    return rc == 0;
}

static void open_browser(const char *url) {
    char *const argv[] = {"/usr/bin/open", (char *)url, NULL};
    run_wait(argv);
}

static void stop_viewer(void) {
    if (viewer_pid > 0) {
        kill(viewer_pid, SIGTERM);
        waitpid(viewer_pid, NULL, 0);
        viewer_pid = 0;
    }
}

static void on_signal(int sig) {
    (void)sig;
    stop_viewer();
    _exit(0);
}

int main(void) {
    char exe[PATH_MAX];
    uint32_t exe_size = sizeof(exe);
    if (_NSGetExecutablePath(exe, &exe_size) != 0) {
        die("cannot resolve the app executable path");
    }
    char resolved[PATH_MAX];
    if (!realpath(exe, resolved)) {
        die("cannot resolve the app executable path");
    }

    char macos_dir[PATH_MAX];
    strncpy(macos_dir, resolved, sizeof(macos_dir) - 1);
    macos_dir[sizeof(macos_dir) - 1] = '\0';
    char *slash = strrchr(macos_dir, '/');
    if (!slash) {
        die("unexpected executable path");
    }
    *slash = '\0';

    char bundle_lab[PATH_MAX];
    join_path(bundle_lab, sizeof(bundle_lab), macos_dir, "../Resources/lab");
    char bundle_lab_real[PATH_MAX];
    if (!realpath(bundle_lab, bundle_lab_real)) {
        die("the app is missing Contents/Resources/lab");
    }

    const char *home = getenv("HOME");
    if (!home || !home[0]) {
        die("HOME is not set");
    }

    char support[PATH_MAX];
    join_path(support, sizeof(support), home, "Library/Application Support/Sculta Lab");
    char work[PATH_MAX];
    join_path(work, sizeof(work), support, "lab");
    char log_path[PATH_MAX];
    join_path(log_path, sizeof(log_path), support, "viewer.log");

    char mkdir_support_cmd_support[PATH_MAX];
    strncpy(mkdir_support_cmd_support, support, sizeof(mkdir_support_cmd_support) - 1);
    mkdir_support_cmd_support[sizeof(mkdir_support_cmd_support) - 1] = '\0';
    char *const mkdir_argv[] = {"/bin/mkdir", "-p", mkdir_support_cmd_support, NULL};
    if (run_wait(mkdir_argv) != 0) {
        die("cannot create Application Support directory");
    }

    char stamp_src[PATH_MAX];
    char stamp_dst[PATH_MAX];
    join_path(stamp_src, sizeof(stamp_src), bundle_lab_real, "PACKAGE_ID");
    join_path(stamp_dst, sizeof(stamp_dst), work, "PACKAGE_ID");
    if (!files_equal(stamp_src, stamp_dst)) {
        char *const rm_argv[] = {"/bin/rm", "-rf", work, NULL};
        run_wait(rm_argv);
        char *const ditto_argv[] = {"/usr/bin/ditto", bundle_lab_real, work, NULL};
        if (run_wait(ditto_argv) != 0) {
            die("cannot copy app files to Application Support");
        }
    }

    const char *addr_env = getenv("SCULTA_VIEWER_ADDR");
    const char *addr = (addr_env && addr_env[0]) ? addr_env : "127.0.0.1:8765";
    char host[128];
    int port = 8765;
    const char *colon = strrchr(addr, ':');
    if (colon) {
        size_t host_len = (size_t)(colon - addr);
        if (host_len >= sizeof(host)) {
            die("listen address is invalid");
        }
        memcpy(host, addr, host_len);
        host[host_len] = '\0';
        port = atoi(colon + 1);
    } else {
        strncpy(host, "127.0.0.1", sizeof(host) - 1);
    }

    char url[256];
    snprintf(url, sizeof(url), "http://%s/", addr);

    char sculta[PATH_MAX];
    char wasm[PATH_MAX];
    char web[PATH_MAX];
    char viewer[PATH_MAX];
    char bin_dir[PATH_MAX];
    join_path(sculta, sizeof(sculta), work, "vendor/sculta/target/release/sculta");
    join_path(wasm, sizeof(wasm), work, "vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm");
    join_path(web, sizeof(web), work, "viewer/web");
    join_path(viewer, sizeof(viewer), work, "bin/sculta-viewer");
    join_path(bin_dir, sizeof(bin_dir), work, "bin");

    setenv("SCULTA_LAB_ROOT", work, 1);
    setenv("SCULTA", sculta, 1);
    setenv("SCULTA_BIN", sculta, 1);
    setenv("SCULTA_WASM", wasm, 1);
    setenv("SCULTA_VIEWER_WEB", web, 1);
    setenv("SCULTA_VIEWER_ADDR", addr, 1);

    const char *old_path = getenv("PATH");
    char path_buf[PATH_MAX * 2];
    snprintf(path_buf, sizeof(path_buf), "%s:%s", bin_dir, old_path ? old_path : "/usr/bin:/bin");
    setenv("PATH", path_buf, 1);

    if (chdir(work) != 0) {
        die("cannot enter the app working directory");
    }

    signal(SIGINT, on_signal);
    signal(SIGTERM, on_signal);
    signal(SIGHUP, on_signal);

    if (port_open(host, port)) {
        open_browser(url);
        return 0;
    }

    viewer_pid = fork();
    if (viewer_pid < 0) {
        die("cannot start the viewer");
    }
    if (viewer_pid == 0) {
        int log_fd = open(log_path, O_WRONLY | O_CREAT | O_APPEND, 0644);
        if (log_fd >= 0) {
            dup2(log_fd, STDOUT_FILENO);
            dup2(log_fd, STDERR_FILENO);
            close(log_fd);
        }
        execl(viewer, "sculta-viewer", (char *)NULL);
        _exit(127);
    }

    bool ready = false;
    for (int i = 0; i < 80; i++) {
        if (port_open(host, port)) {
            ready = true;
            break;
        }
        int status = 0;
        pid_t waited = waitpid(viewer_pid, &status, WNOHANG);
        if (waited == viewer_pid) {
            viewer_pid = 0;
            die("the viewer exited before it started listening; see viewer.log");
        }
        usleep(150000);
    }
    if (!ready) {
        stop_viewer();
        die("the viewer did not start on localhost");
    }

    open_browser(url);

    int status = 0;
    waitpid(viewer_pid, &status, 0);
    viewer_pid = 0;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
