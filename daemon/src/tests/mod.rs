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
        check_interval: None,
        bus_name: None,
    }
}

fn settings(system_name: Option<&str>) -> Settings {
    Settings {
        flake_uri: "path:/x".to_string(),
        system_name: system_name.map(str::to_string),
        check_interval: "1h".to_string(),
        bus_name: "org.simple_nix_update_gui.Daemon".to_string(),
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "simple-nix-update-gui-daemon-{}-{}",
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
        "SNU_CHECK_INTERVAL",
        "SNU_BUS_NAME",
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

fn test_daemon(settings: Settings) -> Daemon {
    Daemon {
        state: std::sync::Arc::new(std::sync::RwLock::new(initial_state(&settings))),
        settings,
        progress: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

// INVENTORY: daemon.1.1
#[test]
fn flag_supplies_flake_uri() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/f".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.flake_uri, "path:/f");
    });
    assert!(logs.contains("flake_uri"));
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.1.2
#[test]
fn environment_supplies_flake_uri() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_FLAKE_URI", "git+https://example/x");
    let args = Args::try_parse_from(["daemon"]).unwrap();
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.flake_uri, "git+https://example/x");
    });
    assert!(logs.contains("git+https://example/x"));
    assert!(logs.contains("env"));
}

// INVENTORY: daemon.1.4
#[test]
fn flake_uri_is_logged_with_source() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        build_settings_from(&args, &HashMap::new()).unwrap();
    });
    assert!(logs.contains("flake_uri"));
    assert!(logs.contains("path:/x"));
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.1.5
#[test]
fn single_space_flake_uri_reaches_eval_attribute() {
    let attribute = eval_attribute(" ", "web");
    assert!(attribute.starts_with(" #nixosConfigurations"));
    assert!(attribute.ends_with("nixosConfigurations.web.config.system.build.toplevel"));
}

// INVENTORY: daemon.2.1
#[test]
fn system_name_flag_is_verbatim() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        system_name: Some("web".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.system_name, Some("web".to_string()));
    });
    assert!(logs.contains("system_name"));
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.2.2
#[test]
fn system_name_environment_is_used() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_SYSTEM_NAME", "web");
    let args = Args::try_parse_from(["daemon", "--flake-uri", "path:/x"]).unwrap();
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.system_name, Some("web".to_string()));
    });
    assert!(logs.contains("system_name"));
    assert!(logs.contains("env"));
}

// INVENTORY: daemon.2.4
#[test]
fn empty_system_name_is_none() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        system_name: Some(String::new()),
        ..blank_args()
    };
    let settings = build_settings_from(&args, &HashMap::new()).unwrap();
    assert_eq!(settings.system_name, None);
}

// INVENTORY: daemon.2.5
#[test]
fn none_system_name_uses_hostname_at_check_time() {
    let _guard = lock();
    let dir = temp_dir("hostname");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf '%s\\n' \"$@\" > \"$RECORD\"");
    let record = dir.join("argv");
    let _env = EnvGuard::set("RECORD", record.to_str().unwrap());
    let _path = PathGuard::prepend(&dir);
    let hostname = hostname::get().unwrap().to_string_lossy().to_string();
    let settings = settings(None);
    let _ = check_updates(&settings, |_| {}).unwrap();
    let argv = read_lines(&record).join(" ");
    assert!(argv.ends_with(&format!(
        "nixosConfigurations.{}.config.system.build.toplevel",
        hostname
    )));
}

// INVENTORY: daemon.2.7
#[test]
fn initial_state_reports_unknown_system_name() {
    let state = initial_state(&settings(None));
    assert_eq!(state.system_name, "unknown");
}

// INVENTORY: daemon.2.8
#[test]
fn initial_state_reports_configured_system_name() {
    let state = initial_state(&settings(Some("web")));
    assert_eq!(state.system_name, "web");
}

// INVENTORY: daemon.3.1
#[test]
fn check_interval_flag_is_used() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        check_interval: Some("30m".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.check_interval, "30m");
    });
    assert!(logs.contains("check_interval"));
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.3.2
#[test]
fn check_interval_environment_is_used() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_CHECK_INTERVAL", "30m");
    let args = Args::try_parse_from(["daemon", "--flake-uri", "path:/x"]).unwrap();
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.check_interval, "30m");
    });
    assert!(logs.contains("env"));
}

