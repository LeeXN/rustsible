//! Optional real multi-node regression. Set RUSTSIBLE_VM_INVENTORY and
//! RUSTSIBLE_VM_WORKER_DIR to two disposable, Python-free SSH test nodes and a
//! worker bundle for their architecture. The ordinary test suite needs none.
use anyhow::{bail, Context, Result};
use std::{fs, path::Path, process::Command};

fn run(inventory: &Path, workers: &Path, playbook: &Path) -> Result<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustsible"))
        .arg("--worker-dir")
        .arg(workers)
        .arg("playbook")
        .arg(playbook)
        .arg("-i")
        .arg(inventory)
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        bail!(
            "multi-node regression failed:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(stdout)
}

#[test]
fn real_ssh_nodes_work_without_python_and_remain_idempotent() -> Result<()> {
    let (Some(inventory), Some(workers)) = (
        std::env::var_os("RUSTSIBLE_VM_INVENTORY"),
        std::env::var_os("RUSTSIBLE_VM_WORKER_DIR"),
    ) else {
        eprintln!("Set RUSTSIBLE_VM_INVENTORY and RUSTSIBLE_VM_WORKER_DIR for real SSH nodes");
        return Ok(());
    };
    let inventory = Path::new(&inventory);
    let workers = Path::new(&workers);
    let temporary = tempfile::tempdir()?;
    let playbook = temporary.path().join("play.yml");
    let lab = format!("/tmp/rustsible-multinode-{}", std::process::id());
    let text = r#"- hosts: all
  gather_facts: false
  vars:
    label: outer
  tasks:
    - file: {path: LAB, state: directory, mode: '0700'}
    - command:
        argv: [/bin/sh, -c, '! command -v python && ! command -v python3']
      changed_when: false
    - file: {path: LAB/limited/nested, state: directory, mode: '0500'}
    - stat: {path: LAB/limited/nested}
      register: directory_stat
    - assert: {that: "directory_stat.stat.mode == '0500'"}
    - file: {path: LAB/limited, state: directory, mode: '0700'}
    - template:
        content: '{{ label }}'
        dest: LAB/template
        vars: {label: inner}
    - command: {argv: [/bin/cat, LAB/template]}
      register: template_output
      changed_when: false
    - assert: {that: "template_output.stdout == 'inner'"}
    - shell: {cmd: "head -c 1048576 /dev/zero | tr '\\000' x"}
      register: large_output
      changed_when: false
      no_log: true
    - assert: {that: '(large_output.stdout | length) == 1048576'}
"#
    .replace("LAB", &lab);
    fs::write(&playbook, text)?;
    run(inventory, workers, &playbook)?;
    let second = run(inventory, workers, &playbook)?;
    let recaps = second
        .lines()
        .filter(|line| {
            line.contains("changed=0")
                && line.contains("failed=0")
                && line.contains("unreachable=0")
        })
        .count();
    if recaps < 2 {
        bail!("Expected two idempotent successful hosts:\n{second}");
    }
    fs::write(&playbook, format!("- hosts: all\n  gather_facts: false\n  tasks:\n    - file: {{path: {lab}, state: absent}}\n"))?;
    run(inventory, workers, &playbook).context("Cannot remove multi-node test data")?;
    Ok(())
}

#[test]
fn real_ssh_early_exit_preserves_failure_and_rejects_partial_success() -> Result<()> {
    let Some(inventory) = std::env::var_os("RUSTSIBLE_VM_INVENTORY") else {
        eprintln!("Set RUSTSIBLE_VM_INVENTORY for real SSH nodes");
        return Ok(());
    };
    let inventory = rustsible::inventory::parse(
        Path::new(&inventory)
            .to_str()
            .context("Inventory path must be UTF-8")?,
    )?;
    let input = vec![b'x'; 8 * 1024 * 1024];
    for name in ["node1", "node2"] {
        let mut host = inventory
            .hosts
            .get(name)
            .with_context(|| format!("Missing test host {name}"))?
            .clone();
        host.set_variable("rustsible_command_timeout", "15");
        let connection = rustsible::ssh::connection::Connection::connect(&host)?;
        let (rc, _, stderr) = connection
            .as_connection()
            .execute_command_with_input("printf early-failure >&2; exit 17", &input)?;
        assert_eq!(rc, 17);
        assert!(stderr.contains("early-failure"));
        assert!(connection
            .as_connection()
            .execute_command_with_input("exit 0", &input)
            .is_err());
    }
    Ok(())
}
