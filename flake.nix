{
  description = "Rhai scripts over a closed effect boundary, with generated failure tests";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      connectors = lib.attrNames (
        lib.filterAttrs (_: type: type == "directory") (builtins.readDir ./connectors)
      );
      vmTested = lib.filter (name: builtins.pathExists ./connectors/${name}/tests/vm.nix) connectors;

      rhaitoolFor =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "rhaitool";
          version = "0.0.0";
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./rustfmt.toml
              ./clippy.toml
              ./core
              ./cli
              ./connectors
              ./examples
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          nativeCheckInputs = [ pkgs.procps ];
          meta.mainProgram = "rhaitool";
        };

      lintFor =
        pkgs:
        (rhaitoolFor pkgs).overrideAttrs (old: {
          pname = "rhaitool-lint";
          nativeBuildInputs = old.nativeBuildInputs ++ [
            pkgs.clippy
            pkgs.rustfmt
          ];
          buildPhase = ''
            cargo fmt --all -- --check
            cargo clippy --offline --workspace --all-targets -- -D warnings
          '';
          doCheck = false;
          installPhase = "touch $out";
        });

      /*
        A script as a program. The build runs the generated checks against the given worlds on the
        build machine and fails with them; what comes out is the script, run by the runner built
        for the machine it is for, with the witness of the checks and the manual pages of the
        functions it calls beside it.
      */
      buildScript =
        pkgs:
        {
          name,
          script,
          worlds,
        }:
        let
          runner = rhaitoolFor pkgs;
          checker = rhaitoolFor pkgs.buildPackages;
          worldArgs = lib.concatMapStringsSep " " (world: "--world ${lib.escapeShellArg world}") worlds;
        in
        pkgs.runCommand name { meta.mainProgram = name; } ''
          set -euo pipefail
          mkdir -p "$out/bin" "$out/share/rhaitool"
          ${lib.getExe checker} check ${lib.escapeShellArg script} ${worldArgs} \
            > "$out/share/rhaitool/"${lib.escapeShellArg name}.witness.md
          ${lib.getExe checker} man --for ${lib.escapeShellArg script} \
            > "$out/share/rhaitool/"${lib.escapeShellArg name}.manual.md
          printf '#!%s run\n' ${lib.escapeShellArg (lib.getExe runner)} > "$out/bin/"${lib.escapeShellArg name}
          cat ${lib.escapeShellArg script} >> "$out/bin/"${lib.escapeShellArg name}
          chmod +x "$out/bin/"${lib.escapeShellArg name}
        '';

      /*
        What the code says about itself, made at build time and never committed: the page of
        every connector function, with its examples run, and the witness of every example script
        against the worlds named after it. The build fails when a page or a check does.
      */
      manualFor =
        pkgs:
        let
          rhaitool = lib.getExe (rhaitoolFor pkgs);
        in
        pkgs.runCommand "rhaitool-manual" { } ''
          set -euo pipefail
          mkdir -p "$out"
          ${rhaitool} man --all > "$out/functions.md"
          for script in ${./examples}/*.rhai; do
            name="$(basename "$script" .rhai)"
            worlds=()
            for world in ${./examples}/"$name".*world.json; do
              worlds+=(--world "$world")
            done
            ${rhaitool} check "$script" "''${worlds[@]}" > "$out/$name.witness.md"
          done
        '';
    in
    {
      lib = { inherit buildScript; };

      packages = forAll (pkgs: rec {
        rhaitool = rhaitoolFor pkgs;
        manual = manualFor pkgs;
        default = rhaitool;
      });

      checks = forAll (
        pkgs:
        {
          rhaitool = rhaitoolFor pkgs;
          lint = lintFor pkgs;
          manual = manualFor pkgs;
          example-zfs-volumes = buildScript pkgs {
            name = "zfs_volumes";
            script = ./examples/zfs_volumes.rhai;
            worlds = [
              ./examples/zfs_volumes.world.json
              ./examples/zfs_volumes.fresh.world.json
            ];
          };
        }
        // lib.optionalAttrs (pkgs.stdenv.hostPlatform.system == "x86_64-linux") (
          lib.genAttrs' vmTested (
            name:
            lib.nameValuePair "${name}-vm" (
              import ./connectors/${name}/tests/vm.nix {
                inherit pkgs;
                rhaitool = rhaitoolFor pkgs;
              }
            )
          )
        )
      );

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            pkgs.cargo
            pkgs.rustc
            pkgs.clippy
            pkgs.rustfmt
          ];
        };
      });
    };
}
