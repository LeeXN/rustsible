[English / 简体中文](../../zh-CN/development/performance.md) · [Index / 目录](../index.md)

# Flintyard performance benchmark

<a id="environment"></a>

## Environment and artifacts

The run completed on 2026-12-01 with Flintyard 0.1.0-dev.3 and Firecracker 1.17.0. The host was Ubuntu 26.04.1, Linux 7.0.0-44-generic, x86_64, with an Intel Xeon E5-2699 v3 at 2.30 GHz (18 cores, 36 threads), 31,687,264 KiB of reported memory and ext4 storage. The host was shared and CPUs were not pinned or isolated.

Three disposable Debian 13 x86_64 VMs each had 1 vCPU, 768 MiB configured RAM (733,272 KiB reported in the guest), Linux 6.12.115+deb13.1-cloud-amd64, and an approximately 2.8 GiB ext4 root filesystem. The image ID was `sha256:a2474a958f1bed9e939b78e2f54001cb52d7936fb2ef89e8adb924a7a7d37a24`. The controller reached each VM directly on the local private network without NAT. The targets had Python 3.13.5 for Ansible; Rustsible did not use it.

The comparison used Ansible Core 2.21.0 with controller Python 3.14.4 and OpenSSH 10.2p1; Rustsible 0.1.0 used a release controller and a 6,635,808-byte stripped static `x86_64-unknown-linux-musl` worker built with Rust 1.100.0. The controller and workers came from the same working tree based on commit `428210ec85539fbca309d3b9cd5787e0f6de5895` with uncommitted changes. The [record](../../../examples/flintyard/results/2026-12-01.json) includes all 24 samples, source-diff and binary hashes, workload hashes, and configuration. A hash identifies the measured changes; it does not itself contain the changes needed to reconstruct that working tree.

<a id="method"></a>

## Workloads and timing

Both tools ran the same [one-command play](../../../examples/flintyard/cold.yml) and [13-task play](../../../examples/flintyard/mixed.yml) on all three VMs, with three forks, `strategy: linear`, and fact gathering disabled. The mixed play creates a directory, writes a small file, edits a line, renders a template, copies a 4 MiB random payload, checks its metadata and SHA-1, and executes six read-only commands. The first apply starts with a new directory; the repeat uses the same files for that tool and trial.

One command was run as a warmup for each tool, after a preliminary pilot had already warmed the VMs. Four measured trials then alternated tool order. Each timed invocation started a fresh process and SSH connections. Ansible used OpenSSH `ControlMaster=auto`, `ControlPersist=60s`, pipelining, and `transfer_method=piped`, with a separate control-socket directory per invocation; connections could be reused within the play. Rustsible uploaded a worker on each invocation and reused it within the play. Both used the same inventory, SSH key, verified host keys, and generated payload.

`/usr/bin/time` recorded elapsed wall time to 0.01 s, including controller startup, connection setup, Rustsible worker upload and teardown, and all task execution. VM boot, installation, builds, payload generation, remote root creation, post-run validation, and cleanup were outside the measurement. Filesystem and OS caches were warm and uncontrolled; this is a fresh-process/connection test, not a cold-cache test.

Every invocation had to succeed on all three hosts. Each first apply reported five changed tasks per host and each repeat reported zero. After each trial the runner compared SHA-256 hashes of all four output files and the modes of those files and their containing directory on corresponding VMs; all comparisons matched. This verifies these observed outputs, not equivalence of every module feature.

<a id="results"></a>

## Results

Times are seconds; medians for four samples average the two middle values. The ratio is Ansible's median divided by Rustsible's median.

| Workload | Ansible median (range) | Rustsible median (range) | Ratio |
|---|---:|---:|---:|
| One command, fresh process and connections | 1.415 (1.31–1.45) | 0.495 (0.46–0.52) | 2.86× |
| First apply, 13 tasks | 7.580 (7.34–7.83) | 0.970 (0.95–1.01) | 7.81× |
| Idempotent repeat, 13 tasks | 7.195 (7.14–7.42) | 1.065 (1.04–1.10) | 6.76× |

The sample is small, the host was not isolated, and the targets were local microVMs. Results do not predict WAN latency, other workloads, larger inventories, different hardware, or a permanently warm Ansible connection shared across separate invocations. Consult the [raw machine-readable record](../../../examples/flintyard/results/2026-12-01.json) before comparing results.

<a id="reproduce"></a>

## Reproduce

Use a Linux source checkout with Git, Bash, OpenSSH, `jq`, `/usr/bin/time`, standard checksum tools, a matching Rustsible controller and worker bundle, and Ansible Core 2.21.0. Python is a dependency of the isolated Ansible comparison on the controller and targets, not of Rustsible. The target image also needs SSH, `dd`, `/usr/bin/true`, the standard utilities required by the play, and a user allowed to write under `/tmp`. Follow the [installation guide](../tutorials/install.md) to build or obtain matching Rustsible artifacts; use a release controller and static x86_64 musl worker to approximate this run.

The supplied [Flintyard environment template](../../../examples/flintyard/environment.example.json) configures three 1-vCPU, 768-MiB nodes. First import a suitable Debian x86_64 image into the chosen Flintyard state directory. Create a private working directory and key:

```bash
work_dir=$(mktemp -d)
cp examples/flintyard/environment.example.json "$work_dir/environment.json"
ssh-keygen -q -t ed25519 -N '' -f "$work_dir/id_ed25519"
```

Replace every `REPLACE_WITH_IMPORTED_IMAGE_ID` in `environment.json` with that image's ID. The image must provision the key for the intended SSH user. Adjust the example Flintyard binary and state directory to your installation, then boot and inspect the addresses:

```bash
sudo /opt/flintyard/bin/flintyard up --state-dir /var/lib/flintyard-bench \
  --file "$work_dir/environment.json" -o json > "$work_dir/up.json"
jq -r '.data.nodes[] | [.name, .access.host, .access.port] | @tsv' "$work_dir/up.json"
```

Obtain each VM's SSH host keys through a trusted channel, verify their fingerprints, and save them in `"$work_dir/known_hosts"`. Install Ansible in an isolated environment, set the paths to your matching Rustsible binary and worker bundle, and substitute the actual addresses and SSH user below. Use disposable VMs: the runner writes under a unique `/tmp/rustsible-benchmark-*` directory and removes it afterward. It also needs Git to record the source identity.

```bash
python3 -m venv "$work_dir/ansible"
"$work_dir/ansible/bin/pip" install 'ansible-core==2.21.0'
BENCH_TRIALS=4 BENCH_FORKS=3 BENCH_USER=devops \
  examples/flintyard/run.sh "$work_dir/ansible/bin/ansible-playbook" \
  /path/to/rustsible /path/to/workers "$work_dir/id_ed25519" \
  "$work_dir/known_hosts" "$work_dir/results" 10.240.0.10 10.240.0.11 10.240.0.12
```

The output contains logs, samples, summary, and run metadata. `BENCH_PORT` defaults to 22. After preserving the results, remove the test environment using the same Flintyard state directory and the name from the template; `down --purge` destroys that environment's writable disks:

```bash
sudo /opt/flintyard/bin/flintyard down --state-dir /var/lib/flintyard-bench --purge rustsible-bench
```
