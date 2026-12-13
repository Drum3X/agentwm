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
                ./resources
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
            cargoExtraArgs = "--locked --bin agentwm --bin agentwm-shell";
            nativeBuildInputs = common.nativeBuildInputs ++ [ pkgs.makeWrapper ];
            # X11 programs: agentwm starts this xwayland-satellite when the first one opens.
            AGENTWM_XWAYLAND_SATELLITE = "${pkgs.xwayland-satellite}/bin/xwayland-satellite";
            # Agents read programs' accessibility trees through a bus this launcher starts.
            AGENTWM_AT_SPI_BUS_LAUNCHER = "${pkgs.at-spi2-core}/libexec/at-spi-bus-launcher";
            postInstall = ''
              install -Dm755 resources/agentwm-session $out/bin/agentwm-session
              install -Dm755 resources/agentwm-defaults $out/bin/agentwm-defaults
              substituteInPlace $out/bin/agentwm-defaults --replace-fail @share@ $out/share
              install -Dm644 resources/agentwm.service $out/lib/systemd/user/agentwm.service
              substituteInPlace $out/lib/systemd/user/agentwm.service --replace-fail @bin@ $out/bin
              install -Dm644 resources/agentwm-shutdown.target $out/lib/systemd/user/agentwm-shutdown.target
              install -Dm644 resources/agentwm.desktop $out/share/wayland-sessions/agentwm.desktop
              install -Dm644 resources/agentwm-portals.conf $out/share/xdg-desktop-portal/agentwm-portals.conf
              mkdir -p $out/share/agentwm
              cp -r resources/defaults/. $out/share/agentwm/
            '';
            postFixup = ''
              patchelf --add-rpath ${libPath} $out/bin/agentwm
              # The shell loads Wayland at run time as agentwm does, and sets its text in Geist.
              patchelf --add-rpath ${libPath} $out/bin/agentwm-shell
              wrapProgram $out/bin/agentwm-shell \
                --prefix AGENTWM_FONT_DIRS : "${pkgs.geist-font}/share/fonts:${pkgs.dejavu_fonts}/share/fonts"
            '';
            passthru.providedSessions = [ "agentwm" ];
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

      nixosModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        let
          cfg = config.programs.agentwm;
          # Without its D-Bus and systemd files: installed system-wide they would compete with
          # Plasma's notification service. The agentwm session starts swaync itself.
          swaync = pkgs.symlinkJoin {
            name = "swaync-agentwm";
            paths = [ pkgs.swaynotificationcenter ];
            postBuild = "rm -rf $out/share/dbus-1 $out/lib/systemd $out/share/systemd";
          };
        in
        {
          options.programs.agentwm = {
            enable = lib.mkEnableOption "the agentwm compositor and its login session";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
              description = "The agentwm package.";
            };
            desktopPrograms = lib.mkOption {
              type = lib.types.listOf lib.types.package;
              default = with pkgs; [
                waybar
                swaync
                fuzzel
                hyprlock
                hypridle
                grim
                wlr-randr
                wlsunset
                slurp
                wl-clipboard
                libnotify
                xdg-user-dirs
              ];
              description = ''
                Programs the agentwm session uses in place of Plasma's: panel, notifications,
                launcher, lock screen, idle locking, screenshots, the clipboard, screen settings
                and night light.
              '';
            };
            currentDesktop = lib.mkOption {
              type = lib.types.str;
              default = "agentwm";
              example = "agentwm:GNOME";
              description = ''
                XDG_CURRENT_DESKTOP in the agentwm session. Chrome and Electron programs pick their
                password store by it and fall back to an unencrypted one for a desktop they do not
                know; "agentwm:GNOME" makes them use GNOME Keyring, as they do in a GNOME session.
              '';
            };
          };
          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ cfg.package ] ++ cfg.desktopPrograms;
            environment.sessionVariables = lib.mkIf (cfg.currentDesktop != "agentwm") {
              AGENTWM_CURRENT_DESKTOP = cfg.currentDesktop;
            };
            services.displayManager.sessionPackages = [ cfg.package ];
            # hyprpolkitagent's unit is only started by the agentwm session; Plasma has its own.
            systemd.packages = [
              cfg.package
              pkgs.hyprpolkitagent
            ];
            xdg.portal = {
              enable = true;
              extraPortals = [
                pkgs.xdg-desktop-portal-wlr
                pkgs.xdg-desktop-portal-gtk
              ];
              # mkDefault, like Plasma's, so both desktops' portal settings are kept.
              configPackages = lib.mkDefault [ cfg.package ];
            };
            # The default Waybar look draws its icons with this font.
            fonts.packages = [ pkgs.nerd-fonts.symbols-only ];
            # hyprlock checks the password through PAM.
            security.pam.services.hyprlock = { };
            security.polkit.enable = lib.mkDefault true;
            programs.dconf.enable = lib.mkDefault true;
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
            # grim and wlr-randr, for the screen copy and screen setting tests.
            grim
            wlr-randr
            # gtk4-demo-application, a GTK program for the accessibility tests.
            gtk4.dev
          ];
          # The fonts the text tests read: the kit's own (Geist) and one to fall back on.
          AGENTWM_FONT_DIRS = "${pkgs.geist-font}/share/fonts:${pkgs.dejavu_fonts}/share/fonts";
          # Mesa's EGL, for machines without system drivers such as CI: there the tests run with
          # __EGL_VENDOR_LIBRARY_DIRS set to this and software rendering.
          AGENTWM_MESA_EGL_VENDORS = "${pkgs.mesa}/share/glvnd/egl_vendor.d";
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
