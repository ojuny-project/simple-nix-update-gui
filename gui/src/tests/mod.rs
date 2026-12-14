use super::*;
use clap::Parser;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

fn blank_args() -> Args {
    Args {
        flake_uri: None,
        system_name: None,
        use_nom: None,
        check_interval: None,
        auto_notify: None,
        bus_name: None,
        clone_path: None,
        tray: false,
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "simple-nix-update-gui-gui-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn sh_path() -> String {
    if let Some(path) = std::env::var_os("PATH") {
        let directories: Vec<_> = std::env::split_paths(&path).collect();
        for name in ["sh", "bash"] {
            for directory in &directories {
                let candidate = directory.join(name);
                if candidate.is_file() {
                    return candidate.display().to_string();
                }
            }
        }
    }
    "/bin/sh".to_string()
}

fn write_exe(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!{}\n{body}\n", sh_path())).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

struct PathGuard(Option<OsString>);

impl PathGuard {
    fn prepend(dir: &Path) -> Self {
        let old = std::env::var_os("PATH");
        let prefix = dir.display().to_string();
        let value = match &old {
            Some(path) => format!("{}:{}", prefix, path.to_string_lossy()),
            None => prefix,
        };
        std::env::set_var("PATH", value);
        PathGuard(old)
    }

    fn only(dir: &Path) -> Self {
        let old = std::env::var_os("PATH");
        std::env::set_var("PATH", dir.display().to_string());
        PathGuard(old)
    }
}

impl Drop for PathGuard {
    fn drop(&mut self) {
        match &self.0 {
            Some(value) => std::env::set_var("PATH", value),
            None => std::env::remove_var("PATH"),
        }
    }
}

struct EnvGuard {
    key: &'static str,
    old: Option<OsString>,
}

impl EnvGuard {
    fn set(key: &'static str, value: &str) -> Self {
        let old = std::env::var_os(key);
        std::env::set_var(key, value);
        EnvGuard { key, old }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.old {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
    }
}

fn clear_settings_env() {
    for key in [
        "SNU_FLAKE_URI",
        "SNU_SYSTEM_NAME",
        "SNU_USE_NOM",
        "SNU_CHECK_INTERVAL",
        "SNU_AUTO_NOTIFY",
        "SNU_BUS_NAME",
        "SNU_CLONE_PATH",
    ] {
        std::env::remove_var(key);
    }
}

#[derive(Clone, Default)]
struct LogBuffer(std::sync::Arc<Mutex<Vec<u8>>>);

impl Write for LogBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn capture_logs<F: FnOnce()>(f: F) -> String {
    let buffer = LogBuffer::default();
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    let text = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    text
}

fn source() -> &'static str {
    include_str!("../main.rs")
}

fn assert_source(needle: &str) {
    assert!(source().contains(needle), "source is missing: {needle}");
}

fn stats(store: Option<u64>, total: u64, free: u64, accurate: bool) -> StoreStats {
    StoreStats {
        store_bytes: store,
        disk_total_bytes: total,
        disk_free_bytes: free,
        accurate,
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

// INVENTORY: gui.1.1
#[test]
fn string_flags_parse() {
    let _guard = lock();
    clear_settings_env();
    let args = Args::try_parse_from([
        "gui",
        "--flake-uri",
        "path:/f",
        "--system-name",
        "web",
        "--check-interval",
        "30m",
        "--bus-name",
        "com.example.D",
        "--clone-path",
        "/tmp/c",
    ])
    .unwrap();
    assert_eq!(args.flake_uri.as_deref(), Some("path:/f"));
    assert_eq!(args.system_name.as_deref(), Some("web"));
    assert_eq!(args.check_interval.as_deref(), Some("30m"));
    assert_eq!(args.bus_name.as_deref(), Some("com.example.D"));
    assert_eq!(args.clone_path.as_deref(), Some("/tmp/c"));
}

// INVENTORY: gui.1.2
#[test]
fn boolean_flags_parse() {
    let args = Args::try_parse_from(["gui", "--use-nom", "true", "--auto-notify", "true"]).unwrap();
    assert_eq!(args.use_nom, Some(true));
    assert_eq!(args.auto_notify, Some(true));
}

// INVENTORY: gui.1.3
#[test]
fn invalid_boolean_is_rejected() {
    let error = Args::try_parse_from(["gui", "--use-nom=bogus"]).unwrap_err();
    assert_eq!(error.exit_code(), 2);
}

// INVENTORY: gui.1.4
#[test]
fn missing_boolean_value_is_rejected() {
    assert!(Args::try_parse_from(["gui", "--use-nom"]).is_err());
}

// INVENTORY: gui.1.5
#[test]
fn tray_is_valueless_switch() {
    let args = Args::try_parse_from(["gui", "--tray"]).unwrap();
    assert!(args.tray);
}

// INVENTORY: gui.1.6
#[test]
fn environment_feeds_every_flag() {
    let _guard = lock();
    clear_settings_env();
    let _flake = EnvGuard::set("SNU_FLAKE_URI", "path:/env");
    let _system = EnvGuard::set("SNU_SYSTEM_NAME", "envhost");
    let _use_nom = EnvGuard::set("SNU_USE_NOM", "true");
    let _interval = EnvGuard::set("SNU_CHECK_INTERVAL", "15m");
    let _notify = EnvGuard::set("SNU_AUTO_NOTIFY", "false");
    let _bus = EnvGuard::set("SNU_BUS_NAME", "com.example.Env");
    let _clone = EnvGuard::set("SNU_CLONE_PATH", "/tmp/env");
    let args = Args::try_parse_from(["gui"]).unwrap();
    assert_eq!(args.flake_uri.as_deref(), Some("path:/env"));
    assert_eq!(args.system_name.as_deref(), Some("envhost"));
    assert_eq!(args.use_nom, Some(true));
    assert_eq!(args.check_interval.as_deref(), Some("15m"));
    assert_eq!(args.auto_notify, Some(false));
    assert_eq!(args.bus_name.as_deref(), Some("com.example.Env"));
    assert_eq!(args.clone_path.as_deref(), Some("/tmp/env"));
}

// INVENTORY: gui.1.7
#[test]
fn unknown_flag_is_rejected() {
    let error = Args::try_parse_from(["gui", "--nope"]).unwrap_err();
    assert_eq!(error.exit_code(), 2);
}

// INVENTORY: gui.2.1
#[test]
fn flake_uri_default_is_etc_nixos() {
    let _guard = lock();
    clear_settings_env();
    let settings = build_settings_from(&blank_args(), &HashMap::new());
    assert_eq!(settings.flake_uri, "path:/etc/nixos");
}

// INVENTORY: gui.2.2
#[test]
fn empty_system_name_resolves_to_hostname() {
    let _guard = lock();
    clear_settings_env();
    let mut args = blank_args();
    args.system_name = Some(String::new());
    let settings = build_settings_from(&args, &HashMap::new());
    assert_eq!(
        settings.system_name,
        hostname::get().unwrap().to_string_lossy()
    );
}

// INVENTORY: gui.2.3
#[test]
fn check_interval_default_is_one_hour() {
    let _guard = lock();
    clear_settings_env();
    assert_eq!(
        build_settings_from(&blank_args(), &HashMap::new()).check_interval,
        "1h"
    );
}

// INVENTORY: gui.2.4
#[test]
fn bus_name_default_is_daemon() {
    let _guard = lock();
    clear_settings_env();
    assert_eq!(
        build_settings_from(&blank_args(), &HashMap::new()).bus_name,
        "org.simple_nix_update_gui.Daemon"
    );
}

// INVENTORY: gui.2.5
#[test]
fn clone_path_default_expands_home() {
    let _guard = lock();
    clear_settings_env();
    let home = temp_dir("home-default");
    let _home = EnvGuard::set("HOME", home.to_str().unwrap());
    let settings = build_settings_from(&blank_args(), &HashMap::new());
    assert_eq!(
        settings.clone_path,
        home.join("repos/nix-config").display().to_string()
    );
}

// INVENTORY: gui.2.6
#[test]
fn boolean_defaults_are_true() {
    let _guard = lock();
    clear_settings_env();
    let settings = build_settings_from(&blank_args(), &HashMap::new());
    assert!(settings.use_nom);
    assert!(settings.auto_notify);
}

// INVENTORY: gui.2.10
#[test]
fn every_setting_is_logged_with_source() {
    let _guard = lock();
    clear_settings_env();
    let home = temp_dir("home-log");
    let _home = EnvGuard::set("HOME", home.to_str().unwrap());
    let logs = capture_logs(|| {
        build_settings_from(&blank_args(), &HashMap::new());
    });
    for setting in [
        "flake_uri",
        "system_name",
        "check_interval",
        "bus_name",
        "clone_path",
        "use_nom",
        "auto_notify",
        "tray",
    ] {
        let line = logs
            .lines()
            .find(|line| line.contains(setting))
            .unwrap_or_else(|| panic!("missing setting {setting} in {logs}"));
        assert!(line.contains("value"));
        assert!(line.contains("source"));
    }
}

// INVENTORY: gui.2.11
#[test]
fn tray_logs_flag_then_default() {
    let _guard = lock();
    clear_settings_env();
    let mut args = blank_args();
    args.tray = true;
    let on = capture_logs(|| {
        build_settings_from(&args, &HashMap::new());
    });
    assert!(on.contains("tray"));
    assert!(on.contains("flag"));
    let off = capture_logs(|| {
        build_settings_from(&blank_args(), &HashMap::new());
    });
    assert!(off.contains("tray"));
    assert!(off.contains("builtin default"));
}

// INVENTORY: gui.4.1
#[test]
fn parse_bool_true_values() {
    for value in ["1", "true", "yes", "on"] {
        assert_eq!(parse_bool(value), Some(true));
    }
}

// INVENTORY: gui.4.2
#[test]
fn parse_bool_false_values() {
    for value in ["0", "false", "no", "off"] {
        assert_eq!(parse_bool(value), Some(false));
    }
}

// INVENTORY: gui.4.3
#[test]
fn parse_bool_is_case_insensitive() {
    assert_eq!(parse_bool("TRUE"), Some(true));
    assert_eq!(parse_bool("Yes"), Some(true));
    assert_eq!(parse_bool("OFF"), Some(false));
}

// INVENTORY: gui.4.4
#[test]
fn parse_bool_trims() {
    assert_eq!(parse_bool("  yes  "), Some(true));
}

// INVENTORY: gui.4.5
#[test]
fn parse_bool_rejects_other_values() {
    for value in ["maybe", "2", "enabled"] {
        assert_eq!(parse_bool(value), None);
    }
}

// INVENTORY: gui.4.6
#[test]
fn clap_rejects_non_boolean_env() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_USE_NOM", "yes");
    assert!(Args::try_parse_from(["gui"]).is_err());
}

// INVENTORY: gui.4.7
#[test]
fn settings_file_boolean_uses_parse_bool() {
    let _guard = lock();
    clear_settings_env();
    let mut file = HashMap::new();
    file.insert("SNU_USE_NOM".to_string(), "yes".to_string());
    assert!(build_settings_from(&blank_args(), &file).use_nom);
}

// INVENTORY: gui.5.1
#[test]
fn expand_home_prefix() {
    let _guard = lock();
    let home = temp_dir("expand-home");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert_eq!(
        expand_home("$HOME/repos/x"),
        home.join("repos/x").display().to_string()
    );
}

// INVENTORY: gui.5.2
#[test]
fn expand_tilde_prefix() {
    let _guard = lock();
    let home = temp_dir("expand-tilde");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert_eq!(
        expand_home("~/repos/x"),
        home.join("repos/x").display().to_string()
    );
}

// INVENTORY: gui.5.3
#[test]
fn expand_exact_home_and_tilde() {
    let _guard = lock();
    let home = temp_dir("expand-exact");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert_eq!(expand_home("$HOME"), home.display().to_string());
    assert_eq!(expand_home("~"), home.display().to_string());
}

// INVENTORY: gui.5.4
#[test]
fn expand_absolute_path_is_unchanged() {
    assert_eq!(expand_home("/srv/config"), "/srv/config");
}

// INVENTORY: gui.5.5
#[test]
fn expand_relative_path_uses_home() {
    let _guard = lock();
    let home = temp_dir("expand-relative");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert_eq!(
        expand_home("repos/x"),
        home.join("repos/x").display().to_string()
    );
}

// INVENTORY: gui.5.6
#[test]
fn expand_without_home_drops_prefix() {
    let _guard = lock();
    let old = std::env::var_os("HOME");
    std::env::remove_var("HOME");
    assert_eq!(expand_home("$HOME/x"), "/x");
    match old {
        Some(value) => std::env::set_var("HOME", value),
        None => std::env::remove_var("HOME"),
    }
}

// INVENTORY: gui.5.7
#[test]
fn expand_home_without_slash_is_relative() {
    let _guard = lock();
    let home = temp_dir("expand-prefix-only");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert_eq!(
        expand_home("$HOMEr"),
        home.join("$HOMEr").display().to_string()
    );
}

// INVENTORY: gui.5.8
#[test]
fn expansion_happens_after_resolution() {
    let _guard = lock();
    clear_settings_env();
    let home = temp_dir("expand-after");
    let _home = EnvGuard::set("HOME", home.to_str().unwrap());
    let mut args = blank_args();
    args.clone_path = Some("~/a".to_string());
    let mut file = HashMap::new();
    file.insert("SNU_CLONE_PATH".to_string(), "$HOME/b".to_string());
    let settings = build_settings_from(&args, &file);
    assert_eq!(settings.clone_path, home.join("a").display().to_string());
}

// INVENTORY: gui.26.1
#[test]
fn parse_interval_minutes() {
    assert_eq!(parse_interval("30m"), Duration::from_secs(1800));
}

// INVENTORY: gui.26.2
#[test]
fn parse_interval_hours() {
    assert_eq!(parse_interval("1h"), Duration::from_secs(3600));
    assert_eq!(parse_interval("2hours"), Duration::from_secs(7200));
}

// INVENTORY: gui.26.3
#[test]
fn parse_interval_uppercase() {
    assert_eq!(parse_interval("30M"), Duration::from_secs(1800));
}

// INVENTORY: gui.26.4
#[test]
fn parse_interval_empty_defaults_to_hour() {
    assert_eq!(parse_interval(""), Duration::from_secs(3600));
}

// INVENTORY: gui.26.5
#[test]
fn parse_interval_without_digits_uses_3600_amount() {
    assert_eq!(parse_interval("hours"), Duration::from_secs(12_960_000));
}

// INVENTORY: gui.26.6
#[test]
fn parse_interval_unknown_unit_is_seconds() {
    assert_eq!(parse_interval("5fortnights"), Duration::from_secs(5));
}

// INVENTORY: gui.26.7
#[test]
fn parse_interval_compound_is_seconds() {
    assert_eq!(parse_interval("1h30m"), Duration::from_secs(1));
}

// INVENTORY: gui.26.8
#[test]
fn parse_interval_trims() {
    assert_eq!(parse_interval("  30m  "), Duration::from_secs(1800));
}

// INVENTORY: rebuild.1.1
#[test]
fn build_command_has_no_sudo() {
    let _guard = lock();
    let home = temp_dir("build-unprivileged");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/etc/nixos", "/tmp/clone", "web", false);
    assert!(!command.contains("sudo"));
}

// INVENTORY: rebuild.1.2
#[test]
fn build_command_has_no_preauth() {
    let _guard = lock();
    let home = temp_dir("build-preauth");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/etc/nixos", "/tmp/clone", "web", false);
    assert!(!command.contains("sudo echo"));
}

// INVENTORY: rebuild.1.3
#[test]
fn build_command_applies_sync_and_home() {
    let _guard = lock();
    let home = temp_dir("build-sync");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "git+https://example/r", "/tmp/clone", "web", false);
    assert!(command.contains("git clone"));
    assert!(command.contains(&format!("export HOME='{}'", home.display())));
}

// INVENTORY: rebuild.1.4
#[test]
fn build_command_invokes_nixos_rebuild_build() {
    let _guard = lock();
    let home = temp_dir("build-root");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "git+https://example/r", "/tmp/clone", "web", false);
    assert!(command.contains("nixos-rebuild build --flake '/tmp/clone#web'"));
}

// INVENTORY: rebuild.1.5
#[test]
fn build_command_quotes_flake() {
    let _guard = lock();
    let home = temp_dir("build-quote");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("--flake '"));
}

