#!/usr/bin/env bash
# Install ffmpeg/ffprobe on the Ubuntu GitHub-hosted runner for the
# decoder-backed CI jobs. Runner images occasionally have only third-party
# APT lists configured (for example packages.microsoft.com) and no Ubuntu
# archive sources, so apt-get cannot find ffmpeg. Try the unchanged
# apt-get pair first; if it fails, restore the archive sources from the
# image's own mirrorlist/codename and retry once. Fail loudly if ffmpeg
# still cannot be installed so jobs never silently degrade into skips.
set -uo pipefail

install_ffmpeg() {
    sudo apt-get update
    sudo apt-get install -y ffmpeg
}

if install_ffmpeg; then
    ffmpeg -version | head -1
    ffprobe -version | head -1
    exit 0
fi

. /etc/os-release
codename="${VERSION_CODENAME:-${UBUNTU_CODENAME:-}}"
if [ -z "$codename" ]; then
    echo 'error: cannot determine the Ubuntu codename for the archive sources' >&2
    exit 1
fi
if [ -r /etc/apt/apt-mirrors.txt ]; then
    archive='mirror+file:/etc/apt/apt-mirrors.txt'
else
    archive='http://azure.archive.ubuntu.com/ubuntu'
fi
{
    printf 'deb %s %s main restricted universe multiverse\n' "$archive" "$codename"
    printf 'deb %s %s-updates main restricted universe multiverse\n' "$archive" "$codename"
    printf 'deb %s %s-security main restricted universe multiverse\n' "$archive" "$codename"
} | sudo tee /etc/apt/sources.list.d/00-ubuntu-archive.list >/dev/null
install_ffmpeg
ffmpeg -version | head -1
ffprobe -version | head -1
