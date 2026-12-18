#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
if [ -z "$VERSION" ]; then
  echo "package-linux: failed to read version from Cargo.toml" >&2
  exit 1
fi

for cmd in bsdtar zstd tar ar gzip sha256sum md5sum python3; do
  command -v "$cmd" >/dev/null 2>&1 || { echo "package-linux: $cmd is required" >&2; exit 1; }
done

URL="https://github.com/masterhej/cybercenter"
MAINTAINER="Aleksandr Oreskin <https://cyberfracture.com>"
DESC="HiDPI terminal control wall with HOLOCORE Kitty GPU graphics, Seismology, 2D/3D Weather Radar, Global Threats, 6-page telemetry, and audio DSP"
BUILDDATE=$(date -u +%s)
PKG_REL=1
APK_REL=0

WORK=$(mktemp -d "${TMPDIR:-/tmp}/cybercenter-pkg.XXXXXX")
trap 'rm -rf "$WORK"' EXIT

stage_tree() {
  bin="$1"
  root="$2"
  rm -rf "$root"
  install -Dm755 "$bin" "$root/usr/bin/cybercenter"
  install -Dm644 LICENSE "$root/usr/share/licenses/cybercenter/LICENSE"
  install -Dm644 NOTICE "$root/usr/share/doc/cybercenter/NOTICE"
  install -Dm644 README.md "$root/usr/share/doc/cybercenter/README.md"
  install -Dm644 config.example.toml "$root/usr/share/doc/cybercenter/config.example.toml"
}

tree_size_bytes() {
  python3 - "$1" <<'PY'
import os, sys
total = 0
for dirpath, _, filenames in os.walk(sys.argv[1]):
    for name in filenames:
        p = os.path.join(dirpath, name)
        if not os.path.islink(p):
            total += os.path.getsize(p)
print(total)
PY
}

build_arch_pkg() {
  bin="$1"
  arch="$2"
  out="dist/cybercenter-${VERSION}-${PKG_REL}-${arch}.pkg.tar.zst"
  root="$WORK/arch-$arch"
  stage_tree "$bin" "$root"
  size_bytes=$(tree_size_bytes "$root")

  cat > "$root/.PKGINFO" <<EOF
pkgname = cybercenter
pkgbase = cybercenter
pkgver = ${VERSION}-${PKG_REL}
pkgdesc = ${DESC}
url = ${URL}
builddate = ${BUILDDATE}
packager = ${MAINTAINER}
size = ${size_bytes}
arch = ${arch}
license = AGPL-3.0-or-later
EOF

  (
    cd "$root"
    LANG=C bsdtar -czf .MTREE \
      --format=mtree \
      --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' \
      --uid 0 --gid 0 --uname root --gname root \
      .PKGINFO usr
    LANG=C bsdtar -cf - \
      --uid 0 --gid 0 --uname root --gname root \
      .PKGINFO .MTREE usr | zstd -f -19 -T0 -q -o "$OLDPWD/$out"
  )
  echo "built $out"
}

build_deb_pkg() {
  bin="$1"
  deb_arch="$2"
  out="dist/cybercenter_${VERSION}_${deb_arch}.deb"
  root="$WORK/deb-$deb_arch/data"
  ctrl="$WORK/deb-$deb_arch/control"
  mkdir -p "$ctrl"
  stage_tree "$bin" "$root"
  cp LICENSE "$root/usr/share/doc/cybercenter/copyright"
  size_bytes=$(tree_size_bytes "$root")
  size_kib=$(( (size_bytes + 1023) / 1024 ))

  cat > "$ctrl/control" <<EOF
Package: cybercenter
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${deb_arch}
Installed-Size: ${size_kib}
Maintainer: ${MAINTAINER}
Homepage: ${URL}
Description: HiDPI Linux, macOS & Windows terminal control wall
 Cybercenter is a single static Rust terminal dashboard featuring the HOLOCORE
 SIMD/parallel Kitty GPU graphics engine (with Braille and ASCII fallbacks),
 keyless live global feeds (USGS Seismology & PB2002 tectonics, 2D/3D RainViewer
 & NHC/EONET/GDACS hurricane radar, NetAPI 2.5D Geo-Relief threats, orbital SGP4,
 searchable airspace, markets, weather, solar), 6-view holographic OPSEC
 Mainframe, 6-page system telemetry, and 7-mode real-time audio DSP.
EOF

  (
    cd "$root"
    find usr -type f | sort | xargs md5sum > "$ctrl/md5sums"
    chmod 644 "$ctrl/control" "$ctrl/md5sums"
    tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${BUILDDATE}" \
      -czf "$WORK/deb-$deb_arch/data.tar.gz" .
  )
  (
    cd "$ctrl"
    tar --format=gnu --sort=name --owner=0 --group=0 --numeric-owner --mtime="@${BUILDDATE}" \
      -czf "$WORK/deb-$deb_arch/control.tar.gz" ./control ./md5sums
  )
  printf '2.0\n' > "$WORK/deb-$deb_arch/debian-binary"
  rm -f "$out"
  (
    cd "$WORK/deb-$deb_arch"
    ar rcsD "$OLDPWD/$out" debian-binary control.tar.gz data.tar.gz
  )
  echo "built $out"
}