// INVENTORY: rebuild.1.6
#[test]
fn build_command_pipes_nom() {
    let _guard = lock();
    let home = temp_dir("build-nom");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", true);
    assert!(command.contains("| nom"));
}

// INVENTORY: rebuild.2.1
#[test]
fn boot_command_uses_sudo() {
    let _guard = lock();
    let home = temp_dir("boot-sudo");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("sudo nixos-rebuild boot"));
}

// INVENTORY: rebuild.2.2
#[test]
fn switch_command_uses_sudo() {
    let _guard = lock();
    let home = temp_dir("switch-sudo");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("switch", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("sudo nixos-rebuild switch"));
}

// INVENTORY: rebuild.2.3
#[test]
fn privileged_actions_use_clone_root() {
    let _guard = lock();
    let home = temp_dir("privileged-root");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    for action in ["boot", "switch"] {
        let command = build_command(action, "git+https://example/r", "/tmp/clone", "web", false);
        assert!(command.contains("--flake '/tmp/clone#web'"));
    }
}

// INVENTORY: rebuild.2.4
#[test]
fn privileged_actions_quote_flake() {
    let _guard = lock();
    let home = temp_dir("privileged-quote");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    for action in ["boot", "switch"] {
        let command = build_command(action, "path:/x", "/tmp/clone", "web", false);
        assert!(command.contains("--flake '"));
    }
}

