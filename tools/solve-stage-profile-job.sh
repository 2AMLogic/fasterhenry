#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Run the solve profile of docs/benchmarks.md, "Where the iterative path spends
its time", as one repo-script job on the Spot batch fleet: at one commit, on one
instance, with one thread and then every thread available to the process, at the
test's default sizes and repeats.

  python3 infra/aws/repo-script-submit.py --source-dir <checkout> --commit <sha> \
      --script tools/solve-stage-profile-job.sh --output solve-stage-profile.log \
      --issue <n> --timeout 5400 --wait-for-capacity 600

The batch image bakes no Rust toolchain, so when `cargo` is not on the PATH the
job installs rustup into its own scratch directory and takes the toolchain from
rust-toolchain.toml; nothing on the instance outside that directory changes.
FASTERHENRY_PROFILE_THREADS, FASTERHENRY_PROFILE_BARS and
FASTERHENRY_PROFILE_REPEATS are unset for the run.

Writes solve-stage-profile.log in the source root: the commit, dates, instance,
CPU model and count, cgroup CPU quota, load average, rustc and cargo versions,
the exact command, then the test's own output.

Exits non-zero when the test fails, when its startup line does not report more
than one available thread, or when it does not print six tables.

With the argument --scaling, the job instead runs the dense-versus-iterative
report of docs/benchmarks.md, "Scaling", on one Rayon worker, three times over,
and writes solve-scaling.log under the same header. The bench's size caps are
unset, so its own defaults apply. To run both at one commit, one instance each:

  python3 infra/aws/repo-script-submit.py --source-dir <checkout> --commit <sha> \
      --script tools/solve-stage-profile-job.sh --shard "" --shard "--scaling" \
      --shard-output 0:solve-stage-profile.log --shard-output 1:solve-scaling.log \
      --issue <n> --timeout 5400 --wait-for-capacity 600
EOF
}

case "${1-}" in
    -h | --help)
        usage
        exit 0
        ;;
esac

MODE=profile
LOG=solve-stage-profile.log
if [ "${1-}" = --scaling ]; then
    MODE=scaling
    LOG=solve-scaling.log
fi
: > "$LOG"

say() {
    printf '%s\n' "$*" | tee -a "$LOG"
}

stamp() {
    say "[$1] utc=$(date -u +%Y-%m-%dT%H:%M:%SZ) loadavg=$(cut -d' ' -f1-3 /proc/loadavg)"
}

imds() {
    local token
    token="$(curl -fsS -m 3 -X PUT http://169.254.169.254/latest/api/token \
        -H 'X-aws-ec2-metadata-token-ttl-seconds: 300' 2>/dev/null || true)"
    [ -n "$token" ] || return 0
    curl -fsS -m 3 -H "X-aws-ec2-metadata-token: $token" \
        "http://169.254.169.254/latest/meta-data/$1" 2>/dev/null || true
}

cpu_model() {
    if command -v lscpu >/dev/null 2>&1; then
        lscpu | sed -n 's/^Model name:[[:space:]]*//p' | head -n 1
    else
        sed -n 's/^model name[[:space:]]*: *//p' /proc/cpuinfo | head -n 1
    fi
}

say "commit=${RS_SOURCE_COMMIT:-}"
say "source_sha256=${RS_SRC_SHA256:-}"
say "image=$(jq -c '{profile, built_at, pin_digest, tools: (.tools | keys)}' /etc/eda-batch-image.json 2>/dev/null || echo unknown)"
say "instance_type=$(imds instance-type)"
say "instance_id=$(imds instance-id)"
say "availability_zone=$(imds placement/availability-zone)"
say "cpu_model=$(cpu_model)"
say "cpus_online=$(getconf _NPROCESSORS_ONLN)"
say "cgroup=$(tr '\n' ';' </proc/self/cgroup)"
say "cgroup_cpu_max=$(cat /sys/fs/cgroup/cpu.max 2>/dev/null || echo none)"
say "memory_gib=$(( $(sed -n 's/^MemTotal:[[:space:]]*\([0-9][0-9]*\).*/\1/p' /proc/meminfo) / 1048576 ))"
say "kernel=$(uname -srm)"
stamp "job start"

if command -v cargo >/dev/null 2>&1; then
    say "toolchain=baked in the image at $(command -v cargo)"
else
    SCRATCH="${EDA_JOB_DIR:-/var/tmp/repo-script-job}/toolchain"
    export RUSTUP_HOME="$SCRATCH/rustup" CARGO_HOME="$SCRATCH/cargo"
    export PATH="$CARGO_HOME/bin:$PATH"
    say "toolchain=none baked in the image; installing rustup under $SCRATCH"
    mkdir -p "$SCRATCH"
    curl -fsSL https://sh.rustup.rs -o "$SCRATCH/rustup-init.sh"
    say "rustup_init_sha256=$(sha256sum "$SCRATCH/rustup-init.sh" | cut -d' ' -f1)"
    stamp "toolchain install start"
    sh "$SCRATCH/rustup-init.sh" -y --no-modify-path --profile minimal --default-toolchain stable 2>&1 | tee -a "$LOG"
    stamp "toolchain install done"
fi
unset RUSTUP_TOOLCHAIN
say "rustup=$(rustup show active-toolchain 2>&1 | tr '\n' ' ')"
say "rustc=$(rustc --version)"
say "cargo=$(cargo --version)"

if [ "$MODE" = scaling ]; then
    RUN=(cargo bench --locked -p fasterhenry --bench scaling -- __report_only__)
    say "command=RAYON_NUM_THREADS=1 ${RUN[*]}"
    stamp "build start"
    cargo bench --locked -p fasterhenry --bench scaling --no-run 2>&1 | tee -a "$LOG"
    stamp "build done"
    sleep 60
    for repeat in 1 2 3; do
        stamp "run $repeat start"
        env -u FASTERHENRY_BENCH_MAX_FILAMENTS -u FASTERHENRY_BENCH_DENSE_MAX_FILAMENTS \
            RAYON_NUM_THREADS=1 "${RUN[@]}" 2>&1 | tee -a "$LOG"
        stamp "run $repeat done"
    done
    say "job_minutes=$((SECONDS / 60))"
    exit 0
fi

RUN=(cargo test --locked --release -p fasterhenry --lib -- --ignored --nocapture solve_stage_profile)
say "command=${RUN[*]}"
stamp "build start"
cargo test --locked --release -p fasterhenry --lib --no-run 2>&1 | tee -a "$LOG"
stamp "build done"
sleep 60
stamp "run start"
set +e
env -u FASTERHENRY_PROFILE_THREADS -u FASTERHENRY_PROFILE_BARS -u FASTERHENRY_PROFILE_REPEATS \
    "${RUN[@]}" 2>&1 | tee -a "$LOG"
rc=${PIPESTATUS[0]}
set -e
stamp "run done"

available="$(grep -o -m1 '; [0-9][0-9]* thread(s) available' "$LOG" | grep -o '[0-9][0-9]*' || true)"
tables="$(grep -c '^#### [0-9][0-9]* filaments' "$LOG" || true)"
say "tables=$tables available_threads=$available test_exit=$rc job_minutes=$((SECONDS / 60))"
if [ "$rc" -ne 0 ]; then
    exit "$rc"
fi
if [ -z "$available" ] || [ "$available" -le 1 ]; then
    say "only $available thread available: the run cannot pair one thread with all threads"
    exit 5
fi
if [ "$tables" -ne 6 ]; then
    say "expected six tables, found $tables"
    exit 5
fi
