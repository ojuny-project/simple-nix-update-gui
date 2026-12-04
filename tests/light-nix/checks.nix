{
  self,
  pkgs,
  lib,
  source,
}:
let
  system = pkgs.stdenv.hostPlatform.system;
  otherSystem = if system == "x86_64-linux" then "aarch64-linux" else "x86_64-linux";

  binaryInfo = builtins.fromJSON (builtins.readFile (source + "/binary-url.json"));
  latestTag = binaryInfo.latest;
  latestRelease = binaryInfo.releases.${latestTag};
  latestPackage = latestRelease.packages."simple-nix-update-gui";

  guiPackage = self.packages.${system}.gui;
  daemonPackage = self.packages.${system}.daemon;
  devShell = self.devShells.${system}.default;
  binaryPackage = self.packages.${system}.simple-nix-update-gui-binary;
  binaryDaemonPackage = self.packages.${system}.simple-nix-update-gui-daemon-binary;

  flakeText = builtins.readFile (source + "/flake.nix");
  binaryText = builtins.readFile (source + "/nix/binary.nix");
  releaseWorkflow = builtins.readFile (source + "/.github/workflows/release.yml");
  scriptsText = builtins.readFile (source + "/scripts/gen-options.sh");
  optionsText = builtins.readFile (source + "/OPTIONS.md");

  buildTools = [
    pkgs.coreutils
    pkgs.diffutils
    pkgs.findutils
    pkgs.gnugrep
    pkgs.gnused
  ];

  check =
    name: ok:
    pkgs.runCommand "light-nix-${name}" { } (
      if ok then
        "touch $out"
      else
        ''
          echo "light-nix ${name} failed" >&2
          exit 1
        ''
    );

  runCheck =
    name: extra: script:
    pkgs.runCommand "light-nix-${name}" {
      nativeBuildInputs = buildTools ++ extra;
    } script;

  pass =
    name:
    runCheck name [ ] ''
      touch $out
    '';

  hasAll = needles: haystack: lib.all (needle: lib.hasInfix needle haystack) needles;

  # --- module evaluation -----------------------------------------------------

  moduleStub = {
    config,
    lib,
    pkgs,
    ...
  }: {
    options = {
      environment.systemPackages = lib.mkOption {
        type = lib.types.listOf lib.types.package;
        default = [ ];
      };
      environment.etc = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              text = lib.mkOption {
                type = lib.types.lines;
                default = "";
              };
              source = lib.mkOption {
                type = lib.types.nullOr lib.types.path;
                default = null;
              };
            };
          }
        );
        default = { };
      };
      systemd.user.services = lib.mkOption {
        type = lib.types.attrsOf (
          lib.types.submodule {
            options = {
              description = lib.mkOption {
                type = lib.types.str;
                default = "";
              };
              wantedBy = lib.mkOption {
                type = lib.types.listOf lib.types.str;
                default = [ ];
              };
              unitConfig = lib.mkOption {
                type = lib.types.attrsOf lib.types.anything;
                default = { };
              };
              serviceConfig = lib.mkOption {
                type = lib.types.attrsOf lib.types.anything;
                default = { };
              };
            };
          }
        );
        default = { };
      };
      systemd.services = lib.mkOption {
        type = lib.types.attrsOf lib.types.anything;
        default = { };
      };
      security.polkit.extraConfig = lib.mkOption {
        type = lib.types.lines;
        default = "";
      };
      networking.hostName = lib.mkOption {
        type = lib.types.str;
        default = "nixos";
      };
      dbus.packages = lib.mkOption {
        type = lib.types.listOf lib.types.package;
        default = [ ];
      };
    };
  };

  moduleEval = extra: (lib.evalModules {
    modules = [
      self.nixosModules.default
      moduleStub
      extra
    ];
    specialArgs = { inherit pkgs; };
  }).config;

  moduleOptions = (lib.evalModules {
    modules = [
      self.nixosModules.default
      moduleStub
    ];
    specialArgs = { inherit pkgs; };
  }).options;

  svc = "services.simple-nix-update-gui";
  base = {
    services.simple-nix-update-gui.enable = true;
    services.simple-nix-update-gui.flakeUri = "path:/srv/cfg";
  };

  withService =
    attrs:
    base
    // {
      services.simple-nix-update-gui = base.services.simple-nix-update-gui // attrs;
    };

  cfgDefault = moduleEval base;
  cfgOff = moduleEval { services.simple-nix-update-gui.enable = false; };
  cfgHostWeb = moduleEval (base // { networking.hostName = "web"; });
  cfgHostWeb2 = moduleEval (base // { networking.hostName = "web2"; });
  cfgSystemDb = moduleEval (withService { systemName = "db"; });
  cfgPackageHello = moduleEval (withService { package = pkgs.hello; });
  cfgDaemonHello = moduleEval (withService { daemonPackage = pkgs.hello; });
  cfgIntervalBogus = moduleEval (withService { checkInterval = "bogus"; });
  cfgAutoFalse = moduleEval (withService { autoNotify = false; });
  cfgNomFalse = moduleEval (withService { useNom = false; });
  cfgCloneCustom = moduleEval (withService { clonePath = "$HOME/custom"; });
  cfgTrayFalse = moduleEval (withService { trayAutostart = false; });
  cfgAll = moduleEval (
    withService {
      flakeUri = "git+https://x/r?a=1&b=2";
      systemName = "web host";
      checkInterval = "30m";
      busName = "com.example.D";
      clonePath = "/srv/c";
    }
  );

  cfgDesktop = moduleEval (withService { clonePath = "/srv/c"; });
  cfgHelloDesktop = moduleEval (
    withService {
      package = pkgs.hello;
      clonePath = "/srv/c";
    }
  );
  cfgSystemDbDesktop = moduleEval (
    withService {
      systemName = "db";
      clonePath = "/srv/c";
    }
  );
  cfgAutoFalseDesktop = moduleEval (
    withService {
      autoNotify = false;
      clonePath = "/srv/c";
    }
  );
  cfgNomFalseDesktop = moduleEval (
    withService {
      useNom = false;
      clonePath = "/srv/c";
    }
  );

  configurationOf = cfg: cfg.services.simple-nix-update-gui;
  systemNameOf = cfg: let c = configurationOf cfg; in if c.systemName == null then cfg.networking.hostName else c.systemName;
  daemonUnit = cfg: cfg.systemd.user.services.simple-nix-update-gui-daemon;
  trayUnit = cfg: cfg.systemd.user.services.simple-nix-update-gui-tray;
  unitEnv = unit: unit.serviceConfig.Environment;
  hasEnv = unit: entry: lib.elem entry (unitEnv unit);
  settingsText = cfg: cfg.environment.etc."simple-nix-update-gui/settings.env".text;
  packageNames = cfg: map (package: package.name or "") cfg.environment.systemPackages;
  packageDrvs = cfg: map (package: package.drvPath) cfg.environment.systemPackages;
  desktopItem =
    cfg:
    lib.findFirst (package: (package.name or "") == "simple-nix-update-gui.desktop") null
      cfg.environment.systemPackages;

  cliFlags =
    cfg:
    let
      c = configurationOf cfg;
      name = systemNameOf cfg;
    in
    [
      "--flake-uri=\"${c.flakeUri}\""
      "--system-name=\"${name}\""
      "--use-nom=\"${lib.boolToString c.useNom}\""
      "--auto-notify=\"${lib.boolToString c.autoNotify}\""
      "--check-interval=\"${c.checkInterval}\""
      "--bus-name=\"${c.busName}\""
      "--clone-path=\"${c.clonePath}\""
    ];

  unitFlags =
    cfg:
    let
      c = configurationOf cfg;
      name = systemNameOf cfg;
    in
    [
      "\"--flake-uri=${c.flakeUri}\""
      "\"--system-name=${name}\""
      "\"--use-nom=${lib.boolToString c.useNom}\""
      "\"--auto-notify=${lib.boolToString c.autoNotify}\""
      "\"--check-interval=${c.checkInterval}\""
      "\"--bus-name=${c.busName}\""
      "\"--clone-path=${c.clonePath}\""
    ];

  pathEntry =
    unit:
    lib.findFirst (entry: lib.hasPrefix "PATH=" entry) "" (unitEnv unit);

  asset = ./fixtures/asset.sh;
  assetNoStartup = ./fixtures/asset-no-startup.sh;
  assetNoShare = ./fixtures/asset-no-share.sh;

  fixture =
    {
      asset,
      file ? "simple-nix-update-gui.bin",
      program ? "simple-nix-update-gui",
      infoSystem ? system,
      postInstall ? "",
    }:
    pkgs.callPackage ../../nix/binary.nix {
      name = "simple-nix-update-gui";
      inherit file program postInstall;
      fetchurl = args: pkgs.runCommand args.name { } "cp ${asset} $out";
      info = {
        repo = "probe/repo";
        system = infoSystem;
        tag = "v0.1.1";
        version = "0.1.1";
        url = "file://fixture";
        hash = "";
      };
    };

  fixtureMatching = fixture { inherit asset; };

  desktopFileCheck =
    name: cfg: extra: script:
    runCheck name [ ] ''
      desktop=${toString (desktopItem cfg)}
      file="$desktop/share/applications/simple-nix-update-gui.desktop"
      ${extra}
      ${script}
      touch $out
    '';
in
{
  # INVENTORY: module.1.1
  module-1-1 = check "module-1-1" (
    moduleOptions.services.simple-nix-update-gui.enable.type.description == "boolean"
    && moduleOptions.services.simple-nix-update-gui.enable.default == false
  );

  # INVENTORY: module.1.2
  module-1-2 = check "module-1-2" (
    lib.any (name: name == "simple-nix-update-gui.desktop") (packageNames cfgDefault)
    && cfgDefault.systemd.user.services ? simple-nix-update-gui-daemon
    && cfgDefault.systemd.user.services ? simple-nix-update-gui-tray
    && cfgDefault.security.polkit.extraConfig != ""
  );

  # INVENTORY: module.1.3
  module-1-3 = check "module-1-3" (
    !lib.any (name: name == "simple-nix-update-gui.desktop") (packageNames cfgOff)
    && !(cfgOff.systemd.user.services ? simple-nix-update-gui-daemon)
    && !(cfgOff.systemd.user.services ? simple-nix-update-gui-tray)
    && cfgOff.security.polkit.extraConfig == ""
  );

  # INVENTORY: module.2.1
  module-2-1 = check "module-2-1" (
    (configurationOf cfgDefault).package.drvPath == self.packages.${system}.gui.drvPath
  );

  # INVENTORY: module.2.2
  module-2-2 = check "module-2-2" (
    lib.any (name: lib.hasPrefix "hello-" name) (packageNames cfgPackageHello)
    && !lib.elem self.packages.${system}.gui.drvPath (packageDrvs cfgPackageHello)
  );

  # INVENTORY: module.2.3
  module-2-3 = desktopFileCheck "module-2-3" cfgHelloDesktop "" ''
    grep -q '^Exec=${pkgs.hello}/bin/' "$file"
  '';

  # INVENTORY: module.2.4
  module-2-4 = check "module-2-4" (
    moduleOptions.services.simple-nix-update-gui.package.type.description == "package"
  );

  # INVENTORY: module.2.5
  module-2-5 = check "module-2-5" (
    (configurationOf cfgDefault).package.name == "simple-nix-update-gui-0.1.0"
  );

  # INVENTORY: module.3.1
  module-3-1 = check "module-3-1" (
    (configurationOf cfgDefault).daemonPackage.drvPath == self.packages.${system}.daemon.drvPath
  );

  # INVENTORY: module.3.2
  module-3-2 = check "module-3-2" (
    (daemonUnit cfgDaemonHello).serviceConfig.ExecStart == "${pkgs.hello}/bin/simple-nix-update-gui-daemon"
  );

  # INVENTORY: module.3.3
  module-3-3 = check "module-3-3" (
    moduleOptions.services.simple-nix-update-gui.daemonPackage.type.description == "package"
  );

  # INVENTORY: module.3.4
  module-3-4 = check "module-3-4" (
    (configurationOf cfgDefault).daemonPackage.name == "simple-nix-update-gui-daemon-0.1.0"
  );

  # INVENTORY: module.3.5
  module-3-5 = check "module-3-5" (
    (configurationOf cfgDaemonHello).package.drvPath == self.packages.${system}.gui.drvPath
    && (configurationOf cfgDaemonHello).daemonPackage.drvPath == pkgs.hello.drvPath
  );

  # INVENTORY: module.4.1
  module-4-1 = check "module-4-1" (
    !(builtins.tryEval (
      builtins.deepSeq (moduleEval { services.simple-nix-update-gui.enable = true; }).environment.etc true
    )).success
  );

  # INVENTORY: module.4.2
  module-4-2 = desktopFileCheck "module-4-2" cfgDesktop "" ''
    grep -Fq -- '--flake-uri="path:/srv/cfg"' "$file"
  '';

  # INVENTORY: module.4.3
  module-4-3 = check "module-4-3" (
    lib.hasInfix "SNU_FLAKE_URI=path:/srv/cfg" (settingsText cfgDefault)
  );

  # INVENTORY: module.4.4
  module-4-4 = check "module-4-4" (
    hasEnv (daemonUnit cfgDefault) "SNU_FLAKE_URI=path:/srv/cfg"
    && hasEnv (trayUnit cfgDefault) "SNU_FLAKE_URI=path:/srv/cfg"
  );

  # INVENTORY: module.4.5
  module-4-5 = check "module-4-5" (
    lib.hasInfix "\"--flake-uri=path:/srv/cfg\"" (trayUnit cfgDefault).serviceConfig.ExecStart
  );

  # INVENTORY: module.5.1
  module-5-1 = check "module-5-1" (
    moduleOptions.services.simple-nix-update-gui.systemName.type.description == "null or string"
    && moduleOptions.services.simple-nix-update-gui.systemName.default == null
  );

  # INVENTORY: module.5.2
  module-5-2 = check "module-5-2" (
    hasEnv (daemonUnit cfgHostWeb) "SNU_SYSTEM_NAME=web"
  );

  # INVENTORY: module.5.3
  module-5-3 = check "module-5-3" (
    (configurationOf cfgSystemDb).systemName == "db"
  );

  # INVENTORY: module.5.4
  module-5-4 = check "module-5-4" (
    lib.hasInfix "SNU_SYSTEM_NAME=db" (settingsText cfgSystemDb)
    && hasEnv (daemonUnit cfgSystemDb) "SNU_SYSTEM_NAME=db"
    && hasEnv (trayUnit cfgSystemDb) "SNU_SYSTEM_NAME=db"
  );

  # INVENTORY: module.5.5
  module-5-5 = desktopFileCheck "module-5-5" cfgSystemDbDesktop "" ''
    grep -Fq -- '--system-name="db"' "$file"
    grep -Fq -- '"--system-name=db"' ${pkgs.writeText "tray-exec" (trayUnit cfgSystemDb).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.5.6
  module-5-6 = check "module-5-6" (
    lib.hasInfix "SNU_SYSTEM_NAME=web\n" (settingsText cfgHostWeb)
    && lib.hasInfix "SNU_SYSTEM_NAME=web2\n" (settingsText cfgHostWeb2)
  );

  # INVENTORY: module.6.1
  module-6-1 = check "module-6-1" (
    (configurationOf cfgDefault).busName == "org.simple_nix_update_gui.Daemon"
  );

  # INVENTORY: module.6.2
  module-6-2 = check "module-6-2" (
    moduleOptions.services.simple-nix-update-gui.busName.type.description == "string"
  );

  # INVENTORY: module.6.3
  module-6-3 = check "module-6-3" (
    (daemonUnit cfgAll).serviceConfig.BusName == "com.example.D"
  );

  # INVENTORY: module.6.4
  module-6-4 = check "module-6-4" (
    lib.hasInfix "SNU_BUS_NAME=com.example.D" (settingsText cfgAll)
    && hasEnv (daemonUnit cfgAll) "SNU_BUS_NAME=com.example.D"
    && hasEnv (trayUnit cfgAll) "SNU_BUS_NAME=com.example.D"
  );

  # INVENTORY: module.6.5
  module-6-5 = desktopFileCheck "module-6-5" cfgAll "" ''
    grep -Fq -- '--bus-name="com.example.D"' "$file"
    grep -Fq -- '"--bus-name=com.example.D"' ${pkgs.writeText "tray-exec" (trayUnit cfgAll).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.6.6
  module-6-6 = check "module-6-6" (
    !lib.hasInfix "org.simple_nix_update_gui.Daemon" (settingsText cfgAll)
    && !hasEnv (daemonUnit cfgAll) "SNU_BUS_NAME=org.simple_nix_update_gui.Daemon"
    && !hasEnv (trayUnit cfgAll) "SNU_BUS_NAME=org.simple_nix_update_gui.Daemon"
  );

  # INVENTORY: module.7.1
  module-7-1 = check "module-7-1" (
    (configurationOf cfgDefault).checkInterval == "1h"
  );

  # INVENTORY: module.7.2
  module-7-2 = check "module-7-2" (
    moduleOptions.services.simple-nix-update-gui.checkInterval.type.description == "string"
    && moduleOptions.services.simple-nix-update-gui.checkInterval.example == "30m"
  );

  # INVENTORY: module.7.3
  module-7-3 = check "module-7-3" (
    hasEnv (daemonUnit cfgAll) "SNU_CHECK_INTERVAL=30m"
    && hasEnv (trayUnit cfgAll) "SNU_CHECK_INTERVAL=30m"
  );

  # INVENTORY: module.7.4
  module-7-4 = check "module-7-4" (
    lib.hasInfix "SNU_CHECK_INTERVAL=30m" (settingsText cfgAll)
  );

  # INVENTORY: module.7.5
  module-7-5 = desktopFileCheck "module-7-5" cfgAll "" ''
    grep -Fq -- '30m' "$file"
    grep -Fq -- '30m' ${pkgs.writeText "tray-exec" (trayUnit cfgAll).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.7.6
  module-7-6 = check "module-7-6" (
    (configurationOf cfgIntervalBogus).checkInterval == "bogus"
    && builtins.isString (settingsText cfgIntervalBogus)
  );

  # INVENTORY: module.8.1
  module-8-1 = check "module-8-1" (
    moduleOptions.services.simple-nix-update-gui.autoNotify.type.description == "boolean"
    && moduleOptions.services.simple-nix-update-gui.autoNotify.default == true
  );

  # INVENTORY: module.8.2
  module-8-2 = check "module-8-2" (
    lib.hasInfix "SNU_AUTO_NOTIFY=false" (settingsText cfgAutoFalse)
  );

  # INVENTORY: module.8.3
  module-8-3 = desktopFileCheck "module-8-3" cfgAutoFalseDesktop "" ''
    grep -Fq -- '--auto-notify="false"' "$file"
    grep -Fq -- '"--auto-notify=false"' ${pkgs.writeText "tray-exec" (trayUnit cfgAutoFalse).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.8.4
  module-8-4 = check "module-8-4" (
    lib.hasInfix "SNU_AUTO_NOTIFY=true" (settingsText cfgDefault)
    && lib.hasInfix "--auto-notify=\"true\"" (lib.concatStringsSep " " (cliFlags cfgDefault))
    && lib.hasInfix "\"--auto-notify=true\"" (trayUnit cfgDefault).serviceConfig.ExecStart
  );

  # INVENTORY: module.8.5
  module-8-5 = check "module-8-5" (
    hasEnv (daemonUnit cfgAutoFalse) "SNU_AUTO_NOTIFY=false"
  );

  # INVENTORY: module.9.1
  module-9-1 = check "module-9-1" (
    moduleOptions.services.simple-nix-update-gui.useNom.type.description == "boolean"
    && moduleOptions.services.simple-nix-update-gui.useNom.default == true
  );

  # INVENTORY: module.9.2
  module-9-2 = check "module-9-2" (
    lib.hasInfix "SNU_USE_NOM=false" (settingsText cfgNomFalse)
  );

  # INVENTORY: module.9.3
  module-9-3 = desktopFileCheck "module-9-3" cfgNomFalseDesktop "" ''
    grep -Fq -- '--use-nom="false"' "$file"
    grep -Fq -- '"--use-nom=false"' ${pkgs.writeText "tray-exec" (trayUnit cfgNomFalse).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.9.4
  module-9-4 = check "module-9-4" (
    lib.hasInfix "SNU_USE_NOM=false" (settingsText cfgNomFalse)
    && lib.hasInfix "\"--use-nom=false\"" (trayUnit cfgNomFalse).serviceConfig.ExecStart
  );

  # INVENTORY: module.9.5
  module-9-5 = check "module-9-5" (
    lib.any (name: lib.hasPrefix "nix-output-monitor-" name) (packageNames cfgNomFalse)
  );

  # INVENTORY: module.10.1
  module-10-1 = check "module-10-1" (
    (configurationOf cfgDefault).clonePath == "$HOME/repos/nix-config"
  );

  # INVENTORY: module.10.2
  module-10-2 = check "module-10-2" (
    lib.hasInfix "SNU_CLONE_PATH=\$HOME/custom" (settingsText cfgCloneCustom)
    && lib.hasInfix "\"--clone-path=\$HOME/custom\"" (trayUnit cfgCloneCustom).serviceConfig.ExecStart
  );

  # INVENTORY: module.10.3
  module-10-3 = check "module-10-3" (
    lib.hasInfix "SNU_CLONE_PATH=/srv/c" (settingsText cfgAll)
    && hasEnv (trayUnit cfgAll) "SNU_CLONE_PATH=/srv/c"
  );

  # INVENTORY: module.10.4
  module-10-4 = desktopFileCheck "module-10-4" cfgAll "" ''
    grep -Fq -- '--clone-path="/srv/c"' "$file"
    grep -Fq -- '"--clone-path=/srv/c"' ${pkgs.writeText "tray-exec" (trayUnit cfgAll).serviceConfig.ExecStart}
  '';

  # INVENTORY: module.10.5
  module-10-5 = check "module-10-5" (
    moduleOptions.services.simple-nix-update-gui.clonePath.type.description == "string"
  );

  # INVENTORY: module.10.6
  module-10-6 = check "module-10-6" (
    lib.hasInfix "SNU_CLONE_PATH=/srv/c" (settingsText cfgAll)
    && lib.hasInfix "--clone-path=\"/srv/c\"" (lib.concatStringsSep " " (cliFlags cfgAll))
  );

  # INVENTORY: module.11.1
  module-11-1 = check "module-11-1" (
    moduleOptions.services.simple-nix-update-gui.trayAutostart.type.description == "boolean"
    && moduleOptions.services.simple-nix-update-gui.trayAutostart.default == true
  );

  # INVENTORY: module.11.4
  module-11-4 = check "module-11-4" (
    lib.any (name: name == "simple-nix-update-gui.desktop") (packageNames cfgTrayFalse)
  );

  # INVENTORY: module.11.5
  module-11-5 = check "module-11-5" (
    daemonUnit cfgDefault == daemonUnit cfgTrayFalse
  );

  # INVENTORY: module.12.1
  module-12-1 = desktopFileCheck "module-12-1" cfgDesktop "" ''
    test -f "$file"
    grep -qx 'Name=Simple Nix Update GUI' "$file"
  '';

  # INVENTORY: module.12.2
  module-12-2 = desktopFileCheck "module-12-2" cfgAll "" ''
    grep -q '^Exec=${(configurationOf cfgAll).package}/bin/simple-nix-update-gui ' "$file"
    grep -Fq -- '${lib.concatStringsSep " " (cliFlags cfgAll)}' "$file"
  '';

  # INVENTORY: module.12.3
  module-12-3 = desktopFileCheck "module-12-3" cfgDesktop "" ''
    grep -qx 'Icon=system-software-update' "$file"
  '';

  # INVENTORY: module.12.4
  module-12-4 = desktopFileCheck "module-12-4" cfgDesktop "" ''
    grep -qx 'Comment=Simple NixOS update GUI' "$file"
  '';

  # INVENTORY: module.12.5
  module-12-5 = desktopFileCheck "module-12-5" cfgDesktop "" ''
    grep -q '^Categories=System;Utility' "$file"
  '';

  # INVENTORY: module.12.6
  module-12-6 = desktopFileCheck "module-12-6" cfgDesktop "" ''
    grep -qx 'Terminal=false' "$file"
  '';

  # INVENTORY: module.12.7
  module-12-7 = check "module-12-7" (
    lib.any (name: name == "simple-nix-update-gui.desktop") (packageNames cfgDefault)
  );

  # INVENTORY: module.13.1
  module-13-1 = check "module-13-1" (
    cfgDefault.environment.etc ? "simple-nix-update-gui/settings.env"
    && lib.hasInfix "SNU_FLAKE_URI=path:/srv/cfg" (settingsText cfgDefault)
  );

  # INVENTORY: module.13.2
  module-13-2 = check "module-13-2" (
    let
      text = settingsText cfgAll;
      lines = lib.filter (line: line != "") (lib.splitString "\n" text);
    in
    lib.length lines == 7 && lib.hasSuffix "\n" text
  );

  # INVENTORY: module.13.3
  module-13-3 = check "module-13-3" (
    lib.hasInfix "SNU_AUTO_NOTIFY=true" (settingsText cfgDefault)
    && lib.hasInfix "SNU_USE_NOM=true" (settingsText cfgDefault)
    && lib.hasInfix "SNU_AUTO_NOTIFY=false" (settingsText cfgAutoFalse)
    && lib.hasInfix "SNU_USE_NOM=false" (settingsText cfgNomFalse)
  );

  # INVENTORY: module.13.4
  module-13-4 = check "module-13-4" (
    !(cfgOff.environment.etc ? "simple-nix-update-gui/settings.env")
  );

  # INVENTORY: module.13.5
  module-13-5 = check "module-13-5" (
    !lib.hasInfix "SNU_TRAY" (settingsText cfgDefault)
  );

  # INVENTORY: module.13.6
  module-13-6 = check "module-13-6" (
    let
      lines = lib.filter (line: line != "") (lib.splitString "\n" (settingsText cfgAll));
    in
    lib.all (line: hasEnv (daemonUnit cfgAll) line) lines
  );

  # INVENTORY: module.14.1
  module-14-1 = check "module-14-1" (
    cfgDefault.systemd.user.services ? simple-nix-update-gui-daemon
    && !(cfgDefault.systemd.services ? simple-nix-update-gui-daemon)
  );

  # INVENTORY: module.14.2
  module-14-2 = check "module-14-2" (
    (daemonUnit cfgDefault).description == "Simple Nix update GUI state daemon"
  );

  # INVENTORY: module.14.3
  module-14-3 = check "module-14-3" (
    (daemonUnit cfgDefault).wantedBy == [ "default.target" ]
  );

  # INVENTORY: module.14.4
  module-14-4 = check "module-14-4" (
    toString (daemonUnit cfgDefault).unitConfig.StartLimitIntervalSec == "300"
    && toString (daemonUnit cfgDefault).unitConfig.StartLimitBurst == "5"
  );

  # INVENTORY: module.14.5
  module-14-5 = check "module-14-5" (
    (daemonUnit cfgDefault).serviceConfig.Type == "dbus"
    && (daemonUnit cfgDefault).serviceConfig.BusName == "org.simple_nix_update_gui.Daemon"
  );

  # INVENTORY: module.14.6
  module-14-6 = check "module-14-6" (
    (daemonUnit cfgDefault).serviceConfig.Restart == "on-failure"
    && (daemonUnit cfgDefault).serviceConfig.RestartSec == "60s"
  );

  # INVENTORY: module.14.7
  module-14-7 = check "module-14-7" (
    lib.all (entry: hasEnv (daemonUnit cfgAll) entry) [
      "SNU_FLAKE_URI=git+https://x/r?a=1&b=2"
      "SNU_SYSTEM_NAME=web host"
      "SNU_CHECK_INTERVAL=30m"
      "SNU_BUS_NAME=com.example.D"
      "SNU_AUTO_NOTIFY=true"
      "SNU_USE_NOM=true"
      "SNU_CLONE_PATH=/srv/c"
      "RUST_BACKTRACE=1"
    ]
    && lib.hasPrefix "PATH=" (pathEntry (daemonUnit cfgAll))
  );

  # INVENTORY: module.14.8
  module-14-8 = check "module-14-8" (
    lib.hasSuffix "bin/simple-nix-update-gui-daemon" (daemonUnit cfgDefault).serviceConfig.ExecStart
  );

  # INVENTORY: module.14.9
  module-14-9 = check "module-14-9" (
    !lib.hasInfix "network-online.target" (lib.concatStringsSep " " (daemonUnit cfgDefault).wantedBy)
    && !lib.hasInfix "network-online.target" (lib.concatStringsSep " " ((daemonUnit cfgDefault).after or [ ]))
  );

  # INVENTORY: module.15.1
  module-15-1 = check "module-15-1" (
    cfgDefault.systemd.user.services ? simple-nix-update-gui-tray
    && !(cfgTrayFalse.systemd.user.services ? simple-nix-update-gui-tray)
  );

  # INVENTORY: module.15.2
  module-15-2 = check "module-15-2" (
    (trayUnit cfgDefault).description == "Simple Nix update GUI tray icon"
  );

  # INVENTORY: module.15.3
  module-15-3 = check "module-15-3" (
    (trayUnit cfgDefault).wantedBy == [ "default.target" ]
  );

  # INVENTORY: module.15.4
  module-15-4 = check "module-15-4" (
    toString (trayUnit cfgDefault).unitConfig.StartLimitIntervalSec == "600"
    && toString (trayUnit cfgDefault).unitConfig.StartLimitBurst == "30"
  );

  # INVENTORY: module.15.5
  module-15-5 = check "module-15-5" (
    (trayUnit cfgDefault).unitConfig.PartOf == "graphical-session.target"
    && (trayUnit cfgDefault).unitConfig.After == "graphical-session.target"
  );

  # INVENTORY: module.15.6
  module-15-6 = check "module-15-6" (
    (trayUnit cfgDefault).serviceConfig.Restart == "on-failure"
    && (trayUnit cfgDefault).serviceConfig.RestartSec == "10s"
  );

  # INVENTORY: module.15.7
  module-15-7 = check "module-15-7" (
    lib.all (entry: hasEnv (trayUnit cfgAll) entry) [
      "SNU_FLAKE_URI=git+https://x/r?a=1&b=2"
      "SNU_SYSTEM_NAME=web host"
      "SNU_CHECK_INTERVAL=30m"
      "SNU_BUS_NAME=com.example.D"
      "SNU_AUTO_NOTIFY=true"
      "SNU_USE_NOM=true"
      "SNU_CLONE_PATH=/srv/c"
    ]
    && lib.hasPrefix "PATH=" (pathEntry (trayUnit cfgAll))
  );

  # INVENTORY: module.15.8
  module-15-8 = check "module-15-8" (
    lib.hasSuffix " --tray" (trayUnit cfgAll).serviceConfig.ExecStart
    && lib.hasPrefix "${(configurationOf cfgAll).package}/bin/simple-nix-update-gui " (trayUnit cfgAll).serviceConfig.ExecStart
    && lib.hasInfix (lib.concatStringsSep " " (unitFlags cfgAll)) (trayUnit cfgAll).serviceConfig.ExecStart
  );

  # INVENTORY: module.16.1
  module-16-1 = check "module-16-1" (
    lib.hasInfix "polkit.addRule" cfgDefault.security.polkit.extraConfig
  );

  # INVENTORY: module.16.2
  module-16-2 = check "module-16-2" (
    lib.hasInfix "subject.isInGroup(\"wheel\")" cfgDefault.security.polkit.extraConfig
  );

  # INVENTORY: module.16.3
  module-16-3 = check "module-16-3" (
    lib.hasInfix "org.freedesktop.login1.reboot\"" cfgDefault.security.polkit.extraConfig
    && lib.hasInfix "org.freedesktop.login1.reboot-multiple-sessions" cfgDefault.security.polkit.extraConfig
  );

  # INVENTORY: module.16.4
  module-16-4 = check "module-16-4" (
    lib.hasInfix "org.freedesktop.login1.power-off\"" cfgDefault.security.polkit.extraConfig
    && lib.hasInfix "org.freedesktop.login1.power-off-multiple-sessions" cfgDefault.security.polkit.extraConfig
  );

  # INVENTORY: module.16.5
  module-16-5 = check "module-16-5" (
    lib.hasInfix "polkit.Result.YES" cfgDefault.security.polkit.extraConfig
  );

  # INVENTORY: module.16.6
  module-16-6 = runCheck "module-16-6" [ ] ''
    rule=${pkgs.writeText "polkit-rule" cfgDefault.security.polkit.extraConfig}
    actions=$(sed -n '/subject.isInGroup("wheel")/,/^});/p' "$rule" | grep -o 'action.id == "[^"]*"' | sort -u)
    expected=$(printf '%s\n' \
      'action.id == "org.freedesktop.login1.power-off"' \
      'action.id == "org.freedesktop.login1.power-off-multiple-sessions"' \
      'action.id == "org.freedesktop.login1.reboot"' \
      'action.id == "org.freedesktop.login1.reboot-multiple-sessions"' | sort -u)
    [ "$actions" = "$expected" ]
    touch $out
  '';

  # INVENTORY: module.16.7
  module-16-7 = check "module-16-7" (
    cfgOff.security.polkit.extraConfig == ""
  );

  # INVENTORY: module.17.1
  module-17-1 = check "module-17-1" (
    lib.any (name: lib.hasPrefix "nix-output-monitor-" name) (packageNames cfgDefault)
  );

  # INVENTORY: module.17.2
  module-17-2 = check "module-17-2" (
    lib.any (name: lib.hasPrefix "hello-" name) (packageNames cfgPackageHello)
  );

  # INVENTORY: module.17.4
  module-17-4 = check "module-17-4" (
    !lib.any (name: name == "simple-nix-update-gui-daemon-0.1.0") (packageNames cfgDefault)
  );

  # INVENTORY: module.18.1
  module-18-1 = desktopFileCheck "module-18-1" cfgAll "" ''
    grep -Fq -- '${lib.concatStringsSep " " (cliFlags cfgAll)}' "$file"
  '';

  # INVENTORY: module.18.2
  module-18-2 = desktopFileCheck "module-18-2" cfgAll "" ''
    grep -Fq -- '--flake-uri="git+https://x/r?a=1&b=2"' "$file"
  '';

  # INVENTORY: module.18.3
  module-18-3 = desktopFileCheck "module-18-3" cfgAll "" ''
    grep -Fq -- '${lib.concatStringsSep " " (cliFlags cfgAll)}' "$file"
  '';

  # INVENTORY: module.18.4
  module-18-4 = desktopFileCheck "module-18-4" cfgAll "" ''
    exec_line=$(grep '^Exec=' "$file")
    case "$exec_line" in
      *"  "*) echo "module.18.4: double space in Exec" >&2; exit 1 ;;
    esac
  '';

  # INVENTORY: module.18.5
  module-18-5 = desktopFileCheck "module-18-5" cfgAll "" ''
    grep -q '^Exec=${(configurationOf cfgAll).package}/bin/simple-nix-update-gui ' "$file"
  '';

  # INVENTORY: module.18.6
  module-18-6 = runCheck "module-18-6" [ ] ''
    default_desktop=${toString (desktopItem cfgDesktop)}
    changed_desktop=${toString (desktopItem cfgSystemDbDesktop)}
    default_file="$default_desktop/share/applications/simple-nix-update-gui.desktop"
    changed_file="$changed_desktop/share/applications/simple-nix-update-gui.desktop"
    default_exec=$(grep '^Exec=' "$default_file")
    changed_exec=$(grep '^Exec=' "$changed_file")
    [ "$default_exec" != "$changed_exec" ]
    grep -Fq -- '--system-name="db"' "$changed_file"
    grep -Fq 'SNU_SYSTEM_NAME=db' ${pkgs.writeText "settings-changed" (settingsText cfgSystemDb)}
    grep -Fq 'SNU_SYSTEM_NAME=nixos' ${pkgs.writeText "settings-default" (settingsText cfgDefault)}
    touch $out
  '';

  # INVENTORY: module.19.1
  module-19-1 = check "module-19-1" (
    lib.all (flag: lib.hasInfix flag (trayUnit cfgAll).serviceConfig.ExecStart) (unitFlags cfgAll)
  );

  # INVENTORY: module.19.2
  module-19-2 = check "module-19-2" (
    lib.hasInfix "\"--system-name=web host\"" (trayUnit cfgAll).serviceConfig.ExecStart
  );

  # INVENTORY: module.19.3
  module-19-3 = desktopFileCheck "module-19-3" cfgSystemDbDesktop "" ''
    grep -Fq -- '--system-name="db"' "$file"
    grep -Fq -- '"--system-name=db"' ${pkgs.writeText "tray-exec" (trayUnit cfgSystemDb).serviceConfig.ExecStart}
    if grep -Fq -- '"--system-name=db"' "$file"; then
      echo "module.19.3: desktop entry uses the unit quoting form" >&2
      exit 1
    fi
  '';

  # INVENTORY: module.19.4
  module-19-4 = check "module-19-4" (
    lib.hasInfix (lib.concatStringsSep " " (unitFlags cfgAll)) (trayUnit cfgAll).serviceConfig.ExecStart
  );

  # INVENTORY: module.19.5
  module-19-5 = check "module-19-5" (
    lib.hasSuffix " --tray" (trayUnit cfgAll).serviceConfig.ExecStart
  );

  # INVENTORY: module.20.1
  module-20-1 = check "module-20-1" (
    let
      path = builtins.unsafeDiscardStringContext (pathEntry (daemonUnit cfgDefault));
      storePath = package: builtins.unsafeDiscardStringContext (toString package);
    in
    hasAll [
      "${storePath pkgs.nix}/bin"
      "${storePath pkgs.git}/bin"
      "${storePath pkgs.nix-output-monitor}/bin"
      "${storePath pkgs.openssh}/bin"
      "${storePath pkgs.coreutils}/bin"
      "${storePath pkgs.util-linux}/bin"
      "${storePath pkgs.bash}/bin"
    ] path
  );

  # INVENTORY: module.20.2
  module-20-2 = check "module-20-2" (
    lib.hasSuffix ":$PATH" (pathEntry (daemonUnit cfgDefault))
  );

  # INVENTORY: module.20.3
  module-20-3 = check "module-20-3" (
    pathEntry (daemonUnit cfgDefault) == pathEntry (trayUnit cfgDefault)
  );

  # INVENTORY: module.20.4
  module-20-4 = check "module-20-4" (
    hasEnv (daemonUnit cfgDefault) "RUST_BACKTRACE=1"
    && !hasEnv (trayUnit cfgDefault) "RUST_BACKTRACE=1"
  );

  # INVENTORY: module.20.5
  module-20-5 = runCheck "module-20-5" [ ] ''
    test -x ${pkgs.util-linux}/bin/ionice
    grep -Fq '${pkgs.util-linux}/bin' ${pkgs.writeText "daemon-path" (pathEntry (daemonUnit cfgDefault))}
    touch $out
  '';

  # INVENTORY: module.20.6
  module-20-6 = check "module-20-6" (
    let
      entries = lib.splitString ":" (lib.removePrefix "PATH=" (pathEntry (daemonUnit cfgDefault)));
    in
    lib.all (entry: !lib.hasInfix " " entry) entries
  );

  # INVENTORY: module.21.1
  module-21-1 = check "module-21-1" (
    !(cfgDefault.environment.etc ? "dbus-1/system-services")
    && !(cfgDefault.systemd.services ? simple-nix-update-gui-daemon)
  );

  # INVENTORY: module.21.2
  module-21-2 = check "module-21-2" (
    cfgDefault.dbus.packages == [ ]
  );

  # INVENTORY: module.21.3
  module-21-3 = check "module-21-3" (
    !(cfgDefault.environment.etc ? "dbus-1")
  );

  # INVENTORY: module.21.5
  module-21-5 = check "module-21-5" (
    let
      keys = cfg: lib.filter (name: lib.hasPrefix "dbus-1" name) (builtins.attrNames cfg.environment.etc);
    in
    keys cfgDefault == keys cfgOff
  );

  # INVENTORY: flake.1.1
  flake-1-1 = runCheck "flake-1-1" [ ] ''
    test -x ${daemonPackage}/bin/simple-nix-update-gui-daemon
    touch $out
  '';

  # INVENTORY: flake.1.2
  flake-1-2 = runCheck "flake-1-2" [ ] ''
    test -x ${guiPackage}/bin/simple-nix-update-gui
    touch $out
  '';

  # INVENTORY: flake.1.3
  flake-1-3 = check "flake-1-3" (
    self.packages.${system}.default.name == guiPackage.name
  );

  # INVENTORY: flake.1.4
  flake-1-4 = check "flake-1-4" (
    guiPackage.version == "0.1.0" && daemonPackage.version == "0.1.0"
  );

  # INVENTORY: flake.1.5
  flake-1-5 = check "flake-1-5" (
    lib.hasPrefix "/nix/store/" (toString daemonPackage.src)
    && lib.hasInfix "src = lib.cleanSource ./daemon;" flakeText
    && lib.hasInfix "cargoLock.lockFile = ./daemon/Cargo.lock;" flakeText
  );

  # INVENTORY: flake.1.6
  flake-1-6 = check "flake-1-6" (
    lib.hasPrefix "/nix/store/" (toString guiPackage.src)
    && lib.hasInfix "src = lib.cleanSource ./gui;" flakeText
    && lib.hasInfix "cargoLock.lockFile = ./gui/Cargo.lock;" flakeText
  );

  # INVENTORY: flake.1.7
  flake-1-7 = check "flake-1-7" (
    let
      names = map (package: package.name or "") daemonPackage.buildInputs;
    in
    lib.any (name: lib.hasPrefix "dbus-" name) names
    && lib.any (name: lib.hasPrefix "glib-" name) names
  );

  # INVENTORY: flake.1.8
  flake-1-8 = check "flake-1-8" (
    let
      names = map (package: package.name or "") guiPackage.buildInputs;
    in
    lib.any (name: lib.hasPrefix "gtk4-" name) names
    && lib.any (name: lib.hasPrefix "libadwaita-" name) names
    && lib.any (name: lib.hasInfix "vte" name) names
    && lib.any (name: lib.hasPrefix "dbus-" name) names
    && lib.any (name: lib.hasPrefix "glib-" name) names
    && lib.any (name: lib.hasPrefix "polkit-" name) names
    && lib.any (name: lib.hasPrefix "nix-output-monitor-" name) names
  );

  # INVENTORY: flake.1.9
  flake-1-9 = check "flake-1-9" (
    lib.hasPrefix "/nix/store/" self.packages.aarch64-linux.gui.drvPath
    && lib.hasPrefix "/nix/store/" self.packages.aarch64-linux.daemon.drvPath
  );

  # INVENTORY: flake.1.10
  flake-1-10 = check "flake-1-10" (
    self.packages.${system}.default.drvPath == guiPackage.drvPath
  );

  # INVENTORY: flake.2.1
  flake-2-1 = check "flake-2-1" (
    self.packages.${system} ? simple-nix-update-gui-binary
    && self.packages.${system} ? simple-nix-update-gui-daemon-binary
    && lib.hasInfix "if builtins.pathExists ./binary-url.json then" flakeText
    && lib.hasInfix "else" flakeText
  );

  # INVENTORY: flake.2.2
  flake-2-2 = check "flake-2-2" (
    !(self.packages.${otherSystem} ? simple-nix-update-gui-binary)
  );

  # INVENTORY: flake.2.3
  flake-2-3 = check "flake-2-3" (
    let
      names = builtins.attrNames self.packages.${system};
    in
    lib.elem "simple-nix-update-gui-binary" names
    && lib.elem "simple-nix-update-gui-daemon-binary" names
  );

  # INVENTORY: flake.2.4
  flake-2-4 = check "flake-2-4" (
    binaryPackage.version == latestRelease.version
  );

  # INVENTORY: flake.2.5
  flake-2-5 = check "flake-2-5" (
    binaryPackage.pname == "simple-nix-update-gui"
  );

  # INVENTORY: flake.2.6
  flake-2-6 = check "flake-2-6" (
    binaryPackage.src.url == latestPackage.url
    && binaryPackage.src.outputHash == latestPackage.hash
  );

  # INVENTORY: flake.2.7
  flake-2-7 = check "flake-2-7" (
    builtins.attrNames self.packages.aarch64-linux == [
      "daemon"
      "default"
      "gui"
    ]
  );

  # INVENTORY: flake.3.1
  flake-3-1 = check "flake-3-1" (
    lib.hasSuffix "/bin/simple-nix-update-gui" self.apps.${system}.simple-nix-update-gui.program
  );

  # INVENTORY: flake.3.2
  flake-3-2 = check "flake-3-2" (
    lib.hasSuffix "/bin/simple-nix-update-gui-daemon" self.apps.${system}.simple-nix-update-gui-daemon.program
  );

  # INVENTORY: flake.3.3
  flake-3-3 = check "flake-3-3" (
    self.apps.${system}.default.program == self.apps.${system}.simple-nix-update-gui.program
  );

  # INVENTORY: flake.3.4
  flake-3-4 = runCheck "flake-3-4" [ ] ''
    grep -Fq 'exec nix flake check "$@"' ${self.apps.${system}.ci.program}
    touch $out
  '';

  # INVENTORY: flake.3.5
  flake-3-5 = check "flake-3-5" (
    lib.all (app: app.type == "app") (lib.attrValues self.apps.${system})
  );

  # INVENTORY: flake.5.1
  flake-5-1 = check "flake-5-1" (
    let
      names = map (package: package.name or "") devShell.nativeBuildInputs;
    in
    lib.any (name: lib.hasPrefix "cargo-" name) names
    && lib.any (name: lib.hasPrefix "rustc-" name) names
    && lib.any (name: lib.hasPrefix "rustfmt-" name) names
    && lib.any (name: lib.hasPrefix "clippy-" name) names
    && lib.any (name: lib.hasPrefix "rust-analyzer-" name) names
  );

  # INVENTORY: flake.5.2
  flake-5-2 = check "flake-5-2" (
    let
      names = map (package: package.name or "") devShell.nativeBuildInputs;
    in
    lib.any (name: lib.hasInfix "pkg-config" name || lib.hasInfix "pkgconf" name) names
  );

  # INVENTORY: flake.5.3
  flake-5-3 = check "flake-5-3" (
    map (package: package.name or "") devShell.buildInputs
    == map (package: package.name or "") guiPackage.buildInputs
  );

  # INVENTORY: flake.5.4
  flake-5-4 = check "flake-5-4" (
    toString devShell.RUST_SRC_PATH == toString pkgs.rustPlatform.rustLibSrc
  );

  # INVENTORY: flake.5.5
  flake-5-5 =
    pkgs.runCommand "light-nix-flake-5-5"
      {
        nativeBuildInputs = [
          pkgs.cargo
          pkgs.rustc
          pkgs.rustfmt
          pkgs.clippy
          pkgs.rust-analyzer
        ];
      }
      ''
        command -v cargo rustc rustfmt clippy-driver rust-analyzer >/dev/null
        touch $out
      '';

  # INVENTORY: flake.6.1
  flake-6-1 = check "flake-6-1" (
    builtins.attrNames self.hydraJobs.x86_64-linux.checks == builtins.attrNames self.checks.x86_64-linux
  );

  # INVENTORY: flake.6.2
  flake-6-2 = check "flake-6-2" (
    lib.all (name: self.hydraJobs.x86_64-linux.checks ? ${name}) [
      "daemon"
      "gui"
      "default"
    ]
  );

  # INVENTORY: flake.6.3
  flake-6-3 = check "flake-6-3" (
    self.hydraJobs ? x86_64-linux
    && !(self.packages.x86_64-linux ? hydraJobs)
  );

  # INVENTORY: flake.6.4
  flake-6-4 = check "flake-6-4" (
    self.hydraJobs.x86_64-linux.checks.gui.drvPath == self.checks.x86_64-linux.gui.drvPath
  );

  # INVENTORY: flake.7.1
  flake-7-1 = check "flake-7-1" (
    builtins.typeOf self.lib.mkBinary == "lambda"
  );

  # INVENTORY: flake.7.2
  flake-7-2 = check "flake-7-2" (
    let
      args = builtins.functionArgs self.lib.mkBinary;
    in
    args ? system
    && args ? package
    && args ? tag
    && lib.hasPrefix "/nix/store/" (self.lib.mkBinary {
      system = "x86_64-linux";
      package = "simple-nix-update-gui";
    }).drvPath
  );

  # INVENTORY: flake.7.3
  flake-7-3 = check "flake-7-3" (
    (self.lib.mkBinary {
      system = "x86_64-linux";
      package = "simple-nix-update-gui";
    }).version == latestRelease.version
  );

  # INVENTORY: flake.7.4
  flake-7-4 = check "flake-7-4" (
    lib.hasInfix "simple-nix-update-gui: binary-url.json is missing" flakeText
    && lib.hasInfix "if builtins.pathExists ./binary-url.json then" flakeText
  );

  # INVENTORY: flake.7.5
  flake-7-5 = check "flake-7-5" (
    !(builtins.tryEval (
      (self.lib.mkBinary {
        system = "x86_64-linux";
        package = "simple-nix-update-gui";
        tag = "v9";
      }).drvPath
    )).success
  );

  # INVENTORY: flake.7.6
  flake-7-6 = check "flake-7-6" (
    !(builtins.tryEval (
      (self.lib.mkBinary {
        system = "x86_64-linux";
        package = "nope";
      }).drvPath
    )).success
  );

  # INVENTORY: flake.8.1
  flake-8-1 = check "flake-8-1" (
    builtins.isFunction self.nixosModules.default
    && lib.hasInfix "nixosModules.default = import ./modules/nixos.nix self;" flakeText
  );

  # INVENTORY: flake.8.2
  flake-8-2 = check "flake-8-2" (
    builtins.isFunction self.nixosModules.simple-nix-update-gui
    && lib.hasInfix "nixosModules.simple-nix-update-gui = import ./modules/nixos.nix self;" flakeText
  );

  # INVENTORY: flake.8.3
  flake-8-3 = check "flake-8-3" (
    (moduleEval base).services.simple-nix-update-gui.enable == true
  );

  # INVENTORY: flake.8.4
  flake-8-4 = check "flake-8-4" (
    (moduleEval base).services.simple-nix-update-gui.enable == true
  );

  # INVENTORY: flake.8.5
  flake-8-5 = check "flake-8-5" (
    (configurationOf cfgDefault).package.drvPath == guiPackage.drvPath
  );

  # INVENTORY: flake.8.6
  flake-8-6 = check "flake-8-6" (
    !(self.packages.x86_64-linux ? nixosModules)
  );

  # INVENTORY: flake.9.2
  flake-9-2 = check "flake-9-2" (
    lib.hasPrefix "/nix/store/" self.packages.aarch64-linux.gui.drvPath
  );

  # INVENTORY: flake.9.3
  flake-9-3 = check "flake-9-3" (
    builtins.attrNames self.packages == [
      "aarch64-linux"
      "x86_64-linux"
    ]
  );

  # INVENTORY: flake.9.4
  flake-9-4 = check "flake-9-4" (
    !(self.packages ? riscv64-linux)
  );

  # INVENTORY: flake.9.5
  flake-9-5 = check "flake-9-5" (
    (configurationOf cfgDefault).package.drvPath == self.packages.x86_64-linux.gui.drvPath
  );

  # INVENTORY: flake.10.1
  flake-10-1 = runCheck "flake-10-1" [ ] ''
    for tool in 'nix-[0-9]' 'git-[0-9]' 'nix-output-monitor-' 'openssh-' 'coreutils-' 'util-linux-' 'bash-[0-9]' 'nixos-rebuild'; do
      grep -REaq "$tool" ${guiPackage}/bin || {
        echo "flake.10.1: wrapper PATH misses $tool" >&2
        exit 1
      }
    done
    touch $out
  '';

  # INVENTORY: flake.10.2
  flake-10-2 = runCheck "flake-10-2" [ ] ''
    grep -RFq '/run/wrappers/bin' ${guiPackage}/bin
    touch $out
  '';

  # INVENTORY: flake.10.3
  flake-10-3 = runCheck "flake-10-3" [ ] ''
    grep -RFq '/run/current-system/sw/bin' ${guiPackage}/bin
    touch $out
  '';

  # INVENTORY: flake.10.4
  flake-10-4 = runCheck "flake-10-4" [ ] ''
    wrapper=$(grep -Ral 'run/wrappers/bin' ${guiPackage}/bin | head -n1)
    current_line=$(grep -n '/run/current-system/sw/bin' "$wrapper" | head -n1 | cut -d: -f1)
    wrappers_line=$(grep -n '/run/wrappers/bin' "$wrapper" | head -n1 | cut -d: -f1)
    test -n "$current_line"
    test -n "$wrappers_line"
    test "$current_line" -lt "$wrappers_line"
    if grep -Eq '/nix/store/[^:]*sudo' "$wrapper"; then
      echo "flake.10.4: a store sudo precedes the system wrapper" >&2
      exit 1
    fi
    touch $out
  '';

  # INVENTORY: flake.10.5
  flake-10-5 = check "flake-10-5" (
    lib.hasInfix "wrapProgram" guiPackage.postInstall
  );

  # INVENTORY: flake.10.6
  flake-10-6 = runCheck "flake-10-6" [ ] ''
    binary=${daemonPackage}/bin/simple-nix-update-gui-daemon
    test -x "$binary"
    if head -c2 "$binary" | grep -q '#!'; then
      echo "flake.10.6: daemon binary is a wrapper script" >&2
      exit 1
    fi
    [ "$(od -An -tx1 -N4 "$binary" | tr -d ' \n')" = "7f454c46" ]
    touch $out
  '';

  # INVENTORY: flake.10.7
  flake-10-7 = runCheck "flake-10-7" [ ] ''
    path_lines=$(grep -Raho 'PATH=.*' ${guiPackage}/bin || true)
    printf '%s\n' "$path_lines" | grep -Eq '(\$PATH|\$\{PATH\})'
    touch $out
  '';

  # INVENTORY: flake.11.5
  flake-11-5 = check "flake-11-5" (
    let
      release = binaryInfo.releases."v0.1.0-hotfix-1";
    in
    (self.lib.mkBinary {
      system = "x86_64-linux";
      package = "simple-nix-update-gui";
      tag = "v0.1.0-hotfix-1";
    }).version == release.version
    && release.version != latestRelease.version
  );

  # INVENTORY: flake.11.6
  flake-11-6 = check "flake-11-6" (
    !(latestRelease.packages."simple-nix-update-gui-daemon" ? program)
    && binaryDaemonPackage.meta.mainProgram == "simple-nix-update-gui-daemon"
  );

  # INVENTORY: packaging.1.1
  packaging-1-1 = check "packaging-1-1" (
    !(builtins.tryEval (
      (fixture {
        inherit asset;
        infoSystem = otherSystem;
      }).drvPath
    )).success
  );

  # INVENTORY: packaging.1.2
  packaging-1-2 = runCheck "packaging-1-2" [ ] ''
    grep -Fq 'binary-url.json records a ''${info.system} binary, not ''${system}' ${source}/nix/binary.nix
    touch $out
  '';

  # INVENTORY: packaging.1.3
  packaging-1-3 = check "packaging-1-3" (
    lib.hasPrefix "/nix/store/" (fixture { inherit asset; }).drvPath
  );

  # INVENTORY: packaging.1.4
  packaging-1-4 = runCheck "packaging-1-4" [ ] ''
    guard=$(grep -n 'assert lib.assertMsg' ${source}/nix/binary.nix | cut -d: -f1)
    fetch=$(grep -n 'src = fetchurl' ${source}/nix/binary.nix | cut -d: -f1)
    [ "$guard" -lt "$fetch" ]
    touch $out
  '';

  # INVENTORY: packaging.2.1
  packaging-2-1 = check "packaging-2-1" (
    lib.hasInfix "inherit (info) url hash;" binaryText
    && lib.hasInfix "name = file;" binaryText
  );

  # INVENTORY: packaging.2.2
  packaging-2-2 = check "packaging-2-2" (
    fixtureMatching.dontUnpack
    && fixtureMatching.dontFixup
    && lib.hasInfix "sh \"$src\" --extract" fixtureMatching.installPhase
  );

  # INVENTORY: packaging.2.3
  packaging-2-3 = runCheck "packaging-2-3" [ ] ''
    test -d ${fixtureMatching}/libexec/simple-nix-update-gui/dat
    touch $out
  '';

  # INVENTORY: packaging.2.4
  packaging-2-4 = runCheck "packaging-2-4" [ ] ''
    test -f ${fixtureMatching}/share/doc/readme.txt
    grep -Fq 'sed -n' ${source}/nix/binary.nix
    touch $out
  '';

  # INVENTORY: packaging.2.5
  packaging-2-5 = runCheck "packaging-2-5" [ ] ''
    grep -Fq 'binary: could not find the bundled application path' ${source}/nix/binary.nix
    grep -Fq 'exit 1' ${source}/nix/binary.nix
    if grep -q 'aaaa-demo-startup' ${assetNoStartup}; then
      echo "packaging.2.5: fixture still ships a startup file" >&2
      exit 1
    fi
    touch $out
  '';

  # INVENTORY: packaging.2.6
  packaging-2-6 = runCheck "packaging-2-6" [ ] ''
    test -f ${fixtureMatching}/share/doc/readme.txt
    touch $out
  '';

  # INVENTORY: packaging.2.7
  packaging-2-7 = runCheck "packaging-2-7" [ ] ''
    wrapper=${fixtureMatching}/bin/simple-nix-update-gui
    grep -Fq 'cd "''${out}/libexec/simple-nix-update-gui/dat"' "$wrapper" \
      || grep -Fq 'cd ' "$wrapper"
    grep -Fq '. ../env' "$wrapper"
    grep -Fq 'exec ../run "$@"' "$wrapper"
    touch $out
  '';

  # INVENTORY: packaging.2.8
  packaging-2-8 = runCheck "packaging-2-8" [ ] ''
    wrapper=${fixtureMatching}/bin/simple-nix-update-gui
    [ "$(stat -c '%a' "$wrapper")" = "555" ]
    head -n1 "$wrapper" | grep -Eq '^#!.*/(bash|sh)$'
    touch $out
  '';

  # INVENTORY: packaging.2.9
  packaging-2-9 = runCheck "packaging-2-9" [ ] ''
    built=${fixture {
      inherit asset;
      postInstall = ''touch $out/postinstall-ran'';
    }}
    test -x "$built/bin/simple-nix-update-gui"
    test -f "$built/postinstall-ran"
    touch $out
  '';

  # INVENTORY: packaging.3.1
  packaging-3-1 = check "packaging-3-1" (
    fixtureMatching.meta.description == "probe/repo pre-built Linux binary (v0.1.1)"
  );

  # INVENTORY: packaging.3.2
  packaging-3-2 = check "packaging-3-2" (
    fixtureMatching.meta.homepage == "https://github.com/probe/repo"
  );

  # INVENTORY: packaging.3.3
  packaging-3-3 = check "packaging-3-3" (
    map (sourceType: sourceType.shortName) fixtureMatching.meta.sourceProvenance == [ "binaryNativeCode" ]
  );

  # INVENTORY: packaging.3.4
  packaging-3-4 = check "packaging-3-4" (
    (fixture {
      inherit asset;
      program = "gui";
    }).meta.mainProgram == "gui"
  );

  # INVENTORY: packaging.3.5
  packaging-3-5 = check "packaging-3-5" (
    fixtureMatching.meta.platforms == [ system ]
  );

  # INVENTORY: ci.4.1
  ci-4-1 = check "ci-4-1" (
    lib.hasInfix "nix bundle .#packages.x86_64-linux.gui -o dist/simple-nix-update-gui" releaseWorkflow
    && lib.hasPrefix "/nix/store/" self.packages.x86_64-linux.gui.drvPath
  );

  # INVENTORY: ci.4.2
  ci-4-2 = check "ci-4-2" (
    lib.hasInfix "nix bundle .#packages.x86_64-linux.daemon -o dist/simple-nix-update-gui-daemon" releaseWorkflow
    && lib.hasPrefix "/nix/store/" self.packages.x86_64-linux.daemon.drvPath
  );

  # INVENTORY: ci.4.5
  ci-4-5 = check "ci-4-5" (
    self.packages.x86_64-linux.gui.system == "x86_64-linux"
    && self.packages.x86_64-linux.daemon.system == "x86_64-linux"
  );

  # INVENTORY: ci.6.1
  ci-6-1 = check "ci-6-1" (
    let
      inputLines = lib.filter (line: lib.hasPrefix "inputs." (lib.trim line)) (lib.splitString "\n" releaseWorkflow);
    in
    lib.length inputLines == 1
    && lib.hasInfix "inputs.nixpkgs.url" releaseWorkflow
  );

  # INVENTORY: ci.6.2
  ci-6-2 = check "ci-6-2" (
    hasAll [
      "simple-nix-update-gui = gui;"
      "simple-nix-update-gui-daemon = daemon;"
      "default = gui;"
    ] releaseWorkflow
  );

  # INVENTORY: ci.6.3
  ci-6-3 = check "ci-6-3" (
    lib.hasInfix "releases/download/\${TAG}" releaseWorkflow
    && lib.hasInfix "\${base}/simple-nix-update-gui.bin" releaseWorkflow
    && lib.hasInfix "\${base}/simple-nix-update-gui-daemon.bin" releaseWorkflow
  );

  # INVENTORY: ci.6.4
  ci-6-4 = check "ci-6-4" (
    lib.hasInfix "sha256 = \"\${gui_sha}\";" releaseWorkflow
    && lib.hasInfix "sha256 = \"\${daemon_sha}\";" releaseWorkflow
    && lib.hasInfix "gui_sha=$(sha256sum" releaseWorkflow
    && lib.hasInfix "daemon_sha=$(sha256sum" releaseWorkflow
  );

  # INVENTORY: ci.6.5
  ci-6-5 = check "ci-6-5" (
    hasAll [
      "stdenvNoCC.mkDerivation"
      "dontUnpack = true;"
      "dontFixup = true;"
      "version = \"\${TAG}\";"
    ] releaseWorkflow
  );

  # INVENTORY: ci.6.6
  ci-6-6 = check "ci-6-6" (
    lib.hasInfix "install -Dm755 \\$src \\$out/bin/" releaseWorkflow
    && lib.hasInfix "\" + pname" releaseWorkflow
  );

  # INVENTORY: scripts.1.3
  scripts-1-3 = check "scripts-1-3" (
    lib.hasInfix "name=$(basename \"$root\")" scriptsText
    && lib.hasInfix "printf '# %s options\\n\\n' \"$name\"" scriptsText
  );

  # INVENTORY: scripts.1.4
  scripts-1-4 = check "scripts-1-4" (
    lib.hasInfix "namespace=\"services.simple-nix-update-gui\"" scriptsText
  );

  # INVENTORY: scripts.1.5
  scripts-1-5 = check "scripts-1-5" (
    lib.hasInfix "modules = [ flake.nixosModules.default ];" scriptsText
  );

  # INVENTORY: scripts.1.6
  scripts-1-6 = check "scripts-1-6" (
    lib.hasInfix "nixosOptionsDoc" scriptsText
  );

  # INVENTORY: scripts.1.7
  scripts-1-7 = check "scripts-1-7" (
    lib.hasInfix "declarations = [ ];" scriptsText
  );

  # INVENTORY: scripts.1.8
  scripts-1-8 = check "scripts-1-8" (
    lib.hasPrefix "<!-- Generated by scripts/gen-options.sh. Do not edit by hand. -->\n\n# simple-nix-update-gui options\n" optionsText
  );

  # INVENTORY: scripts.1.10
  scripts-1-10 = check "scripts-1-10" (
    lib.hasInfix "} > OPTIONS.md" scriptsText
    && !lib.hasInfix "SENTINEL" optionsText
  );
}