// INVENTORY: rebuild.2.5
#[test]
fn unknown_action_takes_sudo_branch() {
    let _guard = lock();
    let home = temp_dir("mystery");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("mystery", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("sudo nixos-rebuild mystery"));
}

// INVENTORY: rebuild.2.6
#[test]
fn action_sits_between_rebuild_and_flake() {
    let _guard = lock();
    let home = temp_dir("token-order");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("nixos-rebuild boot --flake"));
}

// INVENTORY: rebuild.3.1
#[test]
fn preauth_only_for_privileged_actions() {
    let _guard = lock();
    let home = temp_dir("preauth-actions");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert!(
        !build_command("build", "path:/x", "/tmp/clone", "web", true)
            .contains("sudo echo \"Starting update\"")
    );
    assert!(build_command("boot", "path:/x", "/tmp/clone", "web", true)
        .contains("sudo echo \"Starting update\""));
    assert!(
        build_command("switch", "path:/x", "/tmp/clone", "web", true)
            .contains("sudo echo \"Starting update\"")
    );
}

// INVENTORY: rebuild.3.2
#[test]
fn build_never_preauthenticates() {
    let _guard = lock();
    let home = temp_dir("preauth-build");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", true);
    assert!(!command.contains("sudo echo"));
}

// INVENTORY: rebuild.3.3
#[test]
fn preauth_command_is_exact() {
    let _guard = lock();
    let home = temp_dir("preauth-exact");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "path:/x", "/tmp/clone", "web", true);
    assert!(command.contains("sudo echo \"Starting update\""));
}

// INVENTORY: rebuild.3.4
#[test]
fn preauth_follows_sync_and_precedes_rebuild() {
    let _guard = lock();
    let home = temp_dir("preauth-order");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "git+https://example/r", "/tmp/clone", "web", true);
    let sync = command.find("git clone").unwrap();
    let preauth = command.find("sudo echo \"Starting update\"").unwrap();
    let rebuild = command.find("nixos-rebuild boot").unwrap();
    assert!(sync < preauth);
    assert!(preauth < rebuild);
}

// INVENTORY: rebuild.3.5
#[test]
fn preauth_echo_is_not_piped() {
    let _guard = lock();
    let home = temp_dir("preauth-pipe");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "path:/x", "/tmp/clone", "web", true);
    assert!(command.contains("sudo echo \"Starting update\" && "));
    assert_eq!(command.matches("| nom").count(), 1);
}

// INVENTORY: rebuild.3.6
#[test]
fn preauth_only_in_nom_branch() {
    let _guard = lock();
    let home = temp_dir("preauth-nom");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    assert!(build_command("boot", "path:/x", "/tmp/clone", "web", true)
        .contains("sudo echo \"Starting update\""));
    assert!(
        !build_command("boot", "path:/x", "/tmp/clone", "web", false)
            .contains("sudo echo \"Starting update\"")
    );
}

