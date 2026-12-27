#!/usr/bin/env bash
# Installs the programs that are named, and puts them in front of the ones the runner has.
#
# The list is here and in no workflow, so that two workflows cannot use two versions of the same
# program. Each line has the SHA-256 of the file, as its project published it. It is compared before
# anything is unpacked, so a file that was swapped fails the job instead of running next to the
# repository. An address and its sum are changed together.
set -euo pipefail

github=https://github.com

# name, sum, address
programs="
actionlint 8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8 $github/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz
cargo-deny f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c $github/EmbarkStudios/cargo-deny/releases/download/0.22.3/cargo-deny-0.22.3-x86_64-unknown-linux-musl.tar.gz
cargo-llvm-cov d01fe75620737e7319bedcee93cd3a44d312ed0c0702cff6d4ea3e1a1f98b482 $github/taiki-e/cargo-llvm-cov/releases/download/v0.9.4/cargo-llvm-cov-x86_64-unknown-linux-gnu.tar.gz
gitleaks fa0500f6b7e41d28791ebc680f5dd9899cd42b58629218a5f041efa899151a8e $github/gitleaks/gitleaks/releases/download/v8.24.2/gitleaks_8.24.2_linux_x64.tar.gz
grype 38525dab1e06f162ebaa02f94d82d1f807076b011a44180cf2777edf1a7b9c26 $github/anchore/grype/releases/download/v0.117.0/grype_0.117.0_linux_amd64.tar.gz
hadolint c7187db94eeeeca956519a6af171adc31453941a1e777961f6e680f697c8c507 $github/hadolint/hadolint/releases/download/v2.15.1/hadolint-linux-x86_64
shellcheck 8c3be12b05d5c177a04c29e3c78ce89ac86f1595681cab149b65b97c4e227198 $github/koalaman/shellcheck/releases/download/v0.11.0/shellcheck-v0.11.0.linux.x86_64.tar.xz
syft 2a2e837a2c8d59ec9af5472ee22d3b04ee463c4e44476ecf993fd1e5ab6ebc7f $github/anchore/syft/releases/download/v1.51.0/syft_1.51.0_linux_amd64.tar.gz
trivy 2edd39da482bb4e9831962487b68f68e3928ec3137794757f54d00383d79547b $github/aquasecurity/trivy/releases/download/v0.73.0/trivy_0.73.0_Linux-64bit.tar.gz
yq fa52a4e758c63d38299163fbdd1edfb4c4963247918bf9c1c5d31d84789eded4 $github/mikefarah/yq/releases/download/v4.53.3/yq_linux_amd64
zizmor d8c3d6d14ecd442fbfb87706f120736cee84b04c511834a34527adfc968f8108 $github/zizmorcore/zizmor/releases/download/v1.17.0/zizmor-x86_64-unknown-linux-gnu.tar.gz
"

if [[ $# -eq 0 ]]; then
  echo "::error::install.sh was not told what to install."
  exit 1
fi

folder="$RUNNER_TEMP/programs"
mkdir -p "$folder/bin"
for name in "$@"; do
  if ! read -r _ sum address < <(grep "^$name " <<< "$programs"); then
    echo "::error::install.sh has no program called $name."
    exit 1
  fi
  file="$folder/${address##*/}"
  # A download breaks off now and then, and a gate that is red for that reason teaches people to press
  # the button again without reading.
  curl -sSfL --retry 5 --retry-delay 2 --retry-all-errors -o "$file" "$address"
  echo "$sum  $file" | sha256sum -c -
  if [[ $file == *.tar.* ]]; then
    mkdir -p "$folder/$name"
    tar -xf "$file" -C "$folder/$name"
    # Some of them have a folder around the program.
    file=$(find "$folder/$name" -type f -name "$name")
  fi
  install -m 755 "$file" "$folder/bin/$name"
  echo "Installed $address"
done
echo "$folder/bin" >> "$GITHUB_PATH"