build_apk_pkg() {
  bin="$1"
  apk_arch="$2"
  out="dist/cybercenter-${VERSION}-r${APK_REL}-${apk_arch}.apk"
  stage="$WORK/apk-$apk_arch"
  root="$stage/data"
  mkdir -p "$stage"
  stage_tree "$bin" "$root"
  size_bytes=$(tree_size_bytes "$root")

  # Build Alpine APK v2 archive: stripped-EOF control.tar.gz concatenated with data.tar.gz.
  python3 - "$root" "$stage" "$out" "$VERSION" "$APK_REL" "$apk_arch" "$DESC" "$URL" "$MAINTAINER" "$BUILDDATE" "$size_bytes" <<'PY'
import gzip, hashlib, io, os, sys, tarfile

root, stage, out_path, ver, rel, arch, desc, url, packager, builddate, size_bytes = sys.argv[1:]
mtime = int(builddate)

def normalize(ti: tarfile.TarInfo) -> tarfile.TarInfo:
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.mtime = mtime
    return ti

# 1. Data tarball (PAX with APK-TOOLS.checksum.SHA1 for apk 2.x and apk 3.x compatibility)
data_buf = io.BytesIO()
with tarfile.open(fileobj=data_buf, mode="w", format=tarfile.PAX_FORMAT) as tf:
    entries = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort()
        filenames.sort()
        rel_dir = os.path.relpath(dirpath, root)
        if rel_dir != ".":
            entries.append((dirpath, rel_dir))
        for name in filenames:
            full = os.path.join(dirpath, name)
            rel_file = os.path.relpath(full, root)
            entries.append((full, rel_file))
    for full, arcname in entries:
        ti = tf.gettarinfo(full, arcname=arcname)
        normalize(ti)
        if ti.isfile():
            with open(full, "rb") as f:
                raw = f.read()
            ti.pax_headers = {"APK-TOOLS.checksum.SHA1": hashlib.sha1(raw).hexdigest()}
            tf.addfile(ti, io.BytesIO(raw))
        else:
            tf.addfile(ti)

data_gz_buf = io.BytesIO()
with gzip.GzipFile(filename="", mode="wb", fileobj=data_gz_buf, compresslevel=9, mtime=0) as gz:
    gz.write(data_buf.getvalue())
data_gz = data_gz_buf.getvalue()
datahash = hashlib.sha256(data_gz).hexdigest()

# 2. Control tarball (.PKGINFO) with trailing 1024-byte tar EOF markers removed (APK v2 spec)
pkginfo = (
    f"# Generated by Cybercenter release packager\n"
    f"pkgname = cybercenter\n"
    f"pkgver = {ver}-r{rel}\n"
    f"pkgdesc = {desc}\n"
    f"url = {url}\n"
    f"builddate = {builddate}\n"
    f"packager = {packager}\n"
    f"size = {size_bytes}\n"
    f"arch = {arch}\n"
    f"origin = cybercenter\n"
    f"license = AGPL-3.0-or-later\n"
    f"datahash = {datahash}\n"
).encode("utf-8")

ctrl_buf = io.BytesIO()
with tarfile.open(fileobj=ctrl_buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
    ti = tarfile.TarInfo(name=".PKGINFO")
    ti.size = len(pkginfo)
    ti.mode = 0o644
    ti.mtime = mtime
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    tf.addfile(ti, io.BytesIO(pkginfo))

ctrl_raw = ctrl_buf.getvalue()
# Strip trailing 512-byte zero EOF blocks so apk reads concatenated streams cleanly.
while len(ctrl_raw) >= 512 and ctrl_raw[-512:] == b"\x00" * 512:
    ctrl_raw = ctrl_raw[:-512]

ctrl_gz_buf = io.BytesIO()
with gzip.GzipFile(filename="", mode="wb", fileobj=ctrl_gz_buf, compresslevel=9, mtime=0) as gz:
    gz.write(ctrl_raw)
ctrl_gz = ctrl_gz_buf.getvalue()

with open(out_path, "wb") as out_f:
    out_f.write(ctrl_gz)
    out_f.write(data_gz)
PY
  echo "built $out"
}

built_any=0
if [ -x dist/cybercenter-x86_64-unknown-linux-musl ]; then
  build_arch_pkg dist/cybercenter-x86_64-unknown-linux-musl x86_64
  build_deb_pkg dist/cybercenter-x86_64-unknown-linux-musl amd64
  build_apk_pkg dist/cybercenter-x86_64-unknown-linux-musl x86_64
  built_any=1
fi
if [ -x dist/cybercenter-aarch64-unknown-linux-musl ]; then
  build_arch_pkg dist/cybercenter-aarch64-unknown-linux-musl aarch64
  build_deb_pkg dist/cybercenter-aarch64-unknown-linux-musl arm64
  build_apk_pkg dist/cybercenter-aarch64-unknown-linux-musl aarch64
  built_any=1
fi

if [ "$built_any" -eq 0 ]; then
  echo "package-linux: no dist/cybercenter-*-unknown-linux-musl binaries found; run ./scripts/release.sh first" >&2
  exit 1
fi