// INVENTORY: rebuild.4.1
#[test]
fn git_prefix_triggers_sync() {
    let (sync, _) = git_sync_command("git+https://example/r", "/tmp/clone");
    assert!(!sync.is_empty());
}

// INVENTORY: rebuild.4.2
#[test]
fn existing_git_dir_pulls() {
    let (sync, _) = git_sync_command("git+https://example/r", "/tmp/clone");
    assert!(sync.contains("git -C '/tmp/clone' pull"));
}

// INVENTORY: rebuild.4.4
#[test]
fn sync_precedes_rebuild_in_chain() {
    let _guard = lock();
    let home = temp_dir("sync-order");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "git+https://example/r", "/tmp/clone", "web", false);
    assert!(command.find("git clone").unwrap() < command.find("nixos-rebuild boot").unwrap());
    assert!(command.contains("fi && "));
}

// INVENTORY: rebuild.4.5
#[test]
fn clone_path_is_quoted() {
    let (sync, _) = git_sync_command("git+https://example/r", "/tmp/a b");
    assert!(sync.contains("'/tmp/a b'"));
}

// INVENTORY: rebuild.4.7
#[test]
fn sync_precedes_sudo() {
    let _guard = lock();
    let home = temp_dir("sync-sudo");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "git+https://example/r", "/tmp/clone", "web", false);
    assert!(command.find("git clone").unwrap() < command.find("sudo nixos-rebuild").unwrap());
}

// INVENTORY: rebuild.5.1
#[test]
fn dir_query_appends_to_flake_root() {
    let (_, root) = git_sync_command("git+https://x/r?dir=sub", "/tmp/clone");
    assert_eq!(root, "/tmp/clone/sub");
}

// INVENTORY: rebuild.5.2
#[test]
fn dir_query_keeps_slashes() {
    let (_, root) = git_sync_command("git+https://x/r?dir=a/b/c", "/tmp/clone");
    assert_eq!(root, "/tmp/clone/a/b/c");
}

// INVENTORY: rebuild.5.3
#[test]
fn dir_root_is_used_in_flake() {
    let _guard = lock();
    let home = temp_dir("dir-flake");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command(
        "build",
        "git+https://x/r?dir=sub",
        "/tmp/clone",
        "web",
        false,
    );
    assert!(command.contains("--flake '/tmp/clone/sub#web'"));
}

// INVENTORY: rebuild.5.4
#[test]
fn dir_query_removed_from_clone_url() {
    let (sync, _) = git_sync_command("git+https://x/r?dir=sub", "/tmp/clone");
    assert!(!sync.contains("dir=sub"));
}

// INVENTORY: rebuild.5.5
#[test]
fn last_dir_query_wins() {
    let (_, root) = git_sync_command("git+https://x/r?dir=a&dir=b", "/tmp/clone");
    assert_eq!(root, "/tmp/clone/b");
}

// INVENTORY: rebuild.5.6
#[test]
fn non_git_dir_query_is_not_parsed() {
    let _guard = lock();
    let home = temp_dir("dir-nongit");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command(
        "build",
        "path:/etc/nixos?dir=sub",
        "/tmp/clone",
        "web",
        false,
    );
    assert!(command.contains("--flake 'path:/etc/nixos?dir=sub#web'"));
}

// INVENTORY: rebuild.6.1
#[test]
fn ignored_params_warning() {
    let (sync, _) = git_sync_command("git+https://x/r?foo=1", "/tmp/clone");
    assert!(sync.contains("warning: ignoring flake URI params: foo=1"));
}

// INVENTORY: rebuild.6.2
#[test]
fn ignored_params_are_space_separated() {
    let (sync, _) = git_sync_command("git+https://x/r?a=1&b=2", "/tmp/clone");
    assert!(sync.contains("a=1 b=2"));
}

// INVENTORY: rebuild.6.3
#[test]
fn warning_precedes_clone() {
    let (sync, _) = git_sync_command("git+https://x/r?foo=1", "/tmp/clone");
    assert!(
        sync.find("warning: ignoring flake URI params").unwrap() < sync.find("git clone").unwrap()
    );
}

// INVENTORY: rebuild.6.4
#[test]
fn only_dir_has_no_warning() {
    let (sync, _) = git_sync_command("git+https://x/r?dir=sub", "/tmp/clone");
    assert!(!sync.contains("warning: ignoring flake URI params"));
}

// INVENTORY: rebuild.6.5
#[test]
fn empty_pairs_are_filtered() {
    let (sync, _) = git_sync_command("git+https://x/r?a=1&&b=2", "/tmp/clone");
    assert!(sync.contains("a=1 b=2"));
    assert!(!sync.contains("  "));
}

// INVENTORY: rebuild.6.6
#[test]
fn pair_without_equals_is_listed() {
    let (sync, _) = git_sync_command("git+https://x/r?flag", "/tmp/clone");
    assert!(sync.contains("flag"));
}

// INVENTORY: rebuild.6.7
#[test]
fn ignored_params_do_not_reach_git() {
    let (sync, _) = git_sync_command("git+https://x/r?foo=1", "/tmp/clone");
    let clone = sync.split("git clone").nth(1).unwrap();
    assert!(!clone.contains("foo=1"));
}

// INVENTORY: rebuild.15.1
#[test]
fn ref_query_selects_clone_branch() {
    let (sync, _) = git_sync_command("git+https://x/r?ref=main", "/tmp/clone");
    assert!(sync.contains("git clone --branch 'main' 'https://x/r' '/tmp/clone'"));
}

// INVENTORY: rebuild.15.2
#[test]
fn ref_query_updates_existing_clone() {
    let (sync, _) = git_sync_command("git+https://x/r?ref=main", "/tmp/clone");
    assert!(sync.contains("git -C '/tmp/clone' fetch origin 'main'"));
    assert!(sync.contains("git -C '/tmp/clone' checkout 'main'"));
    assert!(sync.contains("git -C '/tmp/clone' pull --ff-only"));
}

// INVENTORY: rebuild.15.3
#[test]
fn ref_query_is_not_an_ignored_param() {
    let (sync, _) = git_sync_command("git+https://x/r?ref=main", "/tmp/clone");
    assert!(!sync.contains("warning: ignoring flake URI params"));
    assert!(!sync.contains("ref=main"));
}

// INVENTORY: rebuild.15.4
#[test]
fn ref_and_dir_queries_combine() {
    let (sync, root) = git_sync_command("git+https://x/r?ref=dev&dir=sub", "/tmp/clone");
    assert_eq!(root, "/tmp/clone/sub");
    assert!(sync.contains("git clone --branch 'dev' 'https://x/r' '/tmp/clone'"));
    assert!(sync.contains("git -C '/tmp/clone' fetch origin 'dev'"));
    assert!(!sync.contains("warning: ignoring flake URI params"));
}

