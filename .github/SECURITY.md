# Security Policy

## Supported Versions

Security fixes are released for the latest minor version of NeatSay.

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Older releases | No |

## Security Boundaries

NeatSay handles sensitive local data and system integrations. Reports affecting any of the following areas are treated with high priority:

- **Local secrets and data storage:** Windows DPAPI encryption of `secrets.dat`, `history.dat`, and `dictionary.dat`.
- **Self-update integrity:** Ed25519 manifest signature verification, SHA-256 payload verification, and atomic executable replacement.
- **Clipboard privacy:** Temporary clipboard swaps and private clipboard flags (`ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInClipboardHistory`).
- **Screen capture & focus isolation:** Excluding the overlay capsule from capture and preventing unintended focus or input injection.
- **Local Agent (ACP) execution:** Process spawning, working directory/context passing, and permission approval handling.

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues or community chats.

Instead, use [GitHub Private Vulnerability Reporting](https://github.com/BrackRat/NeatSay/security/advisories/new) to submit a confidential report with:

- A clear description of the issue and its potential impact.
- Steps to reproduce or a minimal proof of concept.
- The NeatSay version and Windows version tested.

We will acknowledge receipt and follow up as soon as possible.