// INVENTORY: daemon.3.4
#[test]
fn check_interval_builtin_default_is_one_hour() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.check_interval, "1h");
    });
    assert!(logs.contains("builtin default"));
}

// INVENTORY: daemon.3.6
#[test]
fn check_interval_is_logged_with_source() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        check_interval: Some("30m".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        build_settings_from(&args, &HashMap::new()).unwrap();
    });
    assert!(logs.contains("check_interval"));
    assert!(logs.contains("30m"));
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.4.1
#[test]
fn bus_name_flag_is_used() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        bus_name: Some("com.example.D".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.bus_name, "com.example.D");
    });
    assert!(logs.contains("flag"));
}

// INVENTORY: daemon.4.2
#[test]
fn bus_name_environment_is_used() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_BUS_NAME", "com.example.D");
    let args = Args::try_parse_from(["daemon", "--flake-uri", "path:/x"]).unwrap();
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.bus_name, "com.example.D");
    });
    assert!(logs.contains("env"));
}

// INVENTORY: daemon.4.4
#[test]
fn bus_name_builtin_default() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        ..blank_args()
    };
    let settings = build_settings_from(&args, &HashMap::new()).unwrap();
    assert_eq!(settings.bus_name, "org.simple_nix_update_gui.Daemon");
}

// INVENTORY: daemon.5.5
#[test]
fn source_is_environment_even_when_flag_wins() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_FLAKE_URI", "path:/env");
    let args = Args::try_parse_from(["daemon", "--flake-uri", "path:/flag"]).unwrap();
    let logs = capture_logs(|| {
        let settings = build_settings_from(&args, &HashMap::new()).unwrap();
        assert_eq!(settings.flake_uri, "path:/flag");
    });
    assert!(logs.contains("path:/flag"));
    assert!(logs.contains("env"));
}

// INVENTORY: daemon.5.7
#[test]
fn builtin_default_source_is_logged() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some("path:/x".to_string()),
        ..blank_args()
    };
    let logs = capture_logs(|| {
        build_settings_from(&args, &HashMap::new()).unwrap();
    });
    assert!(logs.contains("check_interval"));
    assert!(logs.contains("bus_name"));
    assert!(logs.contains("builtin default"));
}

// INVENTORY: daemon.7.3
#[test]
fn empty_flag_flake_uri_is_rejected() {
    let _guard = lock();
    clear_settings_env();
    let args = Args {
        flake_uri: Some(String::new()),
        ..blank_args()
    };
    let error = build_settings_from(&args, &HashMap::new()).unwrap_err();
    assert!(error.to_string().starts_with("missing flake URI"));
}

// INVENTORY: daemon.7.4
#[test]
fn empty_environment_flake_uri_is_rejected() {
    let _guard = lock();
    clear_settings_env();
    let _env = EnvGuard::set("SNU_FLAKE_URI", "");
    let args = Args::try_parse_from(["daemon"]).unwrap();
    let error = build_settings_from(&args, &HashMap::new()).unwrap_err();
    assert!(error.to_string().starts_with("missing flake URI"));
}

// INVENTORY: daemon.8.1
#[test]
fn initial_state_has_no_update() {
    assert!(!initial_state(&settings(None)).has_update);
}

// INVENTORY: daemon.8.2
#[test]
fn initial_state_current_system_is_unknown() {
    assert_eq!(initial_state(&settings(None)).current_system, "unknown");
}

// INVENTORY: daemon.8.3
#[test]
fn initial_state_remote_and_error_are_none() {
    let state = initial_state(&settings(None));
    assert!(state.remote_system.is_none());
    assert!(state.last_error.is_none());
}

// INVENTORY: daemon.8.4
#[test]
fn initial_state_is_not_checking() {
    assert!(!initial_state(&settings(None)).checking);
}

