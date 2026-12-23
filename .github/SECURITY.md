# Security Policy

## Reporting a Vulnerability

Please do not report security vulnerabilities in public issues, pull requests, or discussions.

Report them privately through GitHub's
[private vulnerability reporting](https://github.com/fractalmandala/meru/security/advisories/new).
Please include:

- a description of the problem and its impact
- the affected version and platform
- steps to reproduce it, or a proof of concept
- any relevant logs or screenshots

## Scope

Reports are in scope when they affect Meru itself, for example:

- opening files or folders: parsing, previews, and anything that can execute code without the user
  asking
- Design mode: the design engine, the dev servers it starts, and the design webview
- the integrated terminal and the pseudo-terminal helper process

If the problem is also present in upstream Winc, please report it to
[DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc/security) as well.

## Supported Versions

Security fixes go into the latest version on the default branch.
