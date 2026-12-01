[English / 简体中文](../../en/development/performance.md) · [Index / 目录](../index.md)

# Flintyard 性能基准

<a id="environment"></a>

## 环境与构建产物

测试于 2026-12-01 完成，使用 Flintyard 0.1.0-dev.3 和 Firecracker 1.17.0。宿主机为 Ubuntu 26.04.1、Linux 7.0.0-44-generic、x86_64，配备 Intel Xeon E5-2699 v3 2.30 GHz（18 核、36 线程）、系统报告的 31,687,264 KiB 内存及 ext4 存储。宿主机有其他负载，CPU 未做绑定或隔离。

三台一次性 Debian 13 x86_64 虚机各配置 1 vCPU、768 MiB 内存（客户机报告 733,272 KiB）、Linux 6.12.115+deb13.1-cloud-amd64 和约 2.8 GiB 的 ext4 根文件系统。镜像 ID 为 `sha256:a2474a958f1bed9e939b78e2f54001cb52d7936fb2ef89e8adb924a7a7d37a24`。控制端通过本地私有网络直连虚机，无 NAT。目标机提供 Python 3.13.5 供 Ansible 使用；Rustsible 没有使用它。

对照工具为 Ansible Core 2.21.0、控制端 Python 3.14.4 和 OpenSSH 10.2p1；Rustsible 0.1.0 使用 Release 控制端及经 strip 的静态 `x86_64-unknown-linux-musl` worker（6,635,808 字节），由 Rust 1.100.0 构建。控制端与 worker 来自同一工作区：以提交 `428210ec85539fbca309d3b9cd5787e0f6de5895` 为基础，包含未提交修改。[记录](../../../examples/flintyard/results/2026-12-01.json)包含全部 24 个样本、源码差异与二进制摘要、任务摘要和配置。摘要可标识被测差异，但本身不包含重建该工作区所需的修改内容。

<a id="method"></a>

## 任务与计时方法

两种工具在相同三台虚机上运行相同的[单命令 play](../../../examples/flintyard/cold.yml)和 [13 项任务的 play](../../../examples/flintyard/mixed.yml)，使用 3 个 fork、`strategy: linear`，关闭 facts 收集。混合任务创建目录、写小文件、修改一行、渲染模板、复制 4 MiB 随机文件、检查文件元数据及 SHA-1，并执行 6 条只读命令。首次执行使用新目录；重复执行沿用该工具本轮生成的文件。

正式测量前，每种工具各执行一次单命令预热；更早的预跑也已预热虚机。正式测量共 4 轮，交替两种工具的先后顺序。每次计时都启动新进程并建立新 SSH 连接。Ansible 启用 OpenSSH `ControlMaster=auto`、`ControlPersist=60s`、pipelining 和 `transfer_method=piped`，每次调用使用独立的控制 socket 目录，可在 play 内复用连接。Rustsible 在每次调用时上传 worker，并在 play 内复用。两者使用相同清单、SSH 密钥、经验证的主机密钥及生成的文件。

使用 `/usr/bin/time` 记录墙钟耗时，精度为 0.01 秒，包含控制端启动、连接建立、Rustsible worker 上传和清理以及全部任务执行。不包含虚机启动、安装、构建、生成文件、创建远程根目录、计时后的结果校验和清理。文件系统及操作系统缓存已预热，且未受控；这是新进程和新连接测试，并非冷缓存测试。

每次调用都必须在三台主机上成功。首次执行每台主机报告 5 项变更，重复执行报告 0 项变更。每轮结束后，脚本逐节点比较 4 个输出文件的 SHA-256，以及这些文件和所在目录的权限，全部一致。这验证了本次观察到的输出，不代表所有模块特性均已等价。

<a id="results"></a>

## 结果

单位为秒；4 个样本的中位数取中间两个值的平均。耗时比为 Ansible 中位数除以 Rustsible 中位数。