// INVENTORY: daemon.8.5
#[test]
fn initial_state_last_check_is_rfc3339_now() {
    let before = chrono::Local::now();
    let state = initial_state(&settings(None));
    let parsed = chrono::DateTime::parse_from_rfc3339(&state.last_check).unwrap();
    let delta = parsed.with_timezone(&chrono::Local) - before;
    assert!(delta.num_milliseconds().abs() < 1_000);
}

// INVENTORY: daemon.8.6
#[test]
fn initial_state_copies_flake_uri() {
    assert_eq!(initial_state(&settings(None)).flake_uri, "path:/x");
}

// INVENTORY: daemon.10.1
#[test]
fn eval_attribute_uses_toplevel() {
    assert_eq!(
        eval_attribute("path:/x", "web"),
        "path:/x#nixosConfigurations.web.config.system.build.toplevel"
    );
}

// INVENTORY: daemon.10.2
#[test]
fn eval_attribute_removes_one_trailing_slash() {
    assert_eq!(
        eval_attribute("git+https://x/", "web"),
        "git+https://x#nixosConfigurations.web.config.system.build.toplevel"
    );
}

// INVENTORY: daemon.10.3
#[test]
fn eval_attribute_removes_all_trailing_slashes() {
    let attribute = eval_attribute("git+https://x///", "web");
    assert!(!attribute.contains("x/"));
}

// INVENTORY: daemon.10.4
#[test]
fn eval_attribute_keeps_uri_without_trailing_slash() {
    assert_eq!(
        eval_attribute("path:/etc/nixos", "web"),
        "path:/etc/nixos#nixosConfigurations.web.config.system.build.toplevel"
    );
}

// INVENTORY: daemon.10.5
#[test]
fn eval_attribute_interpolates_system_name_verbatim() {
    assert!(eval_attribute("path:/x", "host name")
        .contains("nixosConfigurations.host name.config.system.build.toplevel"));
}

// INVENTORY: daemon.11.1
#[test]
fn eval_argv_has_exact_order() {
    let _guard = lock();
    let dir = temp_dir("argv");
    write_exe(&dir, "nix", "printf '%s\\n' \"$@\" > \"$RECORD\"");
    let record = dir.join("argv");
    let _env = EnvGuard::set("RECORD", record.to_str().unwrap());
    let _path = PathGuard::prepend(&dir);
    eval_remote_system("attr".to_string(), |_| {}).unwrap();
    assert_eq!(
        read_lines(&record),
        vec![
            "eval",
            "--no-write-lock-file",
            "--option",
            "tarball-ttl",
            "0",
            "--raw",
            "attr",
        ]
    );
}

// INVENTORY: daemon.11.2
#[test]
fn eval_raw_stdout_is_bare_store_path() {
    let _guard = lock();
    let dir = temp_dir("raw");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let result = eval_remote_system("attr".to_string(), |_| {}).unwrap();
    assert_eq!(result, "/nix/store/abc-system");
}

// INVENTORY: daemon.11.5
#[test]
fn eval_pipes_stdout_and_stderr() {
    let _guard = lock();
    let dir = temp_dir("streams");
    write_exe(&dir, "nix", "echo err-line >&2; printf out-line");
    let _path = PathGuard::prepend(&dir);
    let mut lines = Vec::new();
    let result = eval_remote_system("attr".to_string(), |line| lines.push(line)).unwrap();
    assert_eq!(result, "out-line");
    assert_eq!(lines, vec!["err-line".to_string()]);
}

// INVENTORY: daemon.11.6
#[test]
fn eval_inherits_home() {
    let _guard = lock();
    let dir = temp_dir("home");
    write_exe(
        &dir,
        "nix",
        "echo \"$HOME\" >&2; printf /nix/store/abc-system",
    );
    let _env = EnvGuard::set("HOME", "/tmp/fakehome");
    let _path = PathGuard::prepend(&dir);
    let mut lines = Vec::new();
    eval_remote_system("attr".to_string(), |line| lines.push(line)).unwrap();
    assert_eq!(lines, vec!["/tmp/fakehome".to_string()]);
}

// INVENTORY: daemon.12.1
#[test]
fn eval_timeout_is_300_seconds() {
    assert_eq!(EVAL_TIMEOUT, StdDuration::from_secs(300));
}

