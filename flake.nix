{
  description = "Simple NixOS update GUI with per-user session bus state daemon";

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      ...
    }:
    let
      binaryInfo =
        if builtins.pathExists ./binary-url.json then
          builtins.fromJSON (builtins.readFile ./binary-url.json)
        else
          null;

      mkBinary =
        {
          system,
          tag ? (
            if binaryInfo == null then
              throw "simple-nix-update-gui: binary-url.json is missing"
            else
              binaryInfo.latest
          ),
          package,
        }:
        let
          release =
            if binaryInfo == null then
              throw "simple-nix-update-gui: binary-url.json is missing"
            else
              binaryInfo.releases.${tag}
                or (throw "simple-nix-update-gui: release '${tag}' is not recorded in binary-url.json");
          packageInfo =
            release.packages.${package}
              or (throw "simple-nix-update-gui: package '${package}' is not recorded in release '${tag}'");
          pkgs = import nixpkgs { inherit system; };
        in
        pkgs.callPackage ./nix/binary.nix {
          name = package;
          program = packageInfo.program or package;
          inherit (packageInfo) file;
          info = {
            inherit (binaryInfo) repo system;
            inherit (release) tag version;
            inherit (packageInfo) url hash;
          };
        };
    in
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
        };

        inherit (pkgs) lib;

        commonNativeBuildInputs = with pkgs; [
          pkg-config
          wrapGAppsHook4
        ];

        commonBuildInputs = with pkgs; [
          gtk4
          libadwaita
          vte-gtk4
          dbus
          glib
          polkit
          nix-output-monitor
        ];

        daemon = pkgs.rustPlatform.buildRustPackage {
          pname = "simple-nix-update-gui-daemon";
          version = "0.1.0";
          src = lib.cleanSource ./daemon;
          cargoLock.lockFile = ./daemon/Cargo.lock;
          nativeBuildInputs = with pkgs; [ pkg-config ];
          buildInputs = with pkgs; [
            dbus
            glib
          ];
        };

        gui = pkgs.rustPlatform.buildRustPackage {
          pname = "simple-nix-update-gui";
          version = "0.1.0";
          src = lib.cleanSource ./gui;
          cargoLock.lockFile = ./gui/Cargo.lock;
          nativeBuildInputs = commonNativeBuildInputs ++ [ pkgs.makeWrapper ];
          buildInputs = commonBuildInputs;
          # The GUI shells out to these (rebuild terminal, store stats), so
          # they travel with the binary instead of depending on the session
          # that started it. nixos-rebuild is the rebuild entrypoint, and the
          # system profile is kept as a fallback so anything the user's normal
          # PATH exposes (sudo, systemctl post-sudo, and so on) stays
          # reachable. sudo must come from /run/wrappers/bin: the store copy
          # carries no setuid bit and cannot elevate.
          postInstall = ''
            wrapProgram $out/bin/simple-nix-update-gui \
              --prefix PATH : "${
                lib.makeBinPath (
                  with pkgs;
                  [
                    nix
                    git
                    openssh
                    coreutils
                    util-linux
                    bash
                    nixos-rebuild
                  ]
                )
              }:/run/wrappers/bin:/run/current-system/sw/bin" \
              --suffix PATH : "${pkgs.nix-output-monitor}/bin"
          '';
        };

      in
      {
        packages = {
          inherit daemon gui;
          default = gui;
        }
        // (
          if binaryInfo != null && binaryInfo.system == system then
            {
              simple-nix-update-gui-binary = mkBinary {
                inherit system;
                package = "simple-nix-update-gui";
              };
              simple-nix-update-gui-daemon-binary = mkBinary {
                inherit system;
                package = "simple-nix-update-gui-daemon";
              };
            }
          else
            { }
        );

        apps = {
          simple-nix-update-gui = {
            type = "app";
            program = "${gui}/bin/simple-nix-update-gui";
          };
          simple-nix-update-gui-daemon = {
            type = "app";
            program = "${daemon}/bin/simple-nix-update-gui-daemon";
          };
          default = self.apps.${system}.simple-nix-update-gui;
          ci = {
            type = "app";
            program = "${
              pkgs.writeShellApplication {
                name = "ci";
                runtimeInputs = [ pkgs.nix ];
                text = ''
                  exec nix flake check "$@"
                '';
              }
            }/bin/ci";
          };
        };

        checks = {
          inherit daemon gui;
          default = pkgs.runCommand "check-default" { } ''
            echo ${self.checks.${system}.daemon} >/dev/null
            echo ${self.checks.${system}.gui} >/dev/null
            touch $out
          '';
          hydra-jobs =
            assert builtins.attrNames self.hydraJobs == [ "x86_64-linux" ];
            assert self.hydraJobs.x86_64-linux ? full;
            pkgs.runCommand "check-hydra-jobs" { } ''
              touch $out
            '';
        }
        // import ./tests/light-nix/checks.nix {
          inherit self pkgs lib;
          source = ./.;
        }
        // import ./tests/heavy-nix/checks.nix {
          inherit
            self
            pkgs
            lib
            system
            ;
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            rust-analyzer
            pkg-config
          ];
          buildInputs = commonBuildInputs;
          RUST_SRC_PATH = pkgs.rustPlatform.rustLibSrc;
        };
      }
    )
    // {
      hydraJobs = {
        x86_64-linux =
          let
            pkgs = nixpkgs.legacyPackages.x86_64-linux;
            lib = pkgs.lib;
            packageOutputs = lib.filterAttrs (_: lib.isDerivation) self.packages.x86_64-linux;
            nixosOutputs = lib.mapAttrs (_: config: config.config.system.build.toplevel) (
              lib.filterAttrs (
                _: config:
                let
                  toplevel = config.config.system.build.toplevel or null;
                in
                toplevel != null && toplevel.system == "x86_64-linux"
              ) (self.nixosConfigurations or { })
            );
          in
          packageOutputs
          // lib.mapAttrs' (name: path: lib.nameValuePair "system-${name}" path) nixosOutputs
          // {
            full = pkgs.buildEnv {
              name = "simple-nix-update-gui-full";
              paths = lib.attrValues (packageOutputs // nixosOutputs);
            };
            checks = self.checks.x86_64-linux;
          };
      };
      lib.mkBinary = mkBinary;
      nixosModules.default = import ./modules/nixos.nix self;
      nixosModules.simple-nix-update-gui = import ./modules/nixos.nix self;
    };
}
