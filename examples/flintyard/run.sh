#!/usr/bin/env bash
# Compare equivalent tasks on disposable SSH targets. Ansible needs Python on
# the controller and targets; Rustsible and its worker do not.
set -euo pipefail

if (( $# < 7 )); then
    printf 'Usage: %s ANSIBLE_PLAYBOOK RUSTSIBLE WORKERS KEY KNOWN_HOSTS RESULTS HOST [HOST ...]\n' "$0" >&2
    exit 2
fi
ansible=$(realpath -- "$1")
rustsible=$(realpath -- "$2")
workers=$(realpath -- "$3")
key=$(realpath -- "$4")
known_hosts=$(realpath -- "$5")
mkdir -p -- "$6"
results=$(realpath -- "$6")
shift 6
hosts=("$@")
user=${BENCH_USER:-devops}
port=${BENCH_PORT:-22}
forks=${BENCH_FORKS:-3}
trials=${BENCH_TRIALS:-4}

[[ -x "$ansible" && -x "$rustsible" && -f "$workers/manifest.json" && -r "$key" && -r "$known_hosts" ]] || { echo 'Missing executable, worker bundle, key or known_hosts' >&2; exit 2; }
[[ "$user" =~ ^[a-zA-Z_][a-zA-Z0-9_-]*$ && "$port" =~ ^[0-9]+$ && "$forks" =~ ^[1-9][0-9]*$ && "$trials" =~ ^[1-9][0-9]*$ ]] || { echo 'Invalid benchmark user, port, forks or trial count' >&2; exit 2; }
for host in "${hosts[@]}"; do
    [[ "$host" =~ ^[a-zA-Z0-9.:-]+$ ]] || { echo 'Invalid target address' >&2; exit 2; }
done
[[ ! -e "$results/samples.jsonl" && ! -e "$results/summary.json" ]] || { echo 'Use an empty results directory' >&2; exit 2; }

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
umask 077
temporary=$(mktemp -d /tmp/rustsible-bench.XXXXXXXX)
run_id=$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
remote_base="/tmp/rustsible-benchmark-$run_id"
ssh_options=(-i "$key" -p "$port" -o BatchMode=yes -o ConnectTimeout=10 -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$temporary/known_hosts")
mkdir -p "$results/logs" "$temporary/home"
cp -- "$known_hosts" "$temporary/known_hosts"
prepared=0
cleanup() {
    local status=$?
    trap - EXIT
    set +e
    for socket in "$temporary"/cp-*/*; do
        [[ -S "$socket" ]] || continue
        ssh -S "$socket" -O exit "$user@${hosts[0]}" >/dev/null 2>&1
    done
    if (( prepared )); then
        for host in "${hosts[@]}"; do
            ssh "${ssh_options[@]}" "$user@$host" "if [ -d '$remote_base' ]; then rm -r -- '$remote_base'; fi" >/dev/null 2>&1
        done
    fi
    rm -r -- "$temporary"
    exit "$status"
}
trap cleanup EXIT

# Both tools receive exactly the same inventory and host identities.
host_map='{}'
for i in "${!hosts[@]}"; do
    host_map=$(jq -cn --argjson previous "$host_map" --arg name "node-$((i + 1))" --arg address "${hosts[i]}" '$previous + {($name): {ansible_host: $address}}')
done
jq -n --argjson hosts "$host_map" --arg user "$user" --arg key "$key" --arg known "$temporary/known_hosts" --argjson port "$port" \
    '{all:{children:{benchmark:{hosts:$hosts,vars:{ansible_user:$user,ansible_port:$port,ansible_ssh_private_key_file:$key,ansible_python_interpreter:"/usr/bin/python3",rustsible_known_hosts_file:$known}}}}}' > "$temporary/inventory.yml"
cat > "$temporary/ansible.cfg" <<EOF
[defaults]
forks = $forks
host_key_checking = True
retry_files_enabled = False
[ssh_connection]
ssh_args = -o ControlMaster=auto -o ControlPersist=60s -o UserKnownHostsFile=$temporary/known_hosts -o StrictHostKeyChecking=yes -o IdentitiesOnly=yes
pipelining = True
transfer_method = piped
EOF
cat > "$temporary/rustsible.cfg" <<EOF
[defaults]
forks = $forks
host_key_checking = True
EOF
head -c 4194304 /dev/urandom > "$temporary/payload.bin"
payload_sha1=$(sha1sum "$temporary/payload.bin" | cut -d ' ' -f 1)
: > "$results/samples.jsonl"

prepared=1
for host in "${hosts[@]}"; do
    ssh "${ssh_options[@]}" "$user@$host" "mkdir -m 700 -- '$remote_base'"
done

check_recap() {
    local log=$1 expected=$2
    awk -v expected="changed=$expected" -v hosts="${#hosts[@]}" '
        $1 ~ /^node-[0-9]+$/ && $2 == ":" {
            seen++; changed=0; failed=0; unreachable=0
            for (i=3; i<=NF; i++) {
                if ($i == expected) changed=1
                if ($i == "failed=0") failed=1
                if ($i == "unreachable=0") unreachable=1
            }
            if (!changed || !failed || !unreachable) bad=1
        }
        END { exit (seen != hosts || bad) }
    ' "$log" || { printf 'Unexpected recap in %s\n' "$log" >&2; cat "$log" >&2; return 1; }
}

sequence=0
run_one() {
    local tool=$1 phase=$2 trial=$3 root=$4 measured=$5
    local log timer control expected playbook
    sequence=$((sequence + 1))
    log="$temporary/warmup-$sequence.log"
    if [[ "$measured" = yes ]]; then log="$results/logs/$trial-$tool-$phase.log"; fi
    timer="$temporary/time-$sequence"
    control="$temporary/cp-$sequence"
    mkdir "$control"
    playbook="$script_dir/mixed.yml"
    if [[ "$phase" = cold ]]; then playbook="$script_dir/cold.yml"; fi
    jq -n --arg root "$root" --arg payload "$temporary/payload.bin" --arg template "$script_dir/config.j2" --arg sha "$payload_sha1" \
        '{bench_root:$root,bench_payload:$payload,bench_template:$template,bench_payload_sha1:$sha,bench_service:"rustsible-benchmark"}' > "$temporary/variables.json"
    local -a command
    if [[ "$tool" = ansible ]]; then
        command=(env -i "HOME=$temporary/home" "PATH=/usr/bin:/bin" "LANG=C.UTF-8" "ANSIBLE_CONFIG=$temporary/ansible.cfg" "ANSIBLE_SSH_CONTROL_PATH_DIR=$control" "$ansible" "$playbook")
    else
        command=(env -i "HOME=$temporary/home" "PATH=/usr/bin:/bin" "LANG=C.UTF-8" "$rustsible" --config "$temporary/rustsible.cfg" --worker-dir "$workers" playbook "$playbook")
    fi
    if ! /usr/bin/time -f '%e' -o "$timer" "${command[@]}" -i "$temporary/inventory.yml" -f "$forks" -e "@$temporary/variables.json" > "$log" 2>&1; then
        printf '%s %s trial %s failed; log: %s\n' "$tool" "$phase" "$trial" "$log" >&2
        cat "$log" >&2
        return 1
    fi
    expected=0
    if [[ "$phase" = apply ]]; then expected=5; fi
    check_recap "$log" "$expected"
    if [[ "$measured" = yes ]]; then
        jq -nc --arg tool "$tool" --arg phase "$phase" --argjson trial "$trial" --argjson seconds "$(cat "$timer")" \
            '{tool:$tool,phase:$phase,trial:$trial,seconds:$seconds}' >> "$results/samples.jsonl"
        printf '%s trial=%s phase=%s seconds=%s\n' "$tool" "$trial" "$phase" "$(cat "$timer")"
    fi
    for socket in "$control"/*; do
        [[ -S "$socket" ]] || continue
        ssh -S "$socket" -O exit "$user@${hosts[0]}" >/dev/null 2>&1 || true
    done
}

# Warm filesystem and language caches, but use a new process, SSH connection
# and control-socket directory for every recorded invocation.
for tool in ansible rustsible; do run_one "$tool" cold 0 "$remote_base/warmup" no; done
for ((trial=1; trial<=trials; trial++)); do
    order=(ansible rustsible)
    if (( trial % 2 == 0 )); then order=(rustsible ansible); fi
    for tool in "${order[@]}"; do
        root="$remote_base/$tool-$trial"
        run_one "$tool" cold "$trial" "$root" yes
        run_one "$tool" apply "$trial" "$root" yes
        run_one "$tool" idempotent "$trial" "$root" yes
    done
    # Compare bytes and modes for each pair of host-specific output trees.
    for i in "${!hosts[@]}"; do
        for tool in ansible rustsible; do
            root="$remote_base/$tool-$trial"
            ssh "${ssh_options[@]}" "$user@${hosts[i]}" \
                "cd '$root' && sha256sum service.conf settings.conf rendered.conf payload.bin && stat -c '%a %n' . service.conf settings.conf rendered.conf payload.bin" \
                > "$temporary/$trial-$i-$tool.state"
        done
        diff -u "$temporary/$trial-$i-ansible.state" "$temporary/$trial-$i-rustsible.state" > "$results/logs/$trial-node-$((i + 1))-state.diff"
    done
done

jq -s '
  def median: sort | length as $n | if ($n % 2) == 1 then .[($n/2)|floor] else ((.[($n/2)-1] + .[$n/2]) / 2) end;
  group_by(.phase, .tool) | map({phase:.[0].phase, tool:.[0].tool, samples:map(.seconds), median:(map(.seconds)|median), minimum:(map(.seconds)|min), maximum:(map(.seconds)|max)})
' "$results/samples.jsonl" > "$results/summary.json"
ansible_info=$("$ansible" --version)
controller_sha256=$(sha256sum "$rustsible" | cut -d ' ' -f 1)
source_dir=$(cd -- "$script_dir/../.." && pwd)
source_base=$(git -C "$source_dir" rev-parse HEAD)
source_diff_sha256=$(git -C "$source_dir" diff --binary HEAD -- Cargo.toml Cargo.lock crates src | sha256sum | cut -d ' ' -f 1)
source_dirty=false
if ! git -C "$source_dir" diff --quiet HEAD -- Cargo.toml Cargo.lock crates src; then source_dirty=true; fi
jq -n --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --arg ansible "$(printf '%s\n' "$ansible_info" | sed -n '1p')" \
    --arg ansible_python "$(printf '%s\n' "$ansible_info" | awk '/python version =/ {print $4; exit}')" \
    --arg rustsible "$("$rustsible" build-info)" --arg controller_sha256 "$controller_sha256" --arg source_base "$source_base" --arg source_diff_sha256 "$source_diff_sha256" --argjson source_dirty "$source_dirty" \
    --arg payload_sha1 "$payload_sha1" --argjson manifest "$(cat "$workers/manifest.json")" \
    --argjson nodes "${#hosts[@]}" --argjson forks "$forks" --argjson trials "$trials" \
    '{date_utc:$date,ansible:$ansible,ansible_python:$ansible_python,rustsible:($rustsible|fromjson),controller_sha256:$controller_sha256,source_base:$source_base,source_dirty:$source_dirty,source_diff_sha256:$source_diff_sha256,nodes:$nodes,forks:$forks,trials:$trials,payload_bytes:4194304,payload_sha1:$payload_sha1,workers:$manifest.workers,ansible_pipelining:true,ansible_transfer_method:"piped",fresh_connections_per_invocation:true}' > "$results/run.json"
cat "$results/summary.json"
