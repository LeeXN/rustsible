[English / 简体中文](../zh-CN/index.md) · [Index / 目录](index.md)

# Rustsible handbook

Start with installation and the local tutorial. Guides explain tasks; references define the supported interface; development covers extension authors and contributors. Module pages contain complete task examples and parameter constraints.

<a id="tutorials"></a>

## tutorials

- [A deployment with roles and recovery](tutorials/deployment.md)
- [Install and verify](tutorials/install.md)
- [Your first local deployment](tutorials/local.md)
- [Deploy through SSH](tutorials/ssh.md)

<a id="guides"></a>

## guides

- [Native background jobs](guides/async.md)
- [Install and use native collections](guides/collections.md)
- [Connections, credentials and become](guides/connections.md)
- [Files, downloads and HTTP](guides/files-network.md)
- [Inventory and host selection](guides/inventory.md)
- [Imports, roles and failure recovery](guides/roles.md)
- [Safety and sensitive data](guides/safety.md)
- [Rolling and delegated execution](guides/scheduling.md)
- [Task controls and selection](guides/tasks.md)
- [Troubleshooting by failure boundary](guides/troubleshooting.md)
- [Variables, templates and facts](guides/variables.md)
- [Encrypted configuration](guides/vault.md)

<a id="reference"></a>

## reference

- [Command line reference](reference/cli.md)
- [Supported scope and differences](reference/compatibility.md)
- [Configuration and environment](reference/configuration.md)
- [Native executable extension API v1](reference/extension-protocol.md)
- [Facts and target information](reference/facts.md)
- [Playbook keywords](reference/keywords.md)
- [Builtin module catalog](reference/modules.md)
- [Results, registers and failures](reference/results.md)
- [Variable sources and precedence](reference/variables.md)

<a id="development"></a>

## development

- [Architecture and request lifecycle](development/architecture.md)
- [Contributing changes](development/contributing.md)
- [Compile-time Rust interfaces](development/embedding.md)
- [Author native extensions](development/native-extensions.md)
- [Flintyard performance benchmark](development/performance.md)
- [Build and verify offline packages](development/releasing.md)
- [Testing and acceptance](development/testing.md)
- [Delivery and validation records](development/validation-status.md)
