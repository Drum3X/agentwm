{
  description = "agentwm: a tiling Wayland compositor that agents can use through MCP";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      runtimeLibs =
        pkgs: with pkgs; [
          wayland
          libxkbcommon
          libinput
          libgbm
          libdrm
          libglvnd
          mesa
          seatd
          systemdLibs
          pixman
          pipewire
          dbus
        ];

      agentwmFor =
        pkgs:
        let
          craneLib = crane.mkLib pkgs;
          libPath = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          common = {
            pname = "agentwm";
            version = "0.0.1";
            # Only what the Rust build reads, so edits to docs or scripts do not rebuild.
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./crates
                ./docs/ic-ice.toml
              ];
            };
            strictDeps = true;
            nativeBuildInputs = with pkgs; [
              pkg-config
              rustPlatform.bindgenHook
            ];
            buildInputs = runtimeLibs pkgs;
          };
          # Dependencies are built once and reused until Cargo.lock changes.
          cargoArtifacts = craneLib.buildDepsOnly common;
        in
        craneLib.buildPackage (
          common
          // {
            inherit cargoArtifacts;
            # Tests run with `cargo test` and in CI; the package only builds.
            doCheck = false;
            cargoExtraArgs = "--locked --bin agentwm";
            # X11 programs: agentwm starts this xwayland-satellite when the first one opens.
            AGENTWM_XWAYLAND_SATELLITE = "${pkgs.xwayland-satellite}/bin/xwayland-satellite";
            # Agents read programs' accessibility trees through a bus this launcher starts.
            AGENTWM_AT_SPI_BUS_LAUNCHER = "${pkgs.at-spi2-core}/libexec/at-spi-bus-launcher";
            postFixup = ''
              patchelf --add-rpath ${libPath} $out/bin/agentwm
            '';
            meta = {
              description = "Tiling Wayland compositor that agents can use through MCP";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "agentwm";
            };
          }
        );
    in
    {
      packages = forAll (pkgs: {
        default = agentwmFor pkgs;
      });

      # The login screen session comes in stage 5; for now this only installs the program.
      nixosModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        {
          options.programs.agentwm = {
            enable = lib.mkEnableOption "the agentwm compositor";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
              description = "The agentwm package.";
            };
          };
          config = lib.mkIf config.programs.agentwm.enable {
            environment.systemPackages = [ config.programs.agentwm.package ];
          };
        };

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            pkg-config
            rustPlatform.bindgenHook
          ];
          buildInputs = runtimeLibs pkgs;
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            cargo-nextest
            wayland-utils
            foot
            xwayland-satellite
            at-spi2-core
            # grim, a screenshot program for the screen copy tests.
            grim
            # gtk4-demo-application, a GTK program for the accessibility tests.
            gtk4.dev
          ];
          AGENTWM_AT_SPI_BUS_LAUNCHER = "${pkgs.at-spi2-core}/libexec/at-spi-bus-launcher";
          # GTK 4's settings schemas, for the GTK programs scripts/agent-tasks starts outside this shell.
          AGENTWM_GTK4_SCHEMAS = "${pkgs.gtk4}/share/gsettings-schemas/${pkgs.gtk4.name}";
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });

      formatter = forAll (pkgs: pkgs.nixfmt);
    };
}
