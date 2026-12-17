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
              ./src
              ./tests
              ./examples
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;
          meta.mainProgram = "rhaitool";
        };

      /*
        A script as a program. The build runs the generated checks against the given worlds on the
        build machine and fails with them; the program that comes out is the script itself, run by
        the runner built for the machine it is for.
      */
      mkRhaiTool =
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
          ${lib.getExe checker} check ${lib.escapeShellArg script} ${worldArgs}
          mkdir -p "$out/bin"
          printf '#!%s run\n' ${lib.escapeShellArg (lib.getExe runner)} > "$out/bin/"${lib.escapeShellArg name}
          cat ${lib.escapeShellArg script} >> "$out/bin/"${lib.escapeShellArg name}
          chmod +x "$out/bin/"${lib.escapeShellArg name}
        '';
    in
    {
      lib = { inherit mkRhaiTool; };

      packages = forAll (pkgs: rec {
        rhaitool = rhaitoolFor pkgs;
        default = rhaitool;
      });

      checks = forAll (pkgs: {
        rhaitool = rhaitoolFor pkgs;
        example-volumes = mkRhaiTool pkgs {
          name = "volumes";
          script = ./examples/volumes.rhai;
          worlds = [ ./examples/volumes.world.json ];
        };
      });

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
