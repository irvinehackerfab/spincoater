{
  stdenv,
  fetchzip,
  rust-src,
  lib,
  autoPatchelfHook,
  libgcc,
  zlib,
  ...
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "esp-rust";
  version = "1.100.0.0";
  src = fetchzip {
    url = let
      suffix =
        {
          x86_64-linux = "x86_64-unknown-linux-gnu";
          aarch64-linux = "aarch64-unknown-linux-gnu";
          aarch64-darwin = "aarch64-apple-darwin";
        }.${
          stdenv.hostPlatform.system
        } or (throw "Unsupported system: ${stdenv.hostPlatform.system}");
    in "https://github.com/esp-rs/rust-build/releases/download/v${finalAttrs.version}/rust-${finalAttrs.version}-${suffix}.tar.xz";
    hash =
      {
        x86_64-linux = "sha256-BOfv2efAQehcL0myXe98PThcWb9cqLvP3OULt8FWAyk=";
        # TODO: Fill hash for ARM Linux
        aarch64-linux = lib.fakeHash;
        # TODO: Fill hash for ARM Apple
        aarch64-darwin = lib.fakeHash;
      }.${
        stdenv.hostPlatform.system
      };
  };
  nativeBuildInputs = [autoPatchelfHook];
  buildInputs = [
    libgcc.lib
    zlib
  ];
  installPhase = ''
    runHook preInstall
    bash ./install.sh --prefix=$out
    ln -s ${rust-src}/lib/rustlib/src $out/lib/rustlib/src
    runHook postInstall
  '';
})
