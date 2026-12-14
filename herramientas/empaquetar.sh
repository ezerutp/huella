#!/bin/sh
# Compila los binarios de Linux dentro de un contenedor Ubuntu 22.04 (glibc 2.35, para que
# corran también en distros más viejas) y deja en dist/ un .tar.gz y, si hay rpmbuild, un
# .rpm. Uso: herramientas/empaquetar.sh  (necesita podman o docker)
set -eu
cd "$(dirname "$0")/.."
motor=$(command -v podman || command -v docker)
"$motor" run --rm -v "$PWD":/src:Z -v huella-rustup:/root/.rustup -v huella-cargo:/root/.cargo \
    -w /src ubuntu:22.04 sh -eu -c '
    export DEBIAN_FRONTEND=noninteractive PATH=/root/.cargo/bin:$PATH
    if ! command -v cc >/dev/null || ! command -v curl >/dev/null; then
        apt-get update -qq
        apt-get install -y -qq curl build-essential cmake pkg-config >/dev/null
    fi
    command -v rustup >/dev/null ||
        curl -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal
    rustup -q toolchain install stable --profile minimal
    CARGO_TARGET_DIR=/src/target/dist cargo build -q --release --locked \
        --target x86_64-unknown-linux-gnu -p huella-cli -p huella-gui
'
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
nombre=huella-$version-linux-x86_64
bin=target/dist/x86_64-unknown-linux-gnu/release
rm -rf dist && mkdir -p "dist/$nombre"
cp $bin/huella $bin/huella-gui README.md LICENSE-MIT LICENSE-APACHE empaque/huella.desktop \
    "dist/$nombre/"
cp assets/icono.png "dist/$nombre/huella.png"
tar -C dist -czf "dist/$nombre.tar.gz" "$nombre"
if command -v rpmbuild >/dev/null; then
    rpmbuild -bb --quiet --define "_topdir $PWD/target/rpm" --define "version $version" \
        --define "fuente $PWD/dist/$nombre" empaque/huella.spec
    cp target/rpm/RPMS/x86_64/huella-"$version"-1.x86_64.rpm dist/
fi
rm -rf "dist/$nombre"
(cd dist && sha256sum ./* >SHA256SUMS)
ls -l dist
