use par_term::config::scripting::ScriptConfig;
use par_term::config::{AutomationConfig, Config, RestartPolicy};
use std::collections::HashMap;

#[test]
fn test_default_config_has_empty_scripts() {
    let config = Config::default();
    assert!(config.automation.scripts.is_empty());
}

#[test]
fn test_script_config_yaml_roundtrip() {
    let mut env_vars = HashMap::new();
    env_vars.insert("FOO".to_string(), "bar".to_string());
    env_vars.insert("BAZ".to_string(), "qux".to_string());

    let script = ScriptConfig {
        name: "my-observer".to_string(),
        enabled: true,
        script_path: "/usr/local/bin/my-script.py".to_string(),
        args: vec!["--verbose".to_string(), "--mode=watch".to_string()],
        auto_start: true,
        restart_policy: RestartPolicy::OnFailure,
        restart_delay_ms: 5000,
        subscriptions: vec!["output".to_string(), "title_change".to_string()],
        env_vars,
        allow_write_text: false,
        prompt_before_write_text: true,
        allow_run_command: false,
        allow_change_config: false,
        write_text_rate_limit: 0,
        run_command_rate_limit: 0,
    };

    let yaml = par_term_config::yaml::to_string(&script).unwrap();
    let deserialized: ScriptConfig = par_term_config::yaml::from_str(&yaml).unwrap();
    assert_eq!(script, deserialized);
}

#[test]
fn test_script_config_defaults_minimal_yaml() {
    // Only name and script_path are required; everything else should use defaults
    let yaml = r#"
name: test-script
script_path: /bin/my-script
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert_eq!(script.name, "test-script");
    assert_eq!(script.script_path, "/bin/my-script");
    assert!(script.enabled); // defaults to true
    assert!(script.args.is_empty());
    assert!(!script.auto_start); // defaults to false
    assert_eq!(script.restart_policy, RestartPolicy::Never); // defaults to Never
    assert_eq!(script.restart_delay_ms, 0); // defaults to 0
    assert!(script.subscriptions.is_empty());
    assert!(script.env_vars.is_empty());
    assert!(script.prompt_before_write_text); // defaults to true
}

#[test]
fn test_write_text_confirmation_is_on_for_existing_opt_ins() {
    // SEC-013: a config written before the field existed keeps its granted
    // capability, and gains the confirmation dialog rather than a silent write.
    let yaml = r#"
name: writer
script_path: /bin/writer
allow_write_text: true
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(script.allow_write_text);
    assert!(script.prompt_before_write_text);
}

#[test]
fn test_write_text_confirmation_can_be_disabled() {
    let yaml = r#"
name: writer
script_path: /bin/writer
allow_write_text: true
prompt_before_write_text: false
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(!script.prompt_before_write_text);
}

#[test]
fn test_script_config_enabled_defaults_to_true() {
    let yaml = r#"
name: test
script_path: /bin/test
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(script.enabled);
}

#[test]
fn test_script_config_can_be_disabled() {
    let yaml = r#"
name: test
script_path: /bin/test
enabled: false
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(!script.enabled);
}

#[test]
fn test_script_config_with_subscriptions() {
    let yaml = r#"
name: filtered-observer
script_path: /bin/observer
subscriptions:
  - output
  - bell
  - title_change
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert_eq!(
        script.subscriptions,
        vec![
            "output".to_string(),
            "bell".to_string(),
            "title_change".to_string()
        ]
    );
}

#[test]
fn test_script_config_with_env_vars() {
    let yaml = r#"
name: env-test
script_path: /bin/env-script
env_vars:
  API_KEY: test_key_placeholder_for_parsing
  DEBUG: "true"
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert_eq!(
        script.env_vars.get("API_KEY").unwrap(),
        "test_key_placeholder_for_parsing"
    );
    assert_eq!(script.env_vars.get("DEBUG").unwrap(), "true");
    assert_eq!(script.env_vars.len(), 2);
}

#[test]
fn test_config_with_scripts_yaml_roundtrip() {
    let config = Config {
        automation: AutomationConfig {
            scripts: vec![ScriptConfig {
                name: "logger".to_string(),
                enabled: true,
                script_path: "/usr/local/bin/logger.py".to_string(),
                args: vec!["--output".to_string(), "/tmp/log.txt".to_string()],
                auto_start: true,
                restart_policy: RestartPolicy::Always,
                restart_delay_ms: 1000,
                subscriptions: vec!["output".to_string()],
                env_vars: HashMap::new(),
                allow_write_text: false,
                prompt_before_write_text: true,
                allow_run_command: false,
                allow_change_config: false,
                write_text_rate_limit: 0,
                run_command_rate_limit: 0,
            }],
            ..Default::default()
        },
        ..Config::default()
    };

    let yaml = par_term_config::yaml::to_string(&config).unwrap();
    let deserialized: Config = par_term_config::yaml::from_str(&yaml).unwrap();
    assert_eq!(config.automation.scripts, deserialized.automation.scripts);
}

#[test]
fn test_script_config_all_restart_policies() {
    for (yaml_val, expected) in [
        ("never", RestartPolicy::Never),
        ("always", RestartPolicy::Always),
        ("on_failure", RestartPolicy::OnFailure),
    ] {
        let yaml = format!(
            r#"
name: test
script_path: /bin/test
restart_policy: {}
"#,
            yaml_val
        );
        let script: ScriptConfig = par_term_config::yaml::from_str(&yaml).unwrap();
        assert_eq!(
            script.restart_policy, expected,
            "Failed for restart_policy: {}",
            yaml_val
        );
    }
}

// ── Permission field tests ───────────────────────────────────────────────────

#[test]
fn test_script_config_permission_flags_default_to_false() {
    let yaml = r#"
name: test
script_path: /bin/test
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(
        !script.allow_write_text,
        "allow_write_text should default to false"
    );
    assert!(
        !script.allow_run_command,
        "allow_run_command should default to false"
    );
    assert!(
        !script.allow_change_config,
        "allow_change_config should default to false"
    );
    assert_eq!(
        script.write_text_rate_limit, 0,
        "write_text_rate_limit should default to 0"
    );
    assert_eq!(
        script.run_command_rate_limit, 0,
        "run_command_rate_limit should default to 0"
    );
}

#[test]
fn test_script_config_permission_flags_can_be_enabled() {
    let yaml = r#"
name: test
script_path: /bin/test
allow_write_text: true
allow_run_command: true
allow_change_config: true
write_text_rate_limit: 20
run_command_rate_limit: 5
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    assert!(script.allow_write_text);
    assert!(script.allow_run_command);
    assert!(script.allow_change_config);
    assert_eq!(script.write_text_rate_limit, 20);
    assert_eq!(script.run_command_rate_limit, 5);
}

#[test]
fn test_script_config_permission_flags_yaml_roundtrip() {
    let yaml = r#"
name: test
script_path: /bin/test
allow_write_text: true
allow_run_command: false
allow_change_config: true
write_text_rate_limit: 15
run_command_rate_limit: 2
"#;
    let script: ScriptConfig = par_term_config::yaml::from_str(yaml).unwrap();
    let back = par_term_config::yaml::to_string(&script).unwrap();
    let deserialized: ScriptConfig = par_term_config::yaml::from_str(&back).unwrap();
    assert_eq!(script, deserialized);
}
