# Security policy

FerryDeck handles access to servers and credentials, so we take security reports seriously.

## Reporting a vulnerability

Please **do not open a public issue** for security problems. Use GitHub's private reporting instead: go to the repository's **Security** tab and choose **Report a vulnerability**.

Please include what you found, how to reproduce it and which version or commit you tested. We will acknowledge the report as soon as we can and keep you informed about the fix.

## Supported versions

FerryDeck has not had a stable release yet. Fixes are made on the `main` branch.

## Design notes

- Workspace files never contain plaintext passwords or private keys. Stored passwords are encrypted with XChaCha20-Poly1305 using a random workspace key, which is wrapped with a key derived from the master password via Argon2id. See [docs/workspace-format.md](docs/workspace-format.md#stored-passwords).
- Importers re-encrypt saved passwords into the workspace vault; they are never written in plaintext.
