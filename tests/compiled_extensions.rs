mod support;
use anyhow::Result;
use rustsible::{
    extensions::{compiled::*, Registry},
    inventory::{parse as parse_inventory, Host},
    modules::ModuleResult,
    playbook::{ExecutionOptions, Strategy},
    ssh::{
        config::ConnectionConfig,
        connection::{Connection, LocalConnection, SshConnection, WorkerConnection},
    },
};
use rustsible_protocol::extension::{Call, Capabilities, Definition, Kind};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
static EVENTS: Mutex<Vec<Completion>> = Mutex::new(Vec::new());
static CONNECTED: AtomicUsize = AtomicUsize::new(0);
static ELEVATED: AtomicUsize = AtomicUsize::new(0);
struct Local(LocalConnection);
impl SshConnection for Local {
    fn is_local(&self) -> bool {
        true
    }
    fn execute_command(&self, command: &str) -> Result<(i32, String, String)> {
        self.0.execute_command(command)
    }
    fn execute_command_with_input(
        &self,
        command: &str,
        input: &[u8],
    ) -> Result<(i32, String, String)> {
        self.0.execute_command_with_input(command, input)
    }
}
impl WorkerConnection for Local {
    fn start_worker(&self, command: &str) -> Result<rustsible::worker::transport::Session> {
        rustsible::worker::transport::Session::local(command)
    }
}
fn connect(_: &ConnectionConfig) -> Result<Connection> {
    CONNECTED.fetch_add(1, Ordering::SeqCst);
    let mut host = Host::new("localhost");
    host.set_variable("ansible_connection", "local");
    Ok(Connection::Compiled(Box::new(Local(LocalConnection::new(
        &host,
    )?))))
}
fn elevate(_: &ConnectionConfig, bootstrap: &str) -> Result<Bootstrap> {
    // The fixture selects the current UID; production providers must enforce
    // their requested identity, which is checked by the worker handshake.
    ELEVATED.fetch_add(1, Ordering::SeqCst);
    Ok(Bootstrap {
        command: bootstrap.into(),
        input: Default::default(),
    })
}
fn action(_: &Call, vars: &HashMap<String, serde_yaml::Value>) -> Result<ModuleResult> {
    assert!(vars.contains_key("inventory_hostname"));
    Ok(ModuleResult {
        msg: "private-action-output".into(),
        ..Default::default()
    })
}

fn fact_action(call: &Call, _: &HashMap<String, serde_yaml::Value>) -> Result<ModuleResult> {
    if call.name == "linked.example.mixed" {
        return Ok(ModuleResult {
            failed: true,
            skipped: true,
            ..Default::default()
        });
    }
    let facts = if call.name == "linked.example.invalid" {
        serde_yaml::Value::String("invalid-facts".into())
    } else {
        assert!(call.no_log, "private flag must reach the compiled action");
        serde_yaml::to_value(serde_json::json!({"custom":call.args["value"]}))?
    };
    Ok(ModuleResult {
        values: HashMap::from([("ansible_facts".into(), facts)]),
        ..Default::default()
    })
}