| 测试场景 | Ansible 中位数（范围） | Rustsible 中位数（范围） | 耗时比 |
|---|---:|---:|---:|
| 单命令，新进程与新连接 | 1.415（1.31–1.45） | 0.495（0.46–0.52） | 2.86 倍 |
| 首次执行 13 项任务 | 7.580（7.34–7.83） | 0.970（0.95–1.01） | 7.81 倍 |
| 幂等重复执行 13 项任务 | 7.195（7.14–7.42） | 1.065（1.04–1.10） | 6.76 倍 |

样本量较小，宿主机未隔离，目标是本地微虚机。结果不能直接推断广域网、其他任务、更大规模清单、不同硬件，或在多次独立调用间一直复用 Ansible 连接的表现。对比前请查看[机器可读的原始记录](../../../examples/flintyard/results/2026-12-01.json)。

<a id="reproduce"></a>

## 复现

准备 Linux 源码目录、Git、Bash、OpenSSH、`jq`、`/usr/bin/time`、标准摘要工具、匹配的 Rustsible 控制端和 worker 包，以及 Ansible Core 2.21.0。Python 是 Ansible 对照测试在控制端和目标机上的依赖，并不是 Rustsible 的依赖。目标镜像还需具备 SSH、`dd`、`/usr/bin/true`、play 所需的标准工具，以及能写入 `/tmp` 的用户。按[安装指南](../tutorials/install.md)构建或获取匹配的 Rustsible 产物；如需接近本次测试，请使用 Release 控制端和静态 x86_64 musl worker。

提供的 [Flintyard 环境模板](../../../examples/flintyard/environment.example.json)配置了三台 1 vCPU、768 MiB 节点。先将合适的 Debian x86_64 镜像导入所选 Flintyard 状态目录，再创建私有工作目录与密钥：

```bash
work_dir=$(mktemp -d)
cp examples/flintyard/environment.example.json "$work_dir/environment.json"
ssh-keygen -q -t ed25519 -N '' -f "$work_dir/id_ed25519"
```

将 `environment.json` 中所有 `REPLACE_WITH_IMPORTED_IMAGE_ID` 替换为镜像 ID。镜像需能为预期的 SSH 用户配置公钥。将示例 Flintyard 二进制和状态目录调整为实际路径，再启动并查看地址：

```bash
sudo /opt/flintyard/bin/flintyard up --state-dir /var/lib/flintyard-bench \
  --file "$work_dir/environment.json" -o json > "$work_dir/up.json"
jq -r '.data.nodes[] | [.name, .access.host, .access.port] | @tsv' "$work_dir/up.json"
```

通过可信渠道获取各虚机的 SSH 主机密钥，核对指纹后保存到 `"$work_dir/known_hosts"`。在隔离环境中安装 Ansible，填写匹配的 Rustsible 二进制及 worker 包路径，并将下方地址和 SSH 用户替换为实际值。请使用一次性虚机：脚本会写入唯一的 `/tmp/rustsible-benchmark-*` 目录并在结束后删除。脚本还需要 Git 记录源码标识。

```bash
python3 -m venv "$work_dir/ansible"
"$work_dir/ansible/bin/pip" install 'ansible-core==2.21.0'
BENCH_TRIALS=4 BENCH_FORKS=3 BENCH_USER=devops \
  examples/flintyard/run.sh "$work_dir/ansible/bin/ansible-playbook" \
  /path/to/rustsible /path/to/workers "$work_dir/id_ed25519" \
  "$work_dir/known_hosts" "$work_dir/results" 10.240.0.10 10.240.0.11 10.240.0.12
```

输出包含日志、样本、摘要和运行元数据。`BENCH_PORT` 默认为 22。保存结果后，使用相同的 Flintyard 状态目录和模板中的环境名清理测试环境；`down --purge` 会销毁该环境的可写磁盘：

```bash
sudo /opt/flintyard/bin/flintyard down --state-dir /var/lib/flintyard-bench --purge rustsible-bench
```