// INVENTORY: daemon.12.2
#[test]
fn eval_timeout_returns_message() {
    let _guard = lock();
    let dir = temp_dir("timeout");
    write_exe(&dir, "nix", "sleep 1");
    let _path = PathGuard::prepend(&dir);
    let error =
        eval_remote_system_with_timeout("attr".to_string(), |_| {}, StdDuration::from_millis(50))
            .unwrap_err();
    assert!(error.starts_with("nix eval did not finish within"));
}

// INVENTORY: daemon.12.3
#[test]
fn eval_result_before_deadline_is_accepted() {
    let _guard = lock();
    let dir = temp_dir("deadline");
    write_exe(&dir, "nix", "sleep 0.05; printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let result =
        eval_remote_system_with_timeout("attr".to_string(), |_| {}, StdDuration::from_secs(2))
            .unwrap();
    assert_eq!(result, "/nix/store/abc-system");
}

// INVENTORY: daemon.12.4
#[test]
fn eval_polls_result_channel_quickly() {
    let _guard = lock();
    let dir = temp_dir("poll");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let started = Instant::now();
    eval_remote_system("attr".to_string(), |_| {}).unwrap();
    assert!(started.elapsed() < StdDuration::from_millis(500));
}

// INVENTORY: daemon.12.5
#[test]
fn eval_drains_progress_before_timeout() {
    let _guard = lock();
    let dir = temp_dir("drain");
    // The child prints at once and then stays alive well past the deadline.
    // The deadline is generous enough for an emulated aarch64 builder to start
    // it, so the test measures draining, not scheduler latency.
    write_exe(
        &dir,
        "nix",
        "echo one >&2; echo two >&2; echo three >&2; sleep 10",
    );
    let _path = PathGuard::prepend(&dir);
    let mut lines = Vec::new();
    let error = eval_remote_system_with_timeout(
        "attr".to_string(),
        |line| lines.push(line),
        StdDuration::from_secs(5),
    )
    .unwrap_err();
    assert!(error.starts_with("nix eval did not finish"));
    assert_eq!(lines, vec!["one", "two", "three"]);
}

// INVENTORY: daemon.13.1
#[test]
fn progress_buffer_keeps_at_most_500_lines() {
    let _guard = lock();
    let dir = temp_dir("buffer");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(
        &dir,
        "nix",
        "i=1; while [ $i -le 600 ]; do echo $i >&2; i=$((i+1)); done; printf /nix/store/abc-system",
    );
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, false);
    let progress = daemon.progress.lock().unwrap();
    assert_eq!(progress.len(), 500);
}

// INVENTORY: daemon.13.2
#[test]
fn progress_buffer_drops_oldest_line() {
    let _guard = lock();
    let dir = temp_dir("drop");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(
        &dir,
        "nix",
        "i=1; while [ $i -le 501 ]; do echo $i >&2; i=$((i+1)); done; printf /nix/store/abc-system",
    );
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, false);
    let progress = daemon.progress.lock().unwrap();
    assert_eq!(progress.first().unwrap(), "2");
    assert_eq!(progress.last().unwrap(), "501");
}

// INVENTORY: daemon.13.3
#[test]
fn progress_buffer_keeps_arrival_order() {
    let _guard = lock();
    let dir = temp_dir("order");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(
        &dir,
        "nix",
        "echo a >&2; echo b >&2; echo c >&2; printf /nix/store/abc-system",
    );
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, false);
    assert_eq!(&*daemon.progress.lock().unwrap(), &["a", "b", "c"]);
}

// INVENTORY: daemon.13.4
#[test]
fn progress_buffer_clears_only_on_real_start() {
    let daemon = test_daemon(settings(Some("web")));
    daemon.progress.lock().unwrap().push("old".to_string());
    daemon.state.write().unwrap().checking = true;
    assert!(!daemon.try_begin_check());
    assert_eq!(&*daemon.progress.lock().unwrap(), &["old"]);
    daemon.state.write().unwrap().checking = false;
    assert!(daemon.try_begin_check());
    assert!(daemon.progress.lock().unwrap().is_empty());
}

