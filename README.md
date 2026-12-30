# Lepton Launcher

Ultra-lightweight, cross-platform (Windows & macOS, with Linux compatibility) **Minecraft Java Edition Fabric** launcher written in pure Rust.

Repository: <https://github.com/Shadowstar2/Lepton-Launcher.git>

## Engineering Philosophy

- **Strict Memory Budget:** Designed for **< 1 GB total resident RAM** for the launcher + game stack on low-end hardware.
- **Zero-Overhead Exit:** When launching Minecraft, `lepton-launcher` (the GUI) hands off supervision to `lepton-daemon` (headless watcher, target **< 5 MB RSS**) and **exits completely**.
- **Vanilla Parity:** Preserves vanilla gameplay and visuals while automatically resolving and hash-verifying curated Fabric performance mods from Modrinth.
- **Pure Rust UI:** Built with `egui` (`eframe` over `glow`) — dark mode by default, zero WebView2/Chromium/Electron overhead.

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `crates/lepton-abi` | Shared types, configuration defaults, error enums, version manifests, and Java FFM companion bridge definitions. |
| `crates/lepton-ipc` | Lightweight newline-delimited JSON IPC protocol between `lepton-launcher` and `lepton-daemon`. |
| `crates/lepton-core` | Microsoft OAuth 2.0 (Device Code + PKCE helpers) → Xbox Live → XSTS → Minecraft Services auth chain, Mojang/Fabric resolvers, Modrinth curated mod stack installer with SHA-1/SHA-512 verification & global cache, and JVM argument builder with validation. |
| `crates/lepton-daemon` | Minimal headless PID & crash watcher process (no async runtime, no HTTP stack, no GUI). |
| `crates/lepton-launcher` | Dark-mode `egui`/`eframe` desktop launcher UI with Instances, Mods, Shaders, Resource Packs, Skins, and Settings + guardrailed Danger Zone. |

## Authentication

- **Public Client ID (Azure Entra ID):** `1ddd72bd-4e17-44cc-b5e2-c7e4a56c70e6` (no client secret).
- Override at runtime via the `LEPTON_MSA_CLIENT_ID` environment variable.
- Redirect URI: `http://localhost`.
- Authenticates players through the official Microsoft OAuth 2.0 → Xbox Live → XSTS → Minecraft Services flow (credentials are stored using OS-level encrypted storage).

## Curated Modrinth Optimization Stack

Automatically resolved and SHA-verified for the selected Minecraft version + Fabric loader:

- `sodium` — rendering optimization
- `lithium` — server/physics tick optimization
- `ferrite-core` — memory footprint reduction
- `modernfix` — RAM & load-time optimizations
- `immediatelyfast` — UI / immediate-mode rendering optimization
- `entityculling` — hidden entity rendering culling

## Building & Checking

```bash
cargo check --workspace
cargo test --workspace
cargo build --release --workspace
```

> **Note:** On release builds, `lepton-launcher` looks for `lepton-daemon` next to its own executable (or in `PATH`).
> Launcher settings, accounts, and instances are stored under `%APPDATA%\Lepton Launcher\` on Windows, with automatic one-time migration from legacy `%LOCALAPPDATA%\lepton\LeptonLauncher\data\` and `%APPDATA%\lepton\LeptonLauncher\`.

## Versioning & Commits

- Workspace version: `0.1.0` (first release tag: `v0.1.0`).
- Commit history follows [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `chore:`, `refactor:`, `docs:`).

## Disclaimer

Lepton Launcher is an independent, unofficial project and is **not** affiliated with, associated with, authorized by, endorsed by, or sponsored by Mojang AB, Microsoft Corporation, or Minecraft.

Minecraft is a trademark of Mojang AB. All other trademarks and copyrights belong to their respective owners.

## License & Branding

The source code in this repository is licensed under the [MIT License](LICENSE).

**Branding & Assets Exception:**  
The MIT License applies strictly to the source code. The **Lepton Launcher** name, logo, icons, and visual branding assets are **All Rights Reserved** and are **not** covered by the MIT License.

If you fork or redistribute modified versions of this project:
- You must replace the project name, logos, and branding with your own.
- You are **not** authorized to reuse the official Lepton Launcher Microsoft Entra OAuth Client ID (`1ddd72bd-4e17-44cc-b5e2-c7e4a56c70e6`); register and use your own AppID through the official [Minecraft AppID review process](https://aka.ms/mce-reviewappid).
