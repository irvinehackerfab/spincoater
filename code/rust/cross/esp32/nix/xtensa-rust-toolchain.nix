{
  stdenv,
  fetchzip,
  lib,
  autoPatchelfHook,
  libgcc,
  ...
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "xtensa-rust-toolchain";
  version = "16.2.0_20261109";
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
    in "https://github.com/espressif/crosstool-NG/releases/download/esp-${finalAttrs.version}/xtensa-esp-elf-${finalAttrs.version}-${suffix}.tar.xz";
    hash =
      {
        x86_64-linux = "sha256-8mhBWr5NU5uUnYCUGArwQzhX8AkGwEmWNMfWR/0be/c=";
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
  ];
  installPhase = ''
    cp -r $src $out
  '';
})