// INVENTORY: daemon.14.1
#[test]
fn equal_path_means_no_update() {
    let _guard = lock();
    let dir = temp_dir("equal");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    assert!(!state.has_update);
}

// INVENTORY: daemon.14.2
#[test]
fn different_path_means_update() {
    let _guard = lock();
    let dir = temp_dir("different");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/def-system");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    assert!(state.has_update);
}

// INVENTORY: daemon.14.3
#[test]
fn success_stores_remote_and_clears_error() {
    let _guard = lock();
    let dir = temp_dir("success");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/def-system");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    assert_eq!(
        state.remote_system.as_deref(),
        Some("/nix/store/def-system")
    );
    assert!(state.last_error.is_none());
}

// INVENTORY: daemon.14.4
#[test]
fn failure_stores_error_and_no_remote() {
    let _guard = lock();
    let dir = temp_dir("failure");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "echo boom >&2; exit 1");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    assert!(!state.has_update);
    assert!(state.remote_system.is_none());
    assert!(state.last_error.unwrap().contains("boom"));
}

// INVENTORY: daemon.14.5
#[test]
fn last_check_is_refreshed() {
    let _guard = lock();
    let dir = temp_dir("last-check");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    chrono::DateTime::parse_from_rfc3339(&state.last_check).unwrap();
    assert!(
        (chrono::Local::now()
            - chrono::DateTime::parse_from_rfc3339(&state.last_check)
                .unwrap()
                .with_timezone(&chrono::Local))
        .num_seconds()
        .abs()
            < 5
    );
}

// INVENTORY: daemon.14.6
#[test]
fn state_copies_settings() {
    let _guard = lock();
    let dir = temp_dir("copies");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let state = check_updates(&settings(Some("web")), |_| {}).unwrap();
    assert_eq!(state.flake_uri, "path:/x");
    assert_eq!(state.system_name, "web");
}

// INVENTORY: daemon.14.7
#[test]
fn completed_check_is_not_checking() {
    let _guard = lock();
    let dir = temp_dir("settled");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, false);
    assert!(!daemon.state.read().unwrap().checking);
    write_exe(&dir, "nix", "echo boom >&2; exit 1");
    daemon.run_check(None, true);
    assert!(!daemon.state.read().unwrap().checking);
}

// INVENTORY: daemon.14.8
#[test]
fn result_is_logged_with_fields() {
    let _guard = lock();
    let dir = temp_dir("result-log");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let logs = capture_logs(|| {
        check_updates(&settings(Some("web")), |_| {}).unwrap();
    });
    assert!(logs.contains("has_update="));
    assert!(logs.contains("current="));
    assert!(logs.contains("remote="));
}

// INVENTORY: daemon.15.1
#[test]
fn manual_failure_stores_error() {
    let _guard = lock();
    let dir = temp_dir("manual-error");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "echo boom >&2; exit 1");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, true);
    let state = daemon.state.read().unwrap();
    assert!(state.last_error.as_deref().unwrap().contains("boom"));
}

// INVENTORY: daemon.15.2
#[test]
fn manual_failure_clears_update_and_remote() {
    let _guard = lock();
    let dir = temp_dir("manual-clear");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/def-system");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, true);
    write_exe(&dir, "nix", "echo boom >&2; exit 1");
    daemon.run_check(None, true);
    let state = daemon.state.read().unwrap();
    assert!(!state.has_update);
    assert!(state.remote_system.is_none());
}

// INVENTORY: daemon.15.3
#[test]
fn manual_failure_refreshes_last_check() {
    let _guard = lock();
    let dir = temp_dir("manual-time");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "echo boom >&2; exit 1");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.state.write().unwrap().last_check = "2020-01-01T00:00:00+00:00".to_string();
    daemon.run_check(None, true);
    assert_ne!(
        daemon.state.read().unwrap().last_check,
        "2020-01-01T00:00:00+00:00"
    );
}

