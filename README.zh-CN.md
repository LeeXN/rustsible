# Rustsible

[![CI](https://github.com/LeeXN/rustsible/actions/workflows/rust.yml/badge.svg)](https://github.com/LeeXN/rustsible/actions/workflows/rust.yml) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) · [使用与开发手册](docs/zh-CN/index.md) · [发布版本](https://github.com/LeeXN/rustsible/releases) · [兼容性](docs/zh-CN/reference/compatibility.md) · [参与贡献](docs/zh-CN/development/contributing.md)

**Rustsible 是使用 Rust 编写、借鉴 Ansible 设计的 Linux 自动化工具。** 它使用原生控制端和临时原生 worker，通过本地执行或 SSH 运行 playbook。目标机无需常驻 Agent，Rustsible 控制端和 worker 运行时均不需要 Python 或 curl。

Rustsible 面向希望通过小型离线包分发工具、不必在每台目标机安装语言运行时，并使用熟悉的声明式方式管理 Linux 的团队。项目实现了文档明确列出的 Ansible Core 2.21 子集，不能直接替代完整的 Ansible 生态。

## 项目概览

| | Rustsible |
|---|---|
| 控制端和目标机 | Linux x86_64 和 aarch64，支持范围见 [glibc/musl 环境说明](docs/zh-CN/reference/compatibility.md) |
| 连接方式 | 本地执行或 SSH，支持主机密钥校验和按需提权 |
| 运行方式 | Rust 控制端与临时 worker；无常驻 Agent，Rustsible 不依赖 Python/curl |
| 自动化能力 | Playbook、清单、变量、角色、handler、故障恢复、滚动执行、异步、Vault 和原生扩展 |
| 内置模块 | 25 个模块，覆盖命令、文件、系统管理、HTTP、Git 和归档 |
| 分发方式 | 离线控制端包，包含两种目标架构的 worker、文档和校验摘要 |

### 工作方式

```text
                     Rustsible controller
                   inventory + playbooks
                         /       \
                  local /         \ SSH
                       v           v
                 Linux target   Linux target(s)
                 native worker  temporary native workers
```

控制端选择主机、处理支持范围内的 playbook 语义，并将任务发送给匹配的 worker。通过 SSH 执行时，它会验证主机身份、为执行身份投放 worker，并清理临时资源。worker 在目标机原生执行模块，正常使用无需常驻服务。详见[架构说明](docs/zh-CN/development/architecture.md)和[连接指南](docs/zh-CN/guides/connections.md)。

## 主要功能

- **编排部署：**YAML 清单和 playbook、主机/组变量、facts、模板、条件、循环、结果注册、重试和标签。
- **组织任务与恢复：**角色、导入、handler、block、rescue 和 always；参见[部署教程](docs/zh-CN/tutorials/deployment.md)。
- **控制发布过程：**在文档所列组合内支持 linear/free 策略、fork、限流、serial 批次、委派、异步任务和任务选择。
- **管理系统：**文件与模板、用户与组、软件包与服务、HTTP 接口、Git 仓库和归档。
- **安全运维：**SSH 主机密钥校验、become、Ansible Vault、`no_log` 输出遮蔽，以及需显式授权的原生可执行扩展。`no_log` 隐藏展示内容，但不会从内存中清除 register 值。
- **预览与分发：**在各模块支持的范围内使用 `--check` 和 `--diff`，并可通过带校验摘要的离线包分发。具体行为见[安全指南](docs/zh-CN/guides/safety.md)。

### 内置模块

| 类别 | 模块 |
|---|---|
| 命令 | `command`、`shell` |
| 文件与内容 | `copy`、`file`、`template`、`lineinfile`、`stat`、`unarchive` |
| 主机与服务 | `user`、`group`、`service`、`systemd`、`package` |
| 网络与源码 | `uri`、`get_url`、`wait_for`、`git` |
| Playbook 控制 | `setup`、`debug`、`assert`、`fail`、`set_fact`、`include_vars`、`meta`、`async_status` |

各模块支持的参数以及 check、diff、async 行为不同，以[模块目录](docs/zh-CN/reference/modules.md)为准。

## 安装

从 [GitHub Releases](https://github.com/LeeXN/rustsible/releases) 下载 `SHA256SUMS.release` 和适用于**控制机**的压缩包：x86-64 选择 `x86_64.tar.gz`，ARM64 选择 `aarch64.tar.gz`。每个包均包含两种 Linux 目标架构的 worker。

```bash
arch=x86_64  # use aarch64 for an ARM64 control machine
sha256sum --ignore-missing -c SHA256SUMS.release
tar -xzf "$arch.tar.gz"
cd "$arch"
sha256sum -c SHA256SUMS
./rustsible build-info
```

请将控制端和 `workers/` 目录放在一起。控制端、worker 和原生扩展必须使用匹配的构建及协议标识；不要将新版本与旧 worker 混用。目标机需要 POSIX `sh` 和标准系统工具；远程执行需要 SSH 服务，部分模块还需要对应的系统工具。例如，操作系统的 DNF/Yum 自身可能依赖 Python。详见[安装和环境要求](docs/zh-CN/tutorials/install.md)。

### 从源码构建

在已安装 Rust 和 Cargo 的 Linux 源码目录中，以下命令构建控制端和本机架构的 worker：

```bash
cargo build --workspace --all-features --locked --release
cargo run --release --locked -p rustsible-protocol --example worker_manifest -- \
  "$PWD/target/release/workers" "$(uname -m)=$PWD/target/release/rustsible-worker"
./target/release/rustsible --worker-dir "$PWD/target/release/workers" build-info
```

源码构建适合开发；管理其他架构的远程主机时，请使用发布包，或为清单中的每种架构构建匹配的 worker。详见[构建与打包](docs/zh-CN/development/releasing.md)。

## 快速开始

在解压后的发布目录中，使用新建的私有临时目录运行内置本地示例。示例先预览，再执行两次，最后清理自己创建的文件：

```bash
demo_root=$(mktemp -d)
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root" --check --diff
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
./rustsible playbook examples/quickstart/playbook.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
./rustsible playbook examples/quickstart/cleanup.yml -i examples/quickstart/inventory.yml -e "demo_root=$demo_root"
rmdir "$demo_root"
```

第二次实际执行应报告 `changed=0`。[本地教程](docs/zh-CN/tutorials/local.md)说明生成的文件和 check 行为。

### 远程 playbook 示例

针对一次性 SSH 目标创建 `inventory.yml`，并替换示例地址、用户、密钥和 known-hosts 路径。请先通过可信渠道验证目标机 SSH 主机密钥。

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

将下面的 playbook 保存为 `site.yml`。示例仅管理目标机上的临时目录：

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

在解压后的发布目录中预览并执行：

```bash
./rustsible playbook site.yml -i inventory.yml --list-hosts
./rustsible playbook site.yml -i inventory.yml --check --diff
./rustsible playbook site.yml -i inventory.yml
```

[SSH 教程](docs/zh-CN/tutorials/ssh.md)介绍身份、become 和校验；[CLI 参考](docs/zh-CN/reference/cli.md)介绍 ad-hoc、Vault 和集合命令。

## 性能对比

2026-12-01，我们使用三台本地 Firecracker 虚机，将基于 Rustsible 0.1.0 加当时未提交修复的开发构建与 Ansible Core 2.21.0 进行对比。每台虚机配置 **1 vCPU、768 MiB 内存和 Debian 13 x86_64**；宿主机为 Intel Xeon E5-2699 v3（18 核 / 36 线程，约 30.2 GiB 内存），运行 Ubuntu 26.04.1。两者使用相同主机和 3 个 fork；Rustsible 使用 Release 控制端及静态 musl worker，Ansible 启用 pipelining、play 内连接复用和管道文件传输。

| 测试场景 | Ansible 中位耗时 | Rustsible 中位耗时 | Ansible / Rustsible |
|---|---:|---:|---:|
| 新进程、新 SSH 连接，执行 1 条命令 | 1.415 秒 | 0.495 秒 | 2.86 倍 |
| 首次执行 13 项任务，包含 4 MiB 文件复制 | 7.580 秒 | 0.970 秒 | 7.81 倍 |
| 重复执行同一组 13 项任务 | 7.195 秒 | 1.065 秒 | 6.76 倍 |

表中为 4 轮墙钟时间中位数，交替两种工具的先后顺序，每次调用均新建连接。每轮逐节点校验文件摘要、权限，以及重复执行 `changed=0`。计时不包含虚机启动和安装；缓存已预热，宿主机未做 CPU 隔离。这是一组小规模本地虚机测试，不能直接推断所有任务、网络或版本的性能。详见[环境、方法、复现步骤及原始样本](docs/zh-CN/development/performance.md)。

## 开发目标与兼容性

项目希望让基础设施自动化便于离线分发，无需目标机 Python 或常驻 Agent 即可可靠运行，并在有代表性的任务中优于 Ansible。最终成功标准是：支持范围内的 playbook 能正确、可重复地完成变更，持续维护的基准测试能够验证性能描述。

兼容目标是经过测试的 Ansible Core 2.21 子集。Rustsible 不提供 Galaxy Python 模块/插件桥接，不支持 Windows 或 macOS 目标机，也未实现全部 Ansible 关键字和过滤器。check/diff 支持取决于模块；全局 `--check` 仍可能投放临时 worker。不同系统后端的验证覆盖范围不同，尤其是 ARM。迁移 playbook 前请先阅读[支持矩阵](docs/zh-CN/reference/compatibility.md)。

## 文档与开发

- **开始使用：**[安装](docs/zh-CN/tutorials/install.md)、[本地部署](docs/zh-CN/tutorials/local.md)、[SSH 部署](docs/zh-CN/tutorials/ssh.md)、[角色与恢复](docs/zh-CN/tutorials/deployment.md)。
- **日常运维：**[清单](docs/zh-CN/guides/inventory.md)、[变量与模板](docs/zh-CN/guides/variables.md)、[任务调度](docs/zh-CN/guides/scheduling.md)、[Vault](docs/zh-CN/guides/vault.md)、[故障排查](docs/zh-CN/guides/troubleshooting.md)。
- **参考：**[CLI](docs/zh-CN/reference/cli.md)、[模块](docs/zh-CN/reference/modules.md)、[配置](docs/zh-CN/reference/configuration.md)、[兼容性](docs/zh-CN/reference/compatibility.md)。
- **参与贡献：**[贡献检查](docs/zh-CN/development/contributing.md)、[测试](docs/zh-CN/development/testing.md)、[原生扩展](docs/zh-CN/development/native-extensions.md)和[完整手册](docs/zh-CN/index.md)。

Rustsible 使用 [MIT 许可证](LICENSE)发布。