#[test]
fn compiled_facts_work_in_tasks_and_loops_and_bad_facts_enter_rescue() -> Result<()> {
    use rustsible_protocol::extension::{Parameter, ParameterType};
    let temporary = tempfile::tempdir()?;
    let inventory_path = temporary.path().join("inventory");
    let playbook = temporary.path().join("play.yml");
    fs::write(&inventory_path, "localhost ansible_connection=local\n")?;
    fs::write(
        &playbook,
        r#"- hosts: all
  gather_facts: false
  tasks:
    - linked.example.facts: {value: 7}
      no_log: true
    - assert: {that: 'ansible_facts.custom == 7'}
    - linked.example.facts: {value: '{{ item }}'}
      loop: [8, 9]
      no_log: true
    - assert: {that: 'ansible_facts.custom == 9'}
    - block:
        - linked.example.invalid: {}
      rescue:
        - set_fact: {rescued_invalid_facts: true}
    - assert: {that: rescued_invalid_facts}
    - linked.example.mixed: {}
      loop: [one]
      ignore_errors: true
      register: mixed
    - assert: {that: "mixed.msg == 'ok=0 changed=0 failed=1 skipped=1 iterations=1'"}
"#,
    )?;
    let action = |name: &'static str, with_value: bool| {
        let mut parameters = BTreeMap::new();
        if with_value {
            parameters.insert(
                "value".into(),
                Parameter {
                    kind: ParameterType::Integer,
                    required: true,
                },
            );
        }
        (
            name,
            Arc::new(Action {
                definition: Definition {
                    name: name.into(),
                    kind: Kind::Module,
                    capabilities: Capabilities {
                        check: true,
                        diff: false,
                        asynchronous: false,
                        mutates: false,
                    },
                    parameters,
                },
                execute: fact_action as ActionHandler,
            }),
        )
    };
    let registry = Registry::new(&[], temporary.path())?.with_compiled(Components {
        actions: BTreeMap::from([
            action("linked.example.facts", true),
            action("linked.example.invalid", false),
            action("linked.example.mixed", false),
        ]),
        ..Default::default()
    })?;
    let guard = registry.enter();
    let inventory = parse_inventory(inventory_path.to_str().unwrap())?;
    drop(guard);
    let options = ExecutionOptions {
        extensions: registry,
        ..Default::default()
    };
    rustsible::playbook::execute_with_options(playbook.to_str().unwrap(), &inventory, &options)?;
    Ok(())
}
fn reverse(hosts: &[Host]) -> Result<Vec<usize>> {
    Ok((0..hosts.len()).rev().collect())
}
fn bad_order(_: &[Host]) -> Result<Vec<usize>> {
    Ok(vec![0, 0])
}
fn record(event: &Completion) {
    EVENTS.lock().unwrap().push(event.clone());
}
fn components(order: fn(&[Host]) -> Result<Vec<usize>>) -> Components {
    Components {
        actions: BTreeMap::from([(
            "linked.example.action",
            Arc::new(Action {
                definition: Definition {
                    name: "linked.example.action".into(),
                    kind: Kind::Module,
                    capabilities: Capabilities {
                        check: true,
                        diff: false,
                        asynchronous: false,
                        mutates: false,
                    },
                    parameters: Default::default(),
                },
                execute: action,
            }),
        )]),
        connections: BTreeMap::from([("linked.example.local", connect as ConnectionFactory)]),
        become_providers: BTreeMap::from([("linked.example.identity", elevate as BecomeHandler)]),
        strategies: BTreeMap::from([(
            "linked.example.reverse",
            Scheduling {
                engine: Strategy::Linear,
                order,
            },
        )]),
        callbacks: vec![record],
    }
}
#[test]
fn linked_components_run_through_the_real_playbook_worker_and_reporting_paths() -> Result<()> {
    let temporary = tempfile::tempdir()?;
    let inventory = temporary.path().join("inventory.yml");
    let playbook = temporary.path().join("play.yml");
    let output = temporary.path().join("result");
    let user = std::env::var("USER").unwrap_or_else(|_| "root".into());
    fs::write(&inventory, format!("all:\n  hosts:\n    first: {{}}\n    second: {{}}\n  vars:\n    ansible_connection: ' LINKED.EXAMPLE.LOCAL '\n    ansible_become: true\n    ansible_become_method: linked.example.identity\n    ansible_become_user: {user}\n"))?;
    fs::write(&playbook, format!("- hosts: all\n  gather_facts: false\n  strategy: linked.example.reverse\n  serial: 1\n  tasks:\n    - linked.example.action: {{}}\n      no_log: true\n    - copy:\n        content: '{{{{ inventory_hostname }}}}'\n        dest: {}\n", output.display()))?;
    let registry = Registry::new(&[], temporary.path())?.with_compiled(components(reverse))?;
    let scope = registry.enter();
    let inventory = parse_inventory(inventory.to_str().unwrap())?;
    drop(scope);
    let mut options = ExecutionOptions {
        extensions: registry,
        worker_dir: Some(support::worker_bundle()),
        forks: 1,
        check_mode: true,
        ..Default::default()
    };
    rustsible::playbook::execute_with_options(playbook.to_str().unwrap(), &inventory, &options)?;
    assert!(!output.exists());
    options.check_mode = false;
    rustsible::playbook::execute_with_options(playbook.to_str().unwrap(), &inventory, &options)?;
    assert_eq!(fs::read_to_string(&output)?, "first");
    assert_eq!(CONNECTED.load(Ordering::SeqCst), 4);
    assert_eq!(ELEVATED.load(Ordering::SeqCst), 4);
    let events = EVENTS.lock().unwrap().clone();
    assert_eq!(events.len(), 8);
    assert_eq!(events[0].host, "second");
    assert_eq!(events[2].host, "first");
    assert!(events[..4].iter().all(|event| event.check));
    assert!(!format!("{events:?}").contains("private-action-output"));
    options.extensions =
        Registry::new(&[], temporary.path())?.with_compiled(components(bad_order))?;
    assert!(rustsible::playbook::execute_with_options(
        playbook.to_str().unwrap(),
        &inventory,
        &options
    )
    .is_err());
    assert_eq!(fs::read_to_string(output)?, "first");
    Ok(())
}