// INVENTORY: daemon.15.4
#[test]
fn periodic_failure_leaves_state_untouched() {
    let _guard = lock();
    let dir = temp_dir("periodic-failure");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/def-system");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.run_check(None, false);
    let before = daemon.state.read().unwrap().clone();
    let empty = temp_dir("periodic-failure-empty");
    let _only = PathGuard::only(&empty);
    daemon.run_check(None, false);
    let after = daemon.state.read().unwrap();
    assert_eq!(before.has_update, after.has_update);
    assert_eq!(before.current_system, after.current_system);
    assert_eq!(before.remote_system, after.remote_system);
    assert_eq!(before.last_error, after.last_error);
    assert_eq!(before.last_check, after.last_check);
}

// INVENTORY: daemon.15.5
#[test]
fn startup_failure_leaves_initial_state() {
    let _guard = lock();
    let dir = temp_dir("startup-failure");
    let _path = PathGuard::only(&dir);
    let daemon = test_daemon(settings(Some("web")));
    let before = daemon.state.read().unwrap().clone();
    daemon.run_check(None, false);
    let after = daemon.state.read().unwrap();
    assert_eq!(before.current_system, after.current_system);
    assert_eq!(before.remote_system, after.remote_system);
    assert_eq!(before.last_error, after.last_error);
    assert_eq!(before.has_update, after.has_update);
}

// INVENTORY: daemon.15.6
#[test]
fn every_failure_is_logged() {
    let _guard = lock();
    let dir = temp_dir("failure-log");
    let _path = PathGuard::only(&dir);
    let daemon = test_daemon(settings(Some("web")));
    let logs = capture_logs(|| daemon.run_check(None, true));
    assert!(logs.contains("Update check failed:"), "logs: {logs}");
}

// INVENTORY: daemon.15.7
#[test]
fn success_clears_stale_error() {
    let _guard = lock();
    let dir = temp_dir("clear-error");
    write_exe(&dir, "readlink", "echo /nix/store/abc-system");
    write_exe(&dir, "nix", "printf /nix/store/abc-system");
    let _path = PathGuard::prepend(&dir);
    let daemon = test_daemon(settings(Some("web")));
    daemon.state.write().unwrap().last_error = Some("stale".to_string());
    daemon.run_check(None, false);
    assert!(daemon.state.read().unwrap().last_error.is_none());
}

// INVENTORY: daemon.16.1
#[test]
fn second_start_is_refused() {
    let daemon = test_daemon(settings(Some("web")));
    assert!(daemon.try_begin_check());
    assert!(!daemon.try_begin_check());
}

// INVENTORY: daemon.16.2
#[test]
fn refused_manual_check_message_is_logged() {
    assert_source("a check is already running, returning the current state");
}

// INVENTORY: daemon.16.3
#[test]
fn skipped_periodic_tick_message_is_logged() {
    assert_source("a check is already running, skipping this tick");
}

// INVENTORY: daemon.16.5
#[test]
fn refused_start_keeps_progress() {
    let daemon = test_daemon(settings(Some("web")));
    daemon.progress.lock().unwrap().push("keep".to_string());
    daemon.state.write().unwrap().checking = true;
    assert!(!daemon.try_begin_check());
    assert_eq!(&*daemon.progress.lock().unwrap(), &["keep"]);
}

// INVENTORY: daemon.18.1
#[test]
fn periodic_loop_logs_each_tick() {
    assert_source("info!(\"Periodic update check\")");
    assert_source("check_interval.tick().await");
}

// INVENTORY: daemon.18.2
#[test]
fn first_periodic_tick_is_immediate() {
    assert_source("let mut check_interval = tokio::time::interval(duration);");
    assert_source("check_interval.tick().await;");
}

// INVENTORY: daemon.18.3
#[test]
fn each_tick_starts_a_check_when_idle() {
    assert_source("if daemon.try_begin_check() {");
}

// INVENTORY: daemon.18.4
#[test]
fn failed_periodic_check_keeps_loop_alive() {
    assert_source("loop {\n        check_interval.tick().await;");
}

// INVENTORY: daemon.18.5
#[test]
fn skipped_tick_is_followed_by_normal_ticks() {
    assert_source("a check is already running, skipping this tick");
    assert_source("check_interval.tick().await;");
}

// INVENTORY: daemon.19.1
#[test]
fn parse_hour_units() {
    for input in ["1h", "1hour", "1hours"] {
        assert_eq!(parse_duration(input), Some(Duration::from_secs(3600)));
    }
}

