#!/usr/bin/env bash
# Installs the latest sss release into ~/.local/bin, on x86_64 Linux or Apple Silicon macOS.
# Run it again to update.
set -euo pipefail

latest="https://github.com/campbell-brown/simple-ssh-selector/releases/latest/download"
install_folder="$HOME/.local/bin"

case "$(uname -s) $(uname -m)" in
    "Linux x86_64") target="x86_64-unknown-linux-musl" ;;
    "Darwin arm64") target="aarch64-apple-darwin" ;;
    *)
        echo "There is no prebuilt sss for $(uname -s) $(uname -m). See the README to build it from source." >&2
        exit 1
        ;;
esac

download_folder=$(mktemp -d)
trap 'rm -rf "$download_folder"' EXIT
cd "$download_folder"

# The checksum file lists the latest release's archives, so it also names the one to download.
curl -fsSLO "$latest/SHA256SUMS"
line=$(grep -- "-$target\.tar\.gz\$" SHA256SUMS) || {
    echo "The latest release has no download for $target." >&2
    exit 1
}
expected=${line%% *}
archive=${line##* }
curl -fsSLO "$latest/$archive"

# Stops if the download is damaged. Linux has sha256sum; macOS has shasum instead.
if command -v sha256sum > /dev/null; then
    actual=$(sha256sum "$archive" | cut -d ' ' -f 1)
else
    actual=$(shasum -a 256 "$archive" | cut -d ' ' -f 1)
fi
if [ "$expected" != "$actual" ]; then
    echo "The download of $archive does not match its checksum." >&2
    exit 1
fi

tar -xzf "$archive" sss
mkdir -p "$install_folder"
mv sss "$install_folder/sss"
echo "Installed $archive into $install_folder."

case ":$PATH:" in
    *":$install_folder:"*) ;;
    *) echo "Add $install_folder to your PATH to run sss." ;;
esac
