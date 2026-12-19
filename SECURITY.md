# Security Policy

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities, especially issues involving:
- the local HTTP bridge authentication or origin/SOP enforcement,
- Violentmonkey userscript isolation (`@inject-into content`) or publish/save locks,
- EXIF/metadata stripping or photo path exposure to model providers.

Instead, report vulnerabilities privately via GitHub Security Advisories (Private Vulnerability Reporting) on this repository. Include a minimal reproduction and the affected component (`vinted-draft`, `vinted-agent`, or `vinted-bridge`).

## Threat Model & Architecture

See [docs/security.md](docs/security.md) for the documented trust boundaries, safety locks, and supported browser/userscript configuration (Violentmonkey only).