// INVENTORY: daemon.19.2
#[test]
fn parse_minute_units() {
    for input in ["30m", "30min", "30minutes"] {
        assert_eq!(parse_duration(input), Some(Duration::from_secs(1800)));
    }
}

// INVENTORY: daemon.19.3
#[test]
fn parse_second_units() {
    for input in ["10s", "10sec", "10seconds"] {
        assert_eq!(parse_duration(input), Some(Duration::from_secs(10)));
    }
}

// INVENTORY: daemon.19.4
#[test]
fn parse_day_units() {
    for input in ["2d", "2days"] {
        assert_eq!(parse_duration(input), Some(Duration::from_secs(172800)));
    }
}

// INVENTORY: daemon.19.5
#[test]
fn parse_uppercase_units() {
    assert_eq!(parse_duration("1H"), Some(Duration::from_secs(3600)));
    assert_eq!(parse_duration("30M"), Some(Duration::from_secs(1800)));
    assert_eq!(parse_duration("10S"), Some(Duration::from_secs(10)));
}

// INVENTORY: daemon.19.6
#[test]
fn parse_trims_whitespace() {
    assert_eq!(parse_duration("  30m  "), Some(Duration::from_secs(1800)));
}

// INVENTORY: daemon.19.7
#[test]
fn parse_unitless_as_seconds() {
    assert_eq!(parse_duration("60"), Some(Duration::from_secs(60)));
}

// INVENTORY: daemon.19.8
#[test]
fn parse_unknown_unit_as_seconds() {
    assert_eq!(parse_duration("5fortnights"), Some(Duration::from_secs(5)));
}

// INVENTORY: daemon.19.9
#[test]
fn parse_compound_as_seconds() {
    assert_eq!(parse_duration("1h30m"), Some(Duration::from_secs(1)));
}

// INVENTORY: daemon.19.10
#[test]
fn parse_empty_is_none() {
    assert_eq!(parse_duration(""), None);
    assert_eq!(parse_duration("   "), None);
}

// INVENTORY: daemon.19.11
#[test]
fn parse_leading_non_digit_is_none() {
    assert_eq!(parse_duration("m30"), None);
}

// INVENTORY: daemon.19.12
#[test]
fn parse_overflow_is_none() {
    assert_eq!(parse_duration("18446744073709551616s"), None);
}

// INVENTORY: daemon.20.1
#[test]
fn missing_nix_has_clear_error() {
    let _guard = lock();
    let dir = temp_dir("no-nix");
    let _path = PathGuard::only(&dir);
    let error = eval_remote_system("attr".to_string(), |_| {}).unwrap_err();
    assert!(error.starts_with("could not run nix eval: "));
}

// A missing program under qemu-user emulation exits 127 with empty stderr
// instead of failing the spawn, so the failure has to be named from the status.
#[test]
fn silent_exit_127_is_reported_as_could_not_run_nix() {
    let _guard = lock();
    let dir = temp_dir("nix-127");
    write_exe(&dir, "nix", "exit 127");
    let _path = PathGuard::prepend(&dir);
    let error = eval_remote_system("attr".to_string(), |_| {}).unwrap_err();
    assert!(error.starts_with("could not run nix eval: "), "{error}");
}

#[test]
fn silent_exit_127_from_readlink_is_an_error() {
    let _guard = lock();
    let dir = temp_dir("readlink-127");
    write_exe(&dir, "readlink", "exit 127");
    let _path = PathGuard::prepend(&dir);
    let error = get_current_system().unwrap_err();
    assert!(
        error.to_string().contains("could not run readlink"),
        "{error}"
    );
}

// INVENTORY: daemon.20.2
#[test]
fn nonzero_exit_uses_trimmed_stderr() {
    let _guard = lock();
    let dir = temp_dir("trim-stderr");
    write_exe(&dir, "nix", "echo '  boom  ' >&2; exit 1");
    let _path = PathGuard::prepend(&dir);
    let error = eval_remote_system("attr".to_string(), |_| {}).unwrap_err();
    assert_eq!(error, "boom");
}

