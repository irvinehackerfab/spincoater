{
  description = "ESP32 Rust dev shell";

  outputs = {self, ...} @ args: let
    inputs = (import ./.tack) {overrides = args.tackOverrides or {};};
  in
    inputs.flake-parts.lib.mkFlake {inherit inputs;} ({...}: {
      systems = ["x86_64-linux"];
      perSystem = {
        config,
        pkgs,
        ...
      }: {
        packages = {
          esp-rust-src = pkgs.callPackage ./nix/esp-rust-src.nix {};
          esp-rust = pkgs.callPackage ./nix/esp-rust.nix {
            rust-src = config.packages.esp-rust-src;
          };
          xtensa-rust-toolchain = pkgs.callPackage ./nix/xtensa-rust-toolchain.nix {};
          esp-clang = pkgs.callPackage ./nix/esp-clang.nix {};
        };
        devShells.default = pkgs.mkShell {
          packages = [
            # Flashing / runner tools
            pkgs.espflash
            # Editor support
            pkgs.rust-analyzer
            # ESP packages
            config.packages.esp-rust
            config.packages.xtensa-rust-toolchain
            config.packages.esp-clang
          ];
          env = {
            "LIBCLANG_PATH" = "${config.packages.xtensa-rust-toolchain}/lib";
          };
        };
      };
    });
}