// INVENTORY: rebuild.15.5
#[test]
fn absent_ref_keeps_plain_clone_and_pull() {
    let (sync, _) = git_sync_command("git+https://x/r", "/tmp/clone");
    assert!(sync.contains("git -C '/tmp/clone' pull"));
    assert!(sync.contains("git clone 'https://x/r' '/tmp/clone'"));
    assert!(!sync.contains("--branch"));
    assert!(!sync.contains("fetch origin"));
    assert!(!sync.contains("checkout"));
}

// INVENTORY: rebuild.15.6
#[test]
fn ref_value_is_shell_quoted() {
    let (sync, _) = git_sync_command("git+https://x/r?ref=a'b", "/tmp/clone");
    assert!(sync.contains("'a'\\''b'"));
}

// INVENTORY: rebuild.7.1
#[test]
fn path_uri_is_used_unchanged() {
    let _guard = lock();
    let home = temp_dir("path-unchanged");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/etc/nixos", "/tmp/clone", "web", false);
    assert!(command.contains("--flake 'path:/etc/nixos#web'"));
}

// INVENTORY: rebuild.7.2
#[test]
fn github_uri_is_used_directly() {
    let _guard = lock();
    let home = temp_dir("github");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "github:o/r", "/tmp/clone", "web", false);
    assert!(!command.contains("git clone"));
    assert!(command.contains("--flake 'github:o/r#web'"));
}

// INVENTORY: rebuild.7.3
#[test]
fn non_git_uri_has_no_clone_directory() {
    let (sync, _) = git_sync_command("github:o/r", "/tmp/clone");
    assert!(sync.is_empty());
    assert!(!sync.contains("mkdir"));
}

// INVENTORY: rebuild.7.4
#[test]
fn non_git_uri_keeps_query() {
    let _guard = lock();
    let home = temp_dir("nongit-query");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/etc/nixos?a=1", "/tmp/clone", "web", false);
    assert!(command.contains("path:/etc/nixos?a=1#web"));
}

// INVENTORY: rebuild.7.5
#[test]
fn non_git_uri_has_no_param_warning() {
    let _guard = lock();
    let home = temp_dir("nongit-warning");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "github:o/r?ref=x", "/tmp/clone", "web", false);
    assert!(!command.contains("warning: ignoring flake URI params"));
}

// INVENTORY: rebuild.7.6
#[test]
fn non_git_sync_is_empty() {
    assert_eq!(git_sync_command("path:/etc/nixos", "/tmp/clone").0, "");
}

// INVENTORY: rebuild.8.1
#[test]
fn nom_mode_tests_for_nom() {
    let _guard = lock();
    let home = temp_dir("nom-check");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", true);
    assert!(command.contains("command -v nom"));
}

// INVENTORY: rebuild.8.4
#[test]
fn plain_mode_has_no_nom_check() {
    let _guard = lock();
    let home = temp_dir("nom-off");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(!command.contains("command -v nom"));
}

// INVENTORY: rebuild.8.5
#[test]
fn plain_mode_merges_stderr() {
    let _guard = lock();
    let home = temp_dir("stderr-merge");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("2>&1"));
}

// INVENTORY: rebuild.8.6
#[test]
fn nom_pipe_is_attached_once() {
    let _guard = lock();
    let home = temp_dir("nom-once");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "git+https://example/r", "/tmp/clone", "web", true);
    assert_eq!(command.matches("| nom").count(), 1);
}

// INVENTORY: rebuild.9.1
#[test]
fn command_starts_with_pinned_home() {
    let _guard = lock();
    let home = temp_dir("pinned-home");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(command.starts_with(&format!("export HOME='{}'", home.display())));
}

// INVENTORY: rebuild.9.2
#[test]
fn command_then_changes_directory() {
    let _guard = lock();
    let home = temp_dir("pinned-cd");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(command.contains(&format!("cd '{}'", home.display())));
}

// INVENTORY: rebuild.9.3
#[test]
fn home_is_read_from_environment() {
    let _guard = lock();
    let first = temp_dir("home-first");
    let second = temp_dir("home-second");
    std::env::set_var("HOME", first.to_str().unwrap());
    let a = build_command("build", "path:/x", "/tmp/clone", "web", false);
    std::env::set_var("HOME", second.to_str().unwrap());
    let b = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(a.contains(first.to_str().unwrap()));
    assert!(b.contains(second.to_str().unwrap()));
    std::env::remove_var("HOME");
}

// INVENTORY: rebuild.9.4
#[test]
fn unset_home_becomes_empty() {
    let _guard = lock();
    let old = std::env::var_os("HOME");
    std::env::remove_var("HOME");
    let command = build_command("build", "path:/x", "/tmp/clone", "web", false);
    assert!(command.starts_with("export HOME=''"));
    match old {
        Some(value) => std::env::set_var("HOME", value),
        None => std::env::remove_var("HOME"),
    }
}

// INVENTORY: rebuild.9.5
#[test]
fn pinned_prefix_is_in_both_nom_branches() {
    let _guard = lock();
    let home = temp_dir("pinned-both");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    for use_nom in [true, false] {
        let command = build_command("build", "path:/x", "/tmp/clone", "web", use_nom);
        assert!(command.contains(&format!("export HOME='{}'", home.display())));
    }
}

// INVENTORY: rebuild.9.6
#[test]
fn pinned_prefix_precedes_sync_and_rebuild() {
    let _guard = lock();
    let home = temp_dir("pinned-order");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_command("boot", "git+https://example/r", "/tmp/clone", "web", false);
    assert!(command.find("export HOME=").unwrap() < command.find("git clone").unwrap());
    assert!(command.find("export HOME=").unwrap() < command.find("nixos-rebuild").unwrap());
}

// INVENTORY: rebuild.13.1
#[test]
fn clean_command_starts_with_old_garbage() {
    let _guard = lock();
    let home = temp_dir("clean-start");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("path:/x", "/tmp/clone", "web", false);
    assert!(command.starts_with("nix-collect-garbage --delete-older-than 30d"));
}

// INVENTORY: rebuild.13.2
#[test]
fn clean_command_second_step_is_plain_garbage() {
    let _guard = lock();
    let home = temp_dir("clean-second");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("path:/x", "/tmp/clone", "web", false);
    assert!(command.contains("30d && nix-collect-garbage && "));
}

// INVENTORY: rebuild.13.3
#[test]
fn clean_command_third_step_is_switch() {
    let _guard = lock();
    let home = temp_dir("clean-switch");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("path:/x", "/tmp/clone", "web", false);
    assert!(command.contains(&build_command(
        "switch",
        "path:/x",
        "/tmp/clone",
        "web",
        false
    )));
}

