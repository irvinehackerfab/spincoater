{
  description = "A dev shell for Rust development";

  outputs =
    {
      self,
      ...
    }@args:
    let
      inputs = (import ./.tack) { overrides = args.tackOverrides or { }; };
      overlays = [ (import inputs.rust-overlay) ];
    in
    inputs.flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import inputs.nixpkgs {
          inherit system overlays;
        };
        custom-rust-bin = pkgs.rust-bin.stable."1.98.1".default.override {
          extensions = [
            # Required by rfd
            "rust-src"
            "rust-analyzer"
          ];
        };
        mingPkgs = pkgs.pkgsCross.mingw-msvcrt-x86_64;
      in
      {
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            custom-rust-bin
            pkg-config
            # For Rusty File Dialogs
            wayland
            xdg-desktop-portal-gtk
            zenity
            # For serialport
            udev
          ];

          # For Rusty File Dialogs
          # https://docs.rs/rfd/latest/rfd/#xdg-desktop-portal-backend
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath [
            pkgs.dbus
          ];
        };
        packages.host_tui_windows = mingPkgs.rustPlatform.buildRustPackage {
          pname = "host_tui_windows";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [
            "--bin"
            "host_tui"
          ];
        };
      }
    );
}
