{
  description = "ESP32* Rust dev shell";

  inputs = {
    nixpkgs.url = "https://channels.nixos.org/nixpkgs-unstable/nixexprs.tar.zst";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs { inherit system; };
        rust-version = "1.98.1.0";
        suffix =
          {
            x86_64-linux = "x86_64-unknown-linux-gnu";
            aarch64-linux = "aarch64-unknown-linux-gnu";
            aarch64-darwin = "aarch64-apple-darwin";
          }
          .${system} or (throw "Unsupported system: ${system}");
        clean_suffix =
          {
            x86_64-linux = "x86_64-linux-gnu";
            aarch64-linux = "aarch64-linux-gnu";
            aarch64-darwin = suffix.aarch64-darwin;
          }
          .${system};
        rust-src = pkgs.stdenv.mkDerivation rec {
          pname = "rust-src";
          version = rust-version;
          src = pkgs.fetchzip {
            url = "https://github.com/esp-rs/rust-build/releases/download/v${version}/${pname}-${version}.tar.xz";
            hash = "sha256-OSTa6kP4topLKZ13Tni6nQl6lNfeCj3kf4NFAzbrMzY=";
          };
          installPhase = ''
            bash ./install.sh --prefix=$out
          '';
        };
        rust = pkgs.stdenv.mkDerivation rec {
          pname = "rust";
          version = rust-version;
          src = pkgs.fetchzip {
            url = "https://github.com/esp-rs/rust-build/releases/download/v${version}/${pname}-${version}-${suffix}.tar.xz";
            hash =
              {
                x86_64-linux = "sha256-aBrU/6W0vnw49WvkAe+tfeDtn0xMPpwkKQ4ZPptLVbg=";
                aarch64-linux = pkgs.lib.fakeHash;
                aarch64-darwin = pkgs.lib.fakeHash;
              }
              .${system};
          };
          nativeBuildInputs = with pkgs; [ autoPatchelfHook ];
          buildInputs = with pkgs; [
            libgcc.lib
            libz
          ];
          installPhase = ''
            runHook preInstall
            bash ./install.sh --prefix=$out
            ln -s ${rust-src}/lib/rustlib/src $out/lib/rustlib/src
            runHook postInstall
          '';
        };
        xtensa-esp-elf = pkgs.stdenv.mkDerivation rec {
          pname = "xtensa-esp-elf";
          version = "16.2.0_20261109";
          src = pkgs.fetchzip {
            url = "https://github.com/espressif/crosstool-NG/releases/download/esp-${version}/${pname}-${version}-${clean_suffix}.tar.xz";
            hash =
              {
                x86_64-linux = "sha256-8mhBWr5NU5uUnYCUGArwQzhX8AkGwEmWNMfWR/0be/c=";
                aarch64-linux = pkgs.lib.fakeHash;
                aarch64-darwin = pkgs.lib.fakeHash;
              }
              .${system};
          };
          nativeBuildInputs = with pkgs; [ autoPatchelfHook ];
          buildInputs = with pkgs; [
            libgcc.lib
          ];
          installPhase = ''
            cp -r $src $out
          '';
        };
        clang-esp = pkgs.stdenv.mkDerivation rec {
          pname = "clang-esp";
          version = "22.1.4_20260825";
          src = pkgs.fetchzip {
            url = "https://github.com/espressif/llvm-project/releases/download/esp-${version}/${pname}-${version}-${clean_suffix}.tar.xz";
            hash =
              {
                x86_64-linux = "sha256-DqgyqTRcKTQk6l9auxlcLg6zKUPYRKZ0ZTlhon/Qyx8=";
                aarch64-linux = pkgs.lib.fakeHash;
                aarch64-darwin = pkgs.lib.fakeHash;
              }
              .${system};
          };
          nativeBuildInputs = with pkgs; [ autoPatchelfHook ];
          buildInputs = with pkgs; [
            libgcc.lib
            zlib
          ];
          installPhase = ''
            cp -r $src $out
          '';
        };
      in
      {
        devShells.default = pkgs.mkShell {
          packages = [
            # Flashing / runner tools
            pkgs.espflash
            # Editor support
            pkgs.rust-analyzer
            # ESP packages
            rust
            xtensa-esp-elf
            clang-esp
          ];

          LIBCLANG_PATH = "${xtensa-esp-elf}/lib";
        };
      }
    );
}
