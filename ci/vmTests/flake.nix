{
  description = "simple-nix-update-gui VM tests CI target";

  inputs.target.url = "path:../..";
  inputs.nixpkgs.follows = "target/nixpkgs";

  outputs =
    { self, target, nixpkgs }:
    let
      systems = [ "x86_64-linux" ];

      mkFull =
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          lib = pkgs.lib;
          checks = import ../../tests/heavy-nix/checks.nix {
            self = target;
            inherit pkgs lib system;
          };
        in
        pkgs.linkFarm "simple-nix-update-gui-vmTests-full-${system}" (
          lib.mapAttrsToList (name: check: { inherit name; path = check; }) checks
        );
    in
    {
      hydraJobs = builtins.listToAttrs (
        map (system: {
          name = system;
          value = { full = mkFull system; };
        }) systems
      );
    };
}
