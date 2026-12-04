{
  stdenv,
  fetchzip,
  lib,
  autoPatchelfHook,
  libgcc,
  zlib,
  ...
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "esp-clang";
  version = "22.1.4_20260825";
  src = fetchzip {
    url = let
      suffix =
        {
          x86_64-linux = "x86_64-linux-gnu";
          aarch64-linux = "aarch64-linux-gnu";
          aarch64-darwin = "aarch64-apple-darwin";
        }.${
          stdenv.hostPlatform.system
        } or (throw "Unsupported system: ${stdenv.hostPlatform.system}");
    in "https://github.com/espressif/llvm-project/releases/download/esp-${finalAttrs.version}/clang-esp-${finalAttrs.version}-${suffix}.tar.xz";
    hash =
      {
        x86_64-linux = "sha256-DqgyqTRcKTQk6l9auxlcLg6zKUPYRKZ0ZTlhon/Qyx8=";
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
    cp -r $src $out
  '';
})