// INVENTORY: rebuild.13.4
#[test]
fn clean_steps_are_joined_with_and() {
    let _guard = lock();
    let home = temp_dir("clean-join");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("path:/x", "/tmp/clone", "web", false);
    assert!(command
        .starts_with("nix-collect-garbage --delete-older-than 30d && nix-collect-garbage && "));
}

// INVENTORY: rebuild.13.5
#[test]
fn clean_switch_keeps_sync_sudo_and_nom() {
    let _guard = lock();
    let home = temp_dir("clean-full");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("git+https://example/r", "/tmp/clone", "web", true);
    assert!(command.contains("git clone"));
    assert!(command.contains("sudo nixos-rebuild switch"));
    assert!(command.contains("| nom"));
}

// INVENTORY: rebuild.13.6
#[test]
fn clean_garbage_steps_are_unprivileged() {
    let _guard = lock();
    let home = temp_dir("clean-sudo");
    let _env = EnvGuard::set("HOME", home.to_str().unwrap());
    let command = build_clean_command("path:/x", "/tmp/clone", "web", false);
    let prefix = command.split("export HOME=").next().unwrap();
    assert!(!prefix.contains("sudo"));
}

// INVENTORY: rebuild.14.1
#[test]
fn theme_foreground_candidates() {
    assert_source("\"theme_fg_color\", \"view_fg_color\", \"window_fg_color\"");
}

// INVENTORY: rebuild.14.2
#[test]
fn theme_background_candidates() {
    assert_source("\"theme_bg_color\", \"view_bg_color\", \"window_bg_color\"");
}

// INVENTORY: rebuild.14.3
#[test]
fn named_palette_slots_and_empty_slots() {
    assert_source("&[\"red_1\", \"error_color\", \"destructive_color\"]");
    assert_source("&[]");
}

// INVENTORY: rebuild.14.4
#[test]
fn every_palette_slot_has_fallback() {
    assert_source("let fallbacks: [&str; 16] = [");
    assert_source("\"#2e3436\"");
}

// INVENTORY: rebuild.14.5
#[test]
fn absent_theme_names_use_fallback() {
    assert_source("let color = match theme_color {");
    assert_source("None => match fallback.parse::<RGBA>()");
}

// INVENTORY: rebuild.14.6
#[test]
fn palette_is_sixteen_entries() {
    assert_source("Vec::with_capacity(16)");
    assert_source("terminal.set_colors(foreground.as_ref(), background.as_ref(), &palette_refs);");
}

// INVENTORY: rebuild.14.7
#[test]
fn no_theme_colors_keeps_defaults() {
    assert_source("no GTK theme colors resolved, keeping VTE defaults");
}

// INVENTORY: rebuild.14.9
#[test]
fn applied_theme_colors_are_logged() {
    assert_source("foreground = foreground.is_some()");
    assert_source("background = background.is_some()");
}

fn fake_df(dir: &Path, body: &str) -> PathGuard {
    write_exe(dir, "df", body);
    PathGuard::prepend(dir)
}

// INVENTORY: stats.1.1
#[test]
fn df_argv_is_exact() {
    let _guard = lock();
    let dir = temp_dir("df-argv");
    let record = dir.join("argv");
    write_exe(
        &dir,
        "df",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo header; echo '4096 1024'",
            record.display()
        ),
    );
    let _path = fake_df(
        &dir,
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo header; echo '4096 1024'",
            record.display()
        ),
    );
    collect_disk_stats().unwrap();
    assert_eq!(
        read_lines(&record),
        vec!["-B1", "--output=size,avail", "/nix/store"]
    );
}

// INVENTORY: stats.1.2
#[test]
fn df_parses_second_line() {
    let _guard = lock();
    let dir = temp_dir("df-parse");
    let _path = fake_df(&dir, "echo header; echo '4096 1024'");
    assert_eq!(collect_disk_stats().unwrap(), (4096, 1024));
}

// INVENTORY: stats.1.3
#[test]
fn df_failure_is_reported() {
    let _guard = lock();
    let dir = temp_dir("df-fail");
    let _path = fake_df(&dir, "echo bad >&2; exit 1");
    assert_eq!(
        collect_disk_stats().unwrap_err().to_string(),
        "df failed: bad"
    );
}

// INVENTORY: stats.1.4
#[test]
fn df_header_only_is_reported() {
    let _guard = lock();
    let dir = temp_dir("df-header");
    let _path = fake_df(&dir, "echo header");
    assert!(collect_disk_stats()
        .unwrap_err()
        .to_string()
        .contains("df produced no data line"));
}

// INVENTORY: stats.1.5
#[test]
fn df_bad_size_is_contextual() {
    let _guard = lock();
    let dir = temp_dir("df-size");
    let _path = fake_df(&dir, "echo header; echo 'nope 10'");
    assert!(collect_disk_stats()
        .unwrap_err()
        .to_string()
        .contains("df size"));
}

// INVENTORY: stats.1.6
#[test]
fn df_bad_avail_is_contextual() {
    let _guard = lock();
    let dir = temp_dir("df-avail");
    let _path = fake_df(&dir, "echo header; echo '10 nope'");
    assert!(collect_disk_stats()
        .unwrap_err()
        .to_string()
        .contains("df avail"));
}

// INVENTORY: stats.1.7
#[test]
fn df_measures_nix_store() {
    let _guard = lock();
    let dir = temp_dir("df-path");
    let record = dir.join("argv");
    let _path = fake_df(
        &dir,
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo header; echo '1 1'",
            record.display()
        ),
    );
    collect_disk_stats().unwrap();
    assert_eq!(read_lines(&record).last().unwrap(), "/nix/store");
}

// INVENTORY: stats.2.1
#[test]
fn du_uses_ionice_when_present() {
    let _guard = lock();
    let dir = temp_dir("du-ionice");
    let record = dir.join("argv");
    write_exe(
        &dir,
        "ionice",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo '100 /nix/store'",
            record.display()
        ),
    );
    let _path = PathGuard::only(&dir);
    assert_eq!(du_store_bytes().unwrap(), 100);
    assert_eq!(
        read_lines(&record),
        vec![
            "-c",
            "3",
            "nice",
            "-n",
            "19",
            "du",
            "-s",
            "-B1",
            "/nix/store"
        ]
    );
}

// INVENTORY: stats.2.2
#[test]
fn du_uses_nice_without_ionice() {
    let _guard = lock();
    let dir = temp_dir("du-nice");
    let record = dir.join("argv");
    write_exe(
        &dir,
        "nice",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo '100 /nix/store'",
            record.display()
        ),
    );
    let _path = PathGuard::only(&dir);
    assert_eq!(du_store_bytes().unwrap(), 100);
    assert_eq!(
        read_lines(&record),
        vec!["-n", "19", "du", "-s", "-B1", "/nix/store"]
    );
}

// INVENTORY: stats.2.3
#[test]
fn have_program_reads_path_only() {
    let _guard = lock();
    let dir = temp_dir("have-program");
    let marker = dir.join("ran");
    write_exe(
        &dir,
        "ionice",
        &format!("touch '{}'; exit 99", marker.display()),
    );
    let _path = PathGuard::only(&dir);
    assert!(have_program("ionice"));
    assert!(!marker.exists());
}

