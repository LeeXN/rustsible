# Rustsible

[![CI](https://github.com/LeeXN/rustsible/actions/workflows/rust.yml/badge.svg)](https://github.com/LeeXN/rustsible/actions/workflows/rust.yml) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[简体中文](README.zh-CN.md) · [Documentation](docs/en/index.md) · [Releases](https://github.com/LeeXN/rustsible/releases) · [Compatibility](docs/en/reference/compatibility.md) · [Contributing](docs/en/development/contributing.md)

**Rustsible is an Ansible-inspired Linux automation tool written in Rust.** Run playbooks locally or over SSH using a native controller and temporary native workers. There is no persistent agent, and Rustsible's controller and worker do not require Python or curl at runtime.

Rustsible is built for teams that want to copy a small offline bundle to a control machine, manage Linux hosts without installing a language runtime on each target, and use familiar declarative automation. It implements an explicitly documented subset of Ansible Core 2.21; it is not a drop-in replacement for the complete Ansible ecosystem.

## At a glance

| | Rustsible |
|---|---|
| Control and targets | Linux x86_64 and aarch64, within the [supported glibc/musl environments](docs/en/reference/compatibility.md) |
| Transport | Local execution or SSH, with host-key verification and optional privilege escalation |
| Runtime | Rust controller and temporary worker; no persistent agent or Rustsible Python/curl dependency |
| Automation | Playbooks, inventory, variables, roles, handlers, recovery, rolling execution, async, Vault and native extensions |
| Builtins | 25 modules covering commands, files, system management, HTTP, Git and archives |
| Distribution | Offline controller bundles with workers for both target architectures, documentation and checksums |

### How it works

```text
                     Rustsible controller
                   inventory + playbooks
                         /       \
                  local /         \ SSH
                       v           v
                 Linux target   Linux target(s)
                 native worker  temporary native workers
```

The controller selects hosts, evaluates supported playbook semantics and sends tasks to a matching worker. For SSH execution it verifies the host identity, stages the worker for the execution identity, and cleans up temporary resources. Workers execute native modules on the target; ordinary operation needs no long-running target service. See the [architecture](docs/en/development/architecture.md) and [connection guide](docs/en/guides/connections.md).

## Features

- **Express deployments:** YAML inventory and playbooks, host/group variables, facts, templates, conditions, loops, registered results, retries and tags.
- **Structure and recover:** roles, imports, handlers, blocks, rescue and always; [deployment tutorial](docs/en/tutorials/deployment.md).
- **Control rollout:** linear and free strategies, forks, throttling, serial batches, delegation, async jobs and task selection, within their documented combinations.
- **Manage systems:** files and templates, users and groups, packages and services, HTTP endpoints, Git repositories and archives.
- **Operate securely:** SSH host-key verification, become, Ansible Vault, `no_log` output redaction, and explicitly authorized native executable extensions. `no_log` hides presentation; it does not erase registered values from memory.
- **Preview and distribute:** `--check` and `--diff` where supported by each module, plus checksummed offline bundles. Read the [safety guide](docs/en/guides/safety.md) for the exact behavior.

### Builtin modules

| Area | Modules |
|---|---|
| Commands | `command`, `shell` |
| Files and content | `copy`, `file`, `template`, `lineinfile`, `stat`, `unarchive` |
| Hosts and services | `user`, `group`, `service`, `systemd`, `package` |
| Network and source | `uri`, `get_url`, `wait_for`, `git` |
| Playbook controls | `setup`, `debug`, `assert`, `fail`, `set_fact`, `include_vars`, `meta`, `async_status` |

Supported parameters and check, diff and async behavior vary by module. The [module catalog](docs/en/reference/modules.md) is the authoritative reference.

## Install

Download `SHA256SUMS.release` and the archive for your **control machine** from [GitHub Releases](https://github.com/LeeXN/rustsible/releases). Choose `x86_64.tar.gz` for x86-64 or `aarch64.tar.gz` for ARM64. Each archive includes workers for both Linux target architectures.

```bash
arch=x86_64  # use aarch64 for an ARM64 control machine
sha256sum --ignore-missing -c SHA256SUMS.release
tar -xzf "$arch.tar.gz"
cd "$arch"
sha256sum -c SHA256SUMS
./rustsible build-info
```

Keep the controller and its `workers/` directory together. The controller, workers and native extensions must have matching build and protocol identities; do not mix a new release with old workers. Targets require POSIX `sh` and standard OS utilities, an SSH server for remote execution, and module-specific tools where applicable. For example, the operating system's DNF/Yum can itself require Python. See [installation and requirements](docs/en/tutorials/install.md).

### Build from source

In a Linux checkout with Rust and Cargo installed, the following builds the controller and a worker for the local architecture:

```bash
cargo build --workspace --all-features --locked --release
cargo run --release --locked -p rustsible-protocol --example worker_manifest -- \
  "$PWD/target/release/workers" "$(uname -m)=$PWD/target/release/rustsible-worker"
./target/release/rustsible --worker-dir "$PWD/target/release/workers" build-info
```

Source builds are useful for development; use the release bundle or build matching workers for every remote architecture in your inventory. Details: [build and package](docs/en/development/releasing.md).

## Quick start

From the extracted release directory, run the bundled local example in a new private temporary directory. It checks a deployment, applies it twice, and removes its own example files:

```bash
demo_root=$(mktemp -d)
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root" --check --diff
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
./rustsible playbook examples/quickstart/cleanup.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
rmdir "$demo_root"
```

The second apply should report `changed=0`. The [local tutorial](docs/en/tutorials/local.md) explains the generated files and check behavior.

### A remote playbook

For a disposable SSH target, create `inventory.yml` after replacing the example address, user, key and known-hosts path. Verify the target's SSH host key through a trusted channel first.

```yaml
all:
  children:
    web:
      hosts:
        node1:
          ansible_host: 192.0.2.10
      vars:
        ansible_user: deploy
        ansible_ssh_private_key_file: /secure/deploy-key
        rustsible_known_hosts_file: /secure/known_hosts
```

Save a playbook as `site.yml`. This example only manages a scratch directory on the target:

```yaml
- name: Configure a demo service
  hosts: web
  gather_facts: false
  tasks:
    - name: Create the demo directory
      ansible.builtin.file:
        path: /tmp/rustsible-demo
        state: directory
        mode: '0750'
    - name: Write configuration
      ansible.builtin.copy:
        content: "enabled=true\n"
        dest: /tmp/rustsible-demo/service.conf
        mode: '0640'
```

Preview and apply from the extracted release directory:

```bash
./rustsible playbook site.yml -i inventory.yml --list-hosts
./rustsible playbook site.yml -i inventory.yml --check --diff
./rustsible playbook site.yml -i inventory.yml
```

The [SSH tutorial](docs/en/tutorials/ssh.md) covers identities, become, and verification. The [CLI reference](docs/en/reference/cli.md) describes ad-hoc execution, Vault and collection commands.

## Performance

On 2026-12-01, a development build based on Rustsible 0.1.0 plus the then-uncommitted fixes was compared with Ansible Core 2.21.0 on three local Firecracker VMs. Each VM had **1 vCPU, 768 MiB RAM and Debian 13 x86_64**. The host was an Intel Xeon E5-2699 v3 (18 cores / 36 threads, approximately 30.2 GiB RAM) running Ubuntu 26.04.1. Both tools used the same hosts and three forks; Rustsible used a release controller and static musl worker, and Ansible used pipelining, connection reuse within each play and piped file transfer.

| Workload | Ansible median | Rustsible median | Ansible / Rustsible |
|---|---:|---:|---:|
| New process and SSH connections, one command | 1.415 s | 0.495 s | 2.86× |
| First apply, 13 tasks including a 4 MiB copy | 7.580 s | 0.970 s | 7.81× |
| Repeat the same 13 tasks | 7.195 s | 1.065 s | 6.76× |

These are four-trial wall-clock medians, with alternating tool order and a new connection per invocation. Results were checked on every node, including file hashes, modes and `changed=0` on repeat. VM boot and installation were excluded; caches were warm and the host was not CPU-isolated. This is a small local-VM benchmark, not a prediction for all workloads, networks or versions. See the [environment, method, reproduction steps and raw samples](docs/en/development/performance.md).

## Goals and compatibility

The project aims to make infrastructure automation convenient to distribute offline, dependable without target Python or a resident agent, and faster than Ansible on representative tasks. Success means supported playbooks make correct, repeatable changes and maintained benchmarks make performance claims verifiable.

Compatibility is a tested subset of Ansible Core 2.21. Rustsible does not provide a Galaxy Python module/plugin bridge, Windows or macOS targets, or all Ansible keywords and filters. Check/diff support is module-specific; global `--check` may stage a temporary worker. OS backends have different validation coverage, particularly on ARM. See the [support matrix](docs/en/reference/compatibility.md) before migrating a playbook.

## Documentation and development

- **Get started:** [installation](docs/en/tutorials/install.md), [local deployment](docs/en/tutorials/local.md), [SSH deployment](docs/en/tutorials/ssh.md), [roles and recovery](docs/en/tutorials/deployment.md).
- **Operate:** [inventory](docs/en/guides/inventory.md), [variables and templates](docs/en/guides/variables.md), [scheduling](docs/en/guides/scheduling.md), [Vault](docs/en/guides/vault.md), [troubleshooting](docs/en/guides/troubleshooting.md).
- **Reference:** [CLI](docs/en/reference/cli.md), [modules](docs/en/reference/modules.md), [configuration](docs/en/reference/configuration.md), [compatibility](docs/en/reference/compatibility.md).
- **Contribute:** [contribution checks](docs/en/development/contributing.md), [testing](docs/en/development/testing.md), [native extensions](docs/en/development/native-extensions.md), and the [complete handbook](docs/en/index.md).

Rustsible is distributed under the [MIT license](LICENSE).
