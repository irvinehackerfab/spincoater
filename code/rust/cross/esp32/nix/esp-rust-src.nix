{
  stdenv,
  fetchzip,
  ...
}:
stdenv.mkDerivation (finalAttrs: {
  pname = "esp-rust-src";
  version = "1.100.0.0";
  src = fetchzip {
    url = "https://github.com/esp-rs/rust-build/releases/download/v${finalAttrs.version}/rust-src-${finalAttrs.version}.tar.xz";
    hash = "sha256-kf24NAzOFdPTdiHup9P6X+9kd+guXCHWDdLl98T5F+s=";
  };
  installPhase = ''
    bash ./install.sh --prefix=$out
  '';
})
