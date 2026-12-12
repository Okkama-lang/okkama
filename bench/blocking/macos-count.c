// #1173: read a child's retired instructions without time(1)'s kern.clockrate sysctl.
// Keep the exited child waitable until proc_pid_rusage has read its counters.
#include <errno.h>
#include <inttypes.h>
#include <libproc.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: macos-startup-count PROGRAM [ARGS...]\n");
        return 2;
    }
    pid_t child = fork();
    if (child < 0) {
        perror("fork");
        return 2;
    }
    if (child == 0) {
        execvp(argv[1], argv + 1);
        perror("execvp");
        _exit(127);
    }
    siginfo_t info = {0};
    int result;
    do {
        result = waitid(P_PID, child, &info, WEXITED | WNOWAIT);
    } while (result < 0 && errno == EINTR);
    if (result < 0) {
        perror("waitid");
        return 2;
    }
    struct rusage_info_v4 usage = {0};
    result = proc_pid_rusage(child, RUSAGE_INFO_V4, (rusage_info_t *)&usage);
    if (result < 0) {
        perror("proc_pid_rusage");
    } else if (usage.ri_instructions == 0) {
        fprintf(stderr, "retired instruction counter is unavailable\n");
        result = -1;
    } else {
        fprintf(stderr, "OKKAMA_STARTUP_COUNT {\"instructions\":%" PRIu64
                ",\"pageins\":%" PRIu64 ",\"footprint\":%" PRIu64 "}\n",
                usage.ri_instructions, usage.ri_pageins, usage.ri_lifetime_max_phys_footprint);
    }
    fprintf(stderr, "OKKAMA_USAGE {\"interrupt_wakeups\":%" PRIu64
            ",\"package_idle_wakeups\":%" PRIu64
            ",\"user_ticks\":%" PRIu64 ",\"system_ticks\":%" PRIu64 "}\n",
            usage.ri_interrupt_wkups, usage.ri_pkg_idle_wkups,
            usage.ri_user_time, usage.ri_system_time);
    int status;
    struct rusage reaped = {0};
    int waited;
    do {
        waited = wait4(child, &status, 0, &reaped);
    } while (waited < 0 && errno == EINTR);
    if (waited < 0) {
        perror("waitpid");
        return 2;
    }
    fprintf(stderr, "OKKAMA_SWITCHES {\"voluntary\":%ld,\"involuntary\":%ld}\n",
            reaped.ru_nvcsw, reaped.ru_nivcsw);
    if (result < 0) return 2;
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