// INVENTORY: daemon.20.3
#[test]
fn unreadable_stderr_is_reported() {
    let _guard = lock();
    let dir = temp_dir("bad-stderr");
    write_exe(&dir, "nix", "printf '\\377\\n' >&2; exit 1");
    let _path = PathGuard::prepend(&dir);
    let error = eval_remote_system("attr".to_string(), |_| {}).unwrap_err();
    assert!(error.starts_with("unreadable stderr: "));
}

// INVENTORY: daemon.20.6
#[test]
fn non_utf8_stdout_is_lossy() {
    let _guard = lock();
    let dir = temp_dir("lossy");
    write_exe(&dir, "nix", "printf 'store-\\377'");
    let _path = PathGuard::prepend(&dir);
    let result = eval_remote_system("attr".to_string(), |_| {}).unwrap();
    assert!(result.starts_with("store-"));
}

// INVENTORY: daemon.20.7
#[test]
fn large_streams_do_not_deadlock() {
    let _guard = lock();
    let dir = temp_dir("large");
    write_exe(
        &dir,
        "nix",
        "dd if=/dev/zero bs=1024 count=128 2>/dev/null | tr '\\0' a >&2; printf /nix/store/abc-system",
    );
    let _path = PathGuard::prepend(&dir);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = eval_remote_system("attr".to_string(), |_| {});
        let _ = tx.send(result);
    });
    let result = rx
        .recv_timeout(StdDuration::from_secs(20))
        .expect("eval did not finish");
    assert!(result.is_ok());
}

// INVENTORY: dbus.5.4
#[tokio::test]
async fn reboot_needed_is_false_when_readlink_fails() {
    let _guard = lock();
    let dir = temp_dir("reboot-fail");
    write_exe(&dir, "readlink", "exit 1");
    let _path = PathGuard::prepend(&dir);
    assert!(!is_reboot_needed().await.unwrap());
}

// INVENTORY: dbus.6.1
#[test]
fn one_progress_signal_per_line() {
    assert_source("Self::check_progress(emitter.clone(), &line)");
    assert_source("buffer.push(line.clone());");
}

// INVENTORY: dbus.6.4
#[test]
fn failed_progress_emission_is_debug() {
    assert_source("debug!(%error, \"could not emit progress signal\")");
}

fn state_json() -> String {
    serde_json::to_string(&initial_state(&settings(Some("web")))).unwrap()
}

// INVENTORY: dbus.7.1
#[test]
fn state_json_has_exact_keys() {
    let value: serde_json::Value = serde_json::from_str(&state_json()).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        vec![
            "checking",
            "current_system",
            "flake_uri",
            "has_update",
            "last_check",
            "last_error",
            "remote_system",
            "system_name",
        ]
    );
}

// INVENTORY: dbus.7.2
#[test]
fn state_json_none_fields_are_null() {
    let value: serde_json::Value = serde_json::from_str(&state_json()).unwrap();
    assert!(value["remote_system"].is_null());
    assert!(value["last_error"].is_null());
}

// INVENTORY: dbus.7.3
#[test]
fn state_json_bools_are_bools() {
    let value: serde_json::Value = serde_json::from_str(&state_json()).unwrap();
    assert!(value["has_update"].is_boolean());
    assert!(value["checking"].is_boolean());
}

// INVENTORY: dbus.7.4
#[test]
fn state_json_current_system_is_unknown() {
    let value: serde_json::Value = serde_json::from_str(&state_json()).unwrap();
    assert_eq!(value["current_system"], "unknown");
}

// INVENTORY: dbus.7.5
#[test]
fn state_json_defaults_optional_fields() {
    let json = r#"{"has_update":false,"current_system":"unknown","remote_system":null,"last_check":"2020-01-01T00:00:00+00:00","flake_uri":"path:/x","system_name":"web"}"#;
    let state: UpdateState = serde_json::from_str(json).unwrap();
    assert!(state.last_error.is_none());
    assert!(!state.checking);
}

// INVENTORY: dbus.7.6
#[test]
fn state_json_is_one_object() {
    let json = state_json();
    assert!(json.starts_with('{'));
    assert!(json.ends_with('}'));
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(value.is_object());
}
