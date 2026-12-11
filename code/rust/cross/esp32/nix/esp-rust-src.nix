{
  stdenv,
  fetchzip,
  ...
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "esp-rust-src";
  version = "1.98.1.0";
  src = fetchzip {
    url = "https://github.com/esp-rs/rust-build/releases/download/v${finalAttrs.version}/rust-src-${finalAttrs.version}.tar.xz";
    hash = "sha256-OSTa6kP4topLKZ13Tni6nQl6lNfeCj3kf4NFAzbrMzY=";
  };
  installPhase = ''
    bash ./install.sh --prefix=$out
  '';
})