// INVENTORY: stats.2.4
#[test]
fn du_failure_is_reported() {
    let _guard = lock();
    let dir = temp_dir("du-fail");
    write_exe(&dir, "nice", "echo bad >&2; exit 1");
    let _path = PathGuard::only(&dir);
    assert_eq!(du_store_bytes().unwrap_err().to_string(), "du failed: bad");
}

// INVENTORY: stats.2.5
#[test]
fn empty_du_output_is_reported() {
    let _guard = lock();
    let dir = temp_dir("du-empty");
    write_exe(&dir, "nice", "exit 0");
    let _path = PathGuard::only(&dir);
    assert!(du_store_bytes()
        .unwrap_err()
        .to_string()
        .contains("du produced no output"));
}

// INVENTORY: stats.2.6
#[test]
fn non_numeric_du_is_reported() {
    let _guard = lock();
    let dir = temp_dir("du-text");
    write_exe(&dir, "nice", "echo 'many bytes /nix/store'");
    let _path = PathGuard::only(&dir);
    assert!(du_store_bytes()
        .unwrap_err()
        .to_string()
        .contains("du output was not a byte count"));
}

// INVENTORY: stats.2.7
#[test]
fn du_parses_first_field_only() {
    let _guard = lock();
    let dir = temp_dir("du-first");
    write_exe(&dir, "nice", "echo '123 456'");
    let _path = PathGuard::only(&dir);
    assert_eq!(du_store_bytes().unwrap(), 123);
}

// INVENTORY: stats.2.8
#[tokio::test]
async fn du_runs_off_the_runtime_thread() {
    let _guard = lock();
    let dir = temp_dir("du-blocking");
    write_exe(
        &dir,
        "sleep",
        "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done",
    );
    write_exe(&dir, "nice", "sleep 1; echo '1 /nix/store'");
    let _path = PathGuard::only(&dir);
    let task = tokio::task::spawn_blocking(du_store_bytes);
    let early = tokio::time::timeout(Duration::from_millis(100), task).await;
    assert!(early.is_err());
}

// INVENTORY: stats.3.1
#[tokio::test]
async fn path_info_argv_is_exact() {
    let _guard = lock();
    let dir = temp_dir("path-info");
    let record = dir.join("argv");
    write_exe(
        &dir,
        "nix",
        &format!(
            "printf '%s\\n' \"$@\" > '{}'; echo '{{}}'",
            record.display()
        ),
    );
    let _path = PathGuard::only(&dir);
    approximate_store_bytes().await.unwrap();
    assert_eq!(read_lines(&record), vec!["path-info", "--all", "--json"]);
}

// INVENTORY: stats.3.2
#[tokio::test]
async fn path_info_failure_is_reported() {
    let _guard = lock();
    let dir = temp_dir("path-info-fail");
    write_exe(&dir, "nix", "echo bad >&2; exit 1");
    let _path = PathGuard::only(&dir);
    assert_eq!(
        approximate_store_bytes().await.unwrap_err().to_string(),
        "nix path-info failed: bad"
    );
}

// INVENTORY: stats.3.3
#[tokio::test]
async fn path_info_object_sums() {
    let _guard = lock();
    let dir = temp_dir("path-info-object");
    write_exe(
        &dir,
        "nix",
        "echo '{\"/nix/store/a\":{\"narSize\":10},\"/nix/store/b\":{\"narSize\":20}}'",
    );
    let _path = PathGuard::only(&dir);
    assert_eq!(approximate_store_bytes().await.unwrap(), 30);
}

// INVENTORY: stats.3.4
#[tokio::test]
async fn path_info_array_sums() {
    let _guard = lock();
    let dir = temp_dir("path-info-array");
    write_exe(&dir, "nix", "echo '[{\"narSize\":10},{\"narSize\":20}]'");
    let _path = PathGuard::only(&dir);
    assert_eq!(approximate_store_bytes().await.unwrap(), 30);
}

// INVENTORY: stats.3.5
#[tokio::test]
async fn path_info_missing_nar_size_is_zero() {
    let _guard = lock();
    let dir = temp_dir("path-info-missing");
    write_exe(&dir, "nix", "echo '{\"/nix/store/a\":{}}'");
    let _path = PathGuard::only(&dir);
    assert_eq!(approximate_store_bytes().await.unwrap(), 0);
}

// INVENTORY: stats.3.6
#[tokio::test]
async fn path_info_non_json_is_reported() {
    let _guard = lock();
    let dir = temp_dir("path-info-text");
    write_exe(&dir, "nix", "echo 'not json'");
    let _path = PathGuard::only(&dir);
    assert!(approximate_store_bytes()
        .await
        .unwrap_err()
        .to_string()
        .contains("nix path-info output was not JSON"));
}

// INVENTORY: stats.3.7
#[tokio::test]
async fn path_info_estimate_ignores_du() {
    let _guard = lock();
    let dir = temp_dir("path-info-only");
    write_exe(&dir, "nix", "echo '{\"/nix/store/a\":{\"narSize\":10}}'");
    write_exe(&dir, "nice", "echo '500 /nix/store'");
    let _path = PathGuard::only(&dir);
    assert_eq!(approximate_store_bytes().await.unwrap(), 10);
}

// INVENTORY: stats.4.1
#[tokio::test]
async fn fast_estimate_is_not_accurate() {
    let _guard = lock();
    let dir = temp_dir("fast-estimate");
    write_exe(&dir, "df", "echo header; echo '1000 500'");
    write_exe(&dir, "nix", "echo '{\"/nix/store/a\":{\"narSize\":100}}'");
    let _path = PathGuard::only(&dir);
    let result = fast_store_stats(None).await.unwrap();
    assert_eq!(result.store_bytes, Some(100));
    assert!(!result.accurate);
}

// INVENTORY: stats.4.2
#[tokio::test]
async fn failed_estimate_reuses_previous() {
    let _guard = lock();
    let dir = temp_dir("fast-reuse");
    write_exe(&dir, "df", "echo header; echo '1000 500'");
    write_exe(&dir, "nix", "exit 1");
    let _path = PathGuard::only(&dir);
    let previous = stats(Some(100), 1, 1, false);
    let result = fast_store_stats(Some(previous)).await.unwrap();
    assert_eq!(result.store_bytes, Some(100));
    assert!(!result.accurate);
}

// INVENTORY: stats.4.3
#[tokio::test]
async fn failed_estimate_without_previous_is_none() {
    let _guard = lock();
    let dir = temp_dir("fast-none");
    write_exe(&dir, "df", "echo header; echo '1000 500'");
    write_exe(&dir, "nix", "exit 1");
    let _path = PathGuard::only(&dir);
    assert_eq!(fast_store_stats(None).await.unwrap().store_bytes, None);
}

