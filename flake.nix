{
  inputs = {
    flake-parts.url = "github:hercules-ci/flake-parts";
    nixpkgs.url = "nixpkgs-unstable";
    treefmt-nix.url = "github:numtide/treefmt-nix";
    rust-overlay.url = "github:oxalica/rust-overlay";
    crane.url = "github:ipetkov/crane";
  };

  nixConfig = {
    extra-substituters = [
      "https://akirak.cachix.org"
    ];
    extra-trusted-public-keys = [
      "akirak.cachix.org-1:WJrEMdV1dYyALkOdp/kAECVZ6nAODY5URN05ITFHC+M="
    ];
  };

  outputs =
    inputs@{ nixpkgs, flake-parts, ... }:
    let
      rustChannel = "stable";
      rustVersion = "latest";
      rustProfile = "default";
    in
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = nixpkgs.lib.systems.flakeExposed;

      imports = [ inputs.treefmt-nix.flakeModule ];

      perSystem =
        {
          config,
          system,
          pkgs,
          lib,
          craneLib,
          commonArgs,
          runtimeLibs,
          ...
        }:
        {
          _module.args = {
            pkgs = import nixpkgs {
              inherit system;
              overlays = [ inputs.rust-overlay.overlays.default ];
            };
            craneLib = (inputs.crane.mkLib pkgs).overrideToolchain (
              pkgs: pkgs.rust-bin.${rustChannel}.${rustVersion}.${rustProfile}
            );
            runtimeLibs = with pkgs; [
              vulkan-loader
              wayland
              libxkbcommon
              libx11
              libxcb
              libxcursor
              libxi
              libxrandr
            ];
            commonArgs =
              let
                src = lib.fileset.toSource {
                  root = ./.;
                  fileset = lib.fileset.unions [
                    ./Cargo.lock
                    ./Cargo.toml
                    ./build.rs
                    ./src
                    ./themes
                  ];
                };
              in
              {
                pname = "repotics";
                version = "3.6.0";
                inherit src;
                cargoVendorDir = craneLib.vendorCargoDeps {
                  inherit src;
                };
                nativeBuildInputs = [ pkgs.pkg-config ];
                buildInputs = with pkgs; [
                  alsa-lib
                  fontconfig
                  freetype
                  libxcb
                  libxkbcommon
                  wayland
                ];
              };
          };

          packages =
            let
              desktopItem = pkgs.makeDesktopItem {
                name = "repotics";
                desktopName = "Repotics";
                comment = "A workbench for software development";
                exec = "repotics";
                categories = [ "Development" ];
                terminal = false;
                startupNotify = true;
              };
            in
            {
              default = craneLib.buildPackage (
                commonArgs
                // {
                  cargoArtifacts = craneLib.buildDepsOnly commonArgs;
                  nativeBuildInputs = commonArgs.nativeBuildInputs ++ [
                    pkgs.copyDesktopItems
                    pkgs.makeWrapper
                  ];
                  desktopItems = [ desktopItem ];
                  # GPUI loads libvulkan and wayland/xkbcommon libraries via
                  # dlopen at runtime, so they must be reachable through
                  # LD_LIBRARY_PATH.
                  postInstall = ''
                    wrapProgram $out/bin/repotics \
                      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
                  '';

                  REPOTICS_LINEAR_CLIENT_ID = "a36d05c3243b8adf9172d9bc97bcdb4f";
                }
              );

              docs =
                let
                  docsSrc = lib.fileset.toSource {
                    root = ./docs;
                    fileset = lib.fileset.unions [
                      ./docs/book.toml
                      ./docs/src
                    ];
                  };
                in
                pkgs.runCommand "repotics-docs"
                  {
                    nativeBuildInputs = [ pkgs.mdbook ];
                  }
                  ''
                    mdbook build ${docsSrc} --dest-dir "$out"
                  '';
            };

          devShells.default = craneLib.devShell {
            inputsFrom = [ config.packages.default ];
            packages = [
              pkgs.mdbook
              pkgs.rust-analyzer-unwrapped
              pkgs.structurizr-cli
            ];
            RUST_SRC_PATH = "${
              pkgs.rust-bin.${rustChannel}.${rustVersion}.rust-src
            }/lib/rustlib/src/rust/library";
            LIBCLANG_PATH = "${pkgs.libclang.lib}/lib";
            LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibs;
          };

          checks = {
            default = config.packages.default;
            docs = config.packages.docs;
          };

          treefmt = {
            projectRootFile = "flake.nix";
            settings.excludes = [
              ".direnv/*"
              "target/*"
            ];
            programs = {
              actionlint.enable = true;
              nixfmt.enable = true;
              rustfmt.enable = true;
              zizmor.enable = true;
            };
          };
        };
    };
}
