# Maintainer: Akim
pkgname=glassveil-games-launcher
pkgver=0.2.10
pkgrel=1
pkgdesc='Glassy console-style launcher for Proton and native Linux games'
arch=('x86_64')
license=('Apache-2.0')
depends=('gtk4' 'glibc' 'gcc-libs' 'curl')
makedepends=('cargo')
optdepends=(
  'legendary: log in with Epic Games and download your games'
  'steam: provides official Proton versions'
  'xdg-desktop-portal-gtk: native file chooser dialogs'
  'gamemode: use "gamemoderun" in the command box'
  'mangohud: use "mangohud" in the command box'
)

source=()
sha256sums=()

prepare() {
  cd "$startdir"
  export RUSTUP_TOOLCHAIN=stable
  cargo fetch --locked --target "$(rustc -vV | sed -n 's/host: //p')"
}

build() {
  cd "$startdir"
  export RUSTUP_TOOLCHAIN=stable
  export CARGO_TARGET_DIR=target
  cargo build --frozen --release
}

check() {
  cd "$startdir"
  export RUSTUP_TOOLCHAIN=stable
  export CARGO_TARGET_DIR=target
  cargo test --frozen --release
}

package() {
  cd "$startdir"
  install -Dm755 "target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
  install -Dm644 packaging/dev.glassveil.GamesLauncher.desktop \
    "$pkgdir/usr/share/applications/dev.glassveil.GamesLauncher.desktop"
  install -Dm644 assets/glassveil.png \
    "$pkgdir/usr/share/icons/hicolor/512x512/apps/$pkgname.png"
  install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
  install -Dm644 NOTICE "$pkgdir/usr/share/licenses/$pkgname/NOTICE"
}
