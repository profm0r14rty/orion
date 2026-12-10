# Installation

Every way to put `orion` on a machine, what each channel installs, how to verify it, and how to remove it.

## Install from source

`cargo install --git` is the only channel tested by this build. The v0.1.0 release is configured to add shell, PowerShell, npm and Homebrew channels; rows marked **planned** are not tested until that release is published.

{{readme-block: install}}

## Platforms

Every release archive has a matching `.sha256` file and a combined `sha256.sum`; the release workflow also creates GitHub Artifact Attestations. Check an archive before running it:

- Linux: `sha256sum -c <archive>.sha256`
- macOS: `shasum -a 256 -c <archive>.sha256`
- Windows: `Get-FileHash <archive> -Algorithm SHA256`
- Attestation: `gh attestation verify <archive> --repo profm0r14rty/orion`

### Linux

| Channel | Install | Prerequisites | Installs and where | Verify the download | Upgrade | Uninstall |
| --- | --- | --- | --- | --- | --- | --- |
| Cargo (verified) | `cargo install --git https://github.com/profm0r14rty/orion orion-scan` | Rust stable from `rustup`; a C linker | `orion`, built from source, in `$CARGO_HOME/bin` (default `~/.cargo/bin`) | No release archive; run `orion version` and `orion doctor` | `cargo install --git https://github.com/profm0r14rty/orion orion-scan --force` | `cargo uninstall orion-scan` |
| Shell installer (planned) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.sh \| sh` | `curl` or `wget`; `tar` | `orion` from the release archive in `$CARGO_HOME/bin` (default `~/.cargo/bin`); the installer may add that directory to `PATH` through `$CARGO_HOME/env` | The installer checks the archive checksum; for a manual download use `sha256sum -c` and `gh attestation verify` | Rerun the installer | Remove `$CARGO_HOME/bin/orion` |
| npm (planned) | `npm install -g orion-scan` | Node.js and npm | `orion` in the global npm bin directory (`npm prefix -g`) | npm registry integrity; the release archives carry `.sha256` files and attestations | `npm install -g orion-scan@latest` | `npm uninstall -g orion-scan` |

### macOS

| Channel | Install | Prerequisites | Installs and where | Verify the download | Upgrade | Uninstall |
| --- | --- | --- | --- | --- | --- | --- |
| Cargo (verified) | `cargo install --git https://github.com/profm0r14rty/orion orion-scan` | Rust stable from `rustup`; the Xcode command-line tools | `orion`, built from source, in `$CARGO_HOME/bin` (default `~/.cargo/bin`) | No release archive; run `orion version` and `orion doctor` | `cargo install --git https://github.com/profm0r14rty/orion orion-scan --force` | `cargo uninstall orion-scan` |
| Shell installer (planned) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.sh \| sh` | `curl` or `wget`; `tar` | `orion` from the release archive in `$CARGO_HOME/bin` (default `~/.cargo/bin`); the installer may add that directory to `PATH` through `$CARGO_HOME/env` | The installer checks the archive checksum; for a manual download use `shasum -a 256 -c` and `gh attestation verify` | Rerun the installer | Remove `$CARGO_HOME/bin/orion` |
| Homebrew (planned) | `brew install profm0r14rty/orion/orion-scan` | Homebrew | `orion` in the Homebrew prefix `bin` directory | Homebrew verifies the SHA-256 checksum pinned in the formula | `brew upgrade orion-scan` | `brew uninstall orion-scan` |
| npm (planned) | `npm install -g orion-scan` | Node.js and npm | `orion` in the global npm bin directory (`npm prefix -g`) | npm registry integrity; the release archives carry `.sha256` files and attestations | `npm install -g orion-scan@latest` | `npm uninstall -g orion-scan` |

### Windows

| Channel | Install | Prerequisites | Installs and where | Verify the download | Upgrade | Uninstall |
| --- | --- | --- | --- | --- | --- | --- |
| Cargo (verified) | `cargo install --git https://github.com/profm0r14rty/orion orion-scan` | Rust stable from `rustup` with the MSVC toolchain and Visual Studio Build Tools | `orion.exe`, built from source, in `%USERPROFILE%\.cargo\bin` | No release archive; run `orion version` and `orion doctor` | `cargo install --git https://github.com/profm0r14rty/orion orion-scan --force` | `cargo uninstall orion-scan` |
| PowerShell installer (planned) | `powershell -c "irm https://github.com/profm0r14rty/orion/releases/latest/download/orion-scan-installer.ps1 \| iex"` | Windows PowerShell; `tar` and `Expand-Archive` | `orion.exe` in `$env:CARGO_HOME\bin` (default `%USERPROFILE%\.cargo\bin`); the installer adds that directory to the user `Path` | The installer checks the archive checksum; for a manual download use `Get-FileHash` and `gh attestation verify` | Rerun the installer | `Remove-Item "$HOME\.cargo\bin\orion.exe"` |
| npm (planned) | `npm install -g orion-scan` | Node.js and npm | `orion.exe` in the global npm bin directory (`npm prefix -g`) | npm registry integrity; the release archives carry `.sha256` files and attestations | `npm install -g orion-scan@latest` | `npm uninstall -g orion-scan` |

## Check the install

`orion version` prints the version of the binary that is on `PATH`. `orion doctor` checks the local environment and runs the embedded rule self-tests.

{{run: orion version}}

{{run: orion doctor}}
