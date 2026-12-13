{
  self,
  pkgs,
  lib,
  system,
}:
let
  machine =
    { lib, ... }:
    {
      imports = [ self.nixosModules.default ];

      services.simple-nix-update-gui = {
        enable = true;
        flakeUri = "path:/tmp/snu-flake";
        trayAutostart = false;
      };

      users.users.tester = {
        isNormalUser = true;
        uid = 1000;
      };

      environment.systemPackages = [
        pkgs.hello
        pkgs.dbus
        pkgs.jq
        pkgs.util-linux
      ];
    };

  startDaemon = ''
    machine.wait_for_unit("multi-user.target")
    machine.succeed("loginctl enable-linger tester")
    machine.wait_for_unit("user@1000.service")
    machine.succeed("mkdir -p /run/user/1000")
    machine.succeed("chown tester:users /run/user/1000")
    machine.succeed("chmod 700 /run/user/1000")
    machine.succeed("""cat > /run/user/1000/snu-call <<'EOF'
    #!/bin/sh
    export XDG_RUNTIME_DIR=/run/user/1000
    export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
    exec ${pkgs.systemd}/bin/busctl --user --json=short "$@"
    EOF
    chmod 755 /run/user/1000/snu-call
    chown tester:users /run/user/1000/snu-call
    """)
    machine.wait_until_succeeds(
        "su - tester -c 'XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus ${pkgs.systemd}/bin/systemctl --user start simple-nix-update-gui-daemon.service'",
        timeout=60,
    )
    machine.wait_until_succeeds(
        "su - tester -c 'XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus ${pkgs.systemd}/bin/systemctl --user is-active simple-nix-update-gui-daemon.service'",
        timeout=60,
    )
  '';

  stateHelper = ''
    import json

    def state():
        raw = machine.succeed(
            "su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon GetState'"
        )
        return json.loads(json.loads(raw)["data"][0])

    def call(method):
        return machine.succeed(
            "su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon " + method + "'"
        )
  '';

  mkTest =
    name: testScript:
    pkgs.testers.nixosTest {
      inherit name;
      nodes.machine = machine;
      inherit testScript;
    };
in
{
  # INVENTORY: daemon.9.1
  daemon-9-1 = mkTest "snu-daemon-9-1" ''
    start_all()
    machine.wait_for_unit("multi-user.target")
    machine.succeed("test -x /run/current-system/sw/bin/hello")
    ${startDaemon}
    ${stateHelper}
    machine.wait_until_succeeds(
        "su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon GetState' | grep -q current_system",
        timeout=120,
    )
    expected = machine.succeed("readlink /run/current-system").strip()
    machine.wait_until_succeeds(
        "test \"$(su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon GetState')\" != \"\"",
        timeout=120,
    )
    current = state()["current_system"]
    assert current == expected, (current, expected)
  '';

  # INVENTORY: daemon.9.2
  daemon-9-2 = mkTest "snu-daemon-9-2" ''
    start_all()
    machine.wait_for_unit("multi-user.target")
    system = machine.succeed("readlink -f /run/current-system").strip()
    machine.succeed("mkdir -p /nix/var/nix/profiles")
    machine.succeed(f"ln -sfn {system} /nix/var/nix/profiles/system")
    machine.succeed(
        f"${pkgs.coreutils}/bin/rm /run/current-system && "
        f"${pkgs.coreutils}/bin/mkdir -p /run/current-system && "
        f"${pkgs.coreutils}/bin/ln -s {system}/sw /run/current-system/sw"
    )
    ${startDaemon}
    ${stateHelper}
    call("CheckForUpdates")
    expected = machine.succeed("readlink -f /nix/var/nix/profiles/system").strip()
    machine.wait_until_succeeds(
        "su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon GetState' | grep -q current_system",
        timeout=120,
    )
    current = state()["current_system"]
    assert current == expected, (current, expected)
  '';

  # INVENTORY: daemon.9.3
  daemon-9-3 = mkTest "snu-daemon-9-3" ''
    start_all()
    machine.wait_for_unit("multi-user.target")
    system = machine.succeed("readlink -f /run/current-system").strip()
    machine.succeed("mkdir -p /nix/var/nix/profiles")
    machine.succeed(f"ln -sfn {system} /nix/var/nix/profiles/system")
    machine.succeed(
        f"${pkgs.coreutils}/bin/rm /run/current-system && "
        f"${pkgs.coreutils}/bin/mkdir -p /run/current-system && "
        f"${pkgs.coreutils}/bin/ln -s {system}/sw /run/current-system/sw"
    )
    ${startDaemon}
    ${stateHelper}
    machine.wait_until_succeeds(
        "su - tester -c '/run/user/1000/snu-call call org.simple_nix_update_gui.Daemon /org/simple_nix_update_gui/Daemon org.simple_nix_update_gui.Daemon GetState' | grep -q current_system",
        timeout=120,
    )
    snapshot = state()
    expected = machine.succeed("readlink -f /nix/var/nix/profiles/system").strip()
    assert snapshot["current_system"] == expected, (snapshot, expected)
    assert snapshot["current_system"] != "unknown", snapshot
  '';

  # INVENTORY: dbus.5.1
  dbus-5-1 = mkTest "snu-dbus-5-1" ''
    start_all()
    ${startDaemon}
    ${stateHelper}
    machine.succeed("nix-env -p /nix/var/nix/profiles/system --set ${pkgs.coreutils}")
    booted = machine.succeed("readlink /run/booted-system").strip()
    profile = machine.succeed("readlink -f /nix/var/nix/profiles/system").strip()
    assert booted != profile, (booted, profile)
    result = json.loads(call("IsRebootNeeded"))
    assert result["data"][0] is True, result
  '';

  # INVENTORY: dbus.5.2
  dbus-5-2 = mkTest "snu-dbus-5-2" ''
    start_all()
    ${startDaemon}
    ${stateHelper}
    booted = machine.succeed("readlink /run/booted-system").strip()
    machine.succeed("mkdir -p /nix/var/nix/profiles")
    machine.succeed(f"ln -sfn {booted} /nix/var/nix/profiles/system")
    profile = machine.succeed("readlink -f /nix/var/nix/profiles/system").strip()
    assert booted == profile, (booted, profile)
    result = json.loads(call("IsRebootNeeded"))
    assert result["data"][0] is False, result
  '';
}
