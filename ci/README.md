# simple-nix-update-gui CI targets

`ci/build` aggregates every derivation in `packages.<system>`.
`ci/checks` runs the product checks plus the checks in
`tests/light-nix/checks.nix`.
`ci/vmTests` runs the heavy daemon and dbus VM tests in
`tests/heavy-nix/checks.nix`.

Every target flake exposes one job per system: `hydraJobs.<system>.full`.
`ci/build` and `ci/checks` expose `x86_64-linux` and `aarch64-linux`.
`ci/vmTests` exposes `x86_64-linux` only; aarch64 VM coverage waits until the
aarch64 builder is online, so do not add an `aarch64-linux` job before then.

## Run locally

Build the aggregate from inside the target directory:

```sh
cd ci/build
nix build .#hydraJobs.x86_64-linux.full
```

```sh
cd ci/checks
nix build .#hydraJobs.x86_64-linux.full
```

```sh
cd ci/vmTests
nix build .#hydraJobs.x86_64-linux.full
```

Use `aarch64-linux` in place of `x86_64-linux` for `ci/build` and `ci/checks`.
An aarch64 build needs an aarch64 builder in `nix.buildMachines`; evaluation
does not.

## Check the target shape without building

```sh
nix eval --option allow-import-from-derivation true --option pure-eval true \
  --option flake-registry "" --no-write-lock-file \
  "git+file://$PWD?dir=ci/build#hydraJobs" --apply builtins.attrNames
```

```sh
nix eval --option allow-import-from-derivation true --option pure-eval true \
  --option flake-registry "" --no-write-lock-file \
  "git+file://$PWD?dir=ci/checks#hydraJobs" --apply builtins.attrNames
```

```sh
nix eval --option allow-import-from-derivation true --option pure-eval true \
  --option flake-registry "" --no-write-lock-file \
  "git+file://$PWD?dir=ci/vmTests#hydraJobs" --apply builtins.attrNames
```

`ci/build` and `ci/checks` return `[ "aarch64-linux" "x86_64-linux" ]`.
`ci/vmTests` returns `[ "x86_64-linux" ]`.

## Lock file

`ci/<target>/flake.lock` is generated once with `nix flake lock` inside the
target directory. It locks `target` to `path:../..` with no `narHash`, `rev` or
`lastModified`, so a parent source change stays visible without a lock update.
Do not run `nix flake update` and do not edit the lock.