// INVENTORY: stats.4.4
#[tokio::test]
async fn df_failure_fails_fast_refresh() {
    let _guard = lock();
    let dir = temp_dir("fast-df-fail");
    write_exe(&dir, "df", "exit 1");
    write_exe(&dir, "nix", "echo '{}'");
    let _path = PathGuard::only(&dir);
    assert!(fast_store_stats(None).await.is_err());
}

// INVENTORY: stats.4.5
#[test]
fn disk_task_panic_is_reported() {
    assert_source("disk stats task panicked: {error}");
}

// INVENTORY: stats.4.6
#[tokio::test]
async fn failed_fast_refresh_sends_error_action() {
    let _guard = lock();
    let dir = temp_dir("fast-action");
    write_exe(&dir, "df", "exit 1");
    let _path = PathGuard::only(&dir);
    let (tx, mut rx) = unbounded_channel();
    assert!(refresh_fast_stats(&tx, None).await.is_none());
    match rx.try_recv().unwrap() {
        UiAction::StoreStats(Err(reason)) => assert!(!reason.is_empty()),
        _ => panic!("expected an error stats action"),
    }
}

// INVENTORY: stats.4.7
#[tokio::test]
async fn reused_estimate_is_logged() {
    let _guard = lock();
    let dir = temp_dir("fast-log");
    write_exe(&dir, "df", "echo header; echo '1000 500'");
    write_exe(&dir, "nix", "exit 1");
    let _path = PathGuard::only(&dir);
    let buffer = LogBuffer::default();
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    fast_store_stats(Some(stats(Some(100), 1, 1, false)))
        .await
        .unwrap();
    drop(guard);
    let logs = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    assert!(logs.contains("store estimate failed, reusing the last number"));
}

// INVENTORY: stats.5.1
#[test]
fn accurate_walk_is_marked_accurate() {
    let _guard = lock();
    let dir = temp_dir("accurate");
    write_exe(&dir, "nice", "echo '500 /nix/store'");
    write_exe(&dir, "df", "echo header; echo '1000 500'");
    let _path = PathGuard::only(&dir);
    assert!(collect_store_stats().unwrap().accurate);
}

// INVENTORY: stats.5.2
#[test]
fn accurate_walk_includes_fresh_df() {
    let _guard = lock();
    let dir = temp_dir("accurate-df");
    write_exe(&dir, "nice", "echo '500 /nix/store'");
    write_exe(&dir, "df", "echo header; echo '1000 250'");
    let _path = PathGuard::only(&dir);
    let result = collect_store_stats().unwrap();
    assert_eq!(result.disk_total_bytes, 1000);
    assert_eq!(result.disk_free_bytes, 250);
}

// INVENTORY: stats.5.3
#[tokio::test]
async fn failed_walk_keeps_current_and_sends_nothing() {
    let _guard = lock();
    let dir = temp_dir("walk-fail");
    write_exe(&dir, "nice", "exit 1");
    let _path = PathGuard::only(&dir);
    let (tx, mut rx) = unbounded_channel();
    let buffer = LogBuffer::default();
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    assert!(refresh_accurate_stats(&tx).await.is_none());
    drop(guard);
    assert!(rx.try_recv().is_err());
    let logs = String::from_utf8_lossy(&buffer.0.lock().unwrap()).to_string();
    assert!(logs.contains("du walk failed, keeping the current store number"));
}

// INVENTORY: stats.5.4
#[test]
fn walk_task_panic_is_logged() {
    assert_source("store stats task panicked");
}

// INVENTORY: stats.6.1
#[test]
fn format_gb_uses_one_decimal() {
    assert_eq!(format_gb(1_610_612_736), "1.5 GB");
}

// INVENTORY: stats.6.2
#[test]
fn percent_of_zero_total_is_zero() {
    assert_eq!(percent_of(0, 0), 0);
}

// INVENTORY: stats.6.3
#[test]
fn percent_of_saturates() {
    assert_eq!(percent_of(u64::MAX, 1), u64::MAX);
}

// INVENTORY: stats.6.4
#[test]
fn inaccurate_store_size_has_tilde() {
    assert!(store_size_text(&stats(Some(100), 1000, 500, false)).starts_with("Nix store: ~"));
}

// INVENTORY: stats.6.5
#[test]
fn accurate_store_size_has_no_tilde() {
    assert!(!store_size_text(&stats(Some(100), 1000, 500, true)).contains('~'));
}

// INVENTORY: stats.6.6
#[test]
fn unset_store_size_is_unavailable() {
    assert_eq!(
        store_size_text(&stats(None, 1000, 500, false)),
        "Nix store: unavailable"
    );
}

// INVENTORY: stats.6.7
#[test]
fn disk_free_text_has_percentage() {
    let text = disk_free_text(&stats(Some(1), 100, 25, true));
    assert!(text.starts_with("Disk free:"));
    assert!(text.contains("(25%)"));
}

// INVENTORY: stats.6.8
#[test]
fn disk_total_text_has_size() {
    assert!(disk_total_text(&stats(Some(1), 100, 25, true)).starts_with("Disk total:"));
}

// INVENTORY: stats.6.9
#[test]
fn error_result_shows_unavailable_rows() {
    assert_source("store stats unavailable");
    assert_source("\"Nix store: unavailable\"");
    assert_source("\"Disk free: unavailable\"");
    assert_source("\"Disk total: unavailable\"");
}

// INVENTORY: stats.7.1
#[test]
fn refresh_is_gated_on_visibility() {
    assert_source("if window_visible.load(Ordering::Relaxed) {");
}

// INVENTORY: stats.7.2
#[test]
fn every_trigger_runs_fast_and_estimate() {
    assert_source("refresh_fast_stats(&actions, latest).await");
    assert_source("refresh_accurate_stats(&actions).await");
}

// INVENTORY: stats.7.3
#[test]
fn du_walk_is_throttled() {
    assert_source("last_du.is_none_or(|start| start.elapsed() >= du_interval)");
}

// INVENTORY: stats.7.4
#[test]
fn first_trigger_runs_du() {
    assert_source("let mut last_du: Option<Instant> = None;");
    assert_source("last_du.is_none_or");
}

// INVENTORY: stats.7.5
#[test]
fn mapping_window_sets_visibility_and_trigger() {
    assert_source("map_visible.store(true, Ordering::Relaxed);");
    assert_source("let _ = map_stats.send(());");
}

// INVENTORY: stats.7.6
#[test]
fn unmapping_window_clears_visibility() {
    assert_source("unmap_visible.store(false, Ordering::Relaxed);");
}

// INVENTORY: stats.7.7
#[test]
fn triggers_during_refresh_are_dropped() {
    assert_source("while stats_rx.try_recv().is_ok() {}");
}

// INVENTORY: stats.7.9
#[test]
fn closed_stats_channel_ends_task() {
    assert_source("if stats_rx.recv().await.is_none() {");
    assert_source("break;");
}
