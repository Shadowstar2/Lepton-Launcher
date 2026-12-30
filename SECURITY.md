# Security Policy

## Supported Versions

Only the latest release on the current minor line receives security updates:

| Version | Supported |
| --- | --- |
| `0.x` (latest) | Yes |
| Earlier releases | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities.

Instead, report privately through **GitHub Private Vulnerability Reporting**:

- <https://github.com/Shadowstar2/Lepton-Launcher/security/advisories/new>

When reporting, please include:

- The affected Lepton Launcher version, OS, and architecture.
- Clear steps to reproduce the issue (or a minimal proof of concept).
- Potential impact (e.g., token exposure, arbitrary code execution, file overwrite, path traversal).
- Relevant logs with any personal paths, usernames, or tokens redacted.

We aim to acknowledge reports promptly and coordinate disclosure after a fix is available.

## Security Model

- **Authentication:** Uses the official Microsoft OAuth 2.0 **Authorization Code + PKCE** flow with a one-shot loopback listener (`http://localhost:<port>/callback`) and CSRF `state` verification (with Device Code fallback) through Xbox Live, XSTS, and Minecraft Services. Lepton Launcher never asks for, handles, or stores Microsoft passwords.
- **Credential Storage:** OAuth/session tokens are stored using OS-level encrypted storage rather than plaintext config files.
- **Download Integrity:** Curated Fabric optimization mods downloaded from Modrinth are verified against their published SHA-1 / SHA-512 hashes before being installed.
- **Built-in `lepton-ui` Mod:** Strictly client-side visual and camera utilities with no network requests or packet modification.
- **Release Verification:** Always verify downloaded release archives against the `SHA256SUMS.txt` checksum file published on the [GitHub Releases](https://github.com/Shadowstar2/Lepton-Launcher/releases) page.

## Out of Scope

- Vulnerabilities in third-party Minecraft mods, shader packs, resource packs, Fabric Loader, or Java runtimes.
- Issues in Mojang AB / Microsoft Corporation authentication or API services.
- Unofficial builds or forks, including any unauthorized reuse of Lepton Launcher's official Microsoft Entra OAuth Client ID.
- Self-inflicted issues requiring local administrator/root access or deliberate modification of instance files.
