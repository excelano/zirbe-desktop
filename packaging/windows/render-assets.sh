#!/usr/bin/env bash
# Renders the MSIX package's images from the one icon drawing. Its output in
# assets/ is committed, since nothing on the Windows machine draws an SVG.
#
# Author: David M. Anderson
# Built with AI assistance (Claude, Anthropic)

set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
icon="$here/../linux/zirbe.svg"
assets="$here/assets"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

png() {
  rsvg-convert -w "$1" -h "$1" "$icon" -o "$tmp/icon.png"
  magick "$tmp/icon.png" -background none -gravity center -extent "${2}x${3}" \
    -define png:exclude-chunks=date,time "PNG32:$4"
}

rm -rf "$assets"
mkdir -p "$assets"
for scale in 100 125 150 200 400; do
  s() { echo $(( ($1 * scale + 50) / 100 )); }
  png "$(s 44)" "$(s 44)" "$(s 44)" "$assets/Square44x44Logo.scale-$scale.png"
  png "$(s 100)" "$(s 150)" "$(s 150)" "$assets/Square150x150Logo.scale-$scale.png"
  png "$(s 100)" "$(s 310)" "$(s 150)" "$assets/Wide310x150Logo.scale-$scale.png"
  png "$(s 50)" "$(s 50)" "$(s 50)" "$assets/StoreLogo.scale-$scale.png"
done
for size in 16 24 32 48 256; do
  for form in "" _altform-unplated _altform-lightunplated; do
    png "$size" "$size" "$size" "$assets/Square44x44Logo.targetsize-$size$form.png"
  done
done
