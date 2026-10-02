# Security policy

## Reporting

Open a private security advisory on GitHub or email the maintainer. Include the
affected version, reproduction and impact. Do not include real API keys.

## Boundaries

- HarDeep stores API keys only in `~/.hardeep/auth.json` with mode 0600 and
  refuses secrets via `config set`. Doctor masks keys.
- Workspace tools resolve symlinks and reject escapes outside the workspace;
  write/edit tools checkpoint pre-images for rewind.
- Untrusted workspaces are forced to read-only plan mode and do not load
  project instructions, extensions, prompts, themes, skills or workflows.
- Approval modes and rules are deny-over-allow; plan is a hard ceiling.
- Shell execution uses macOS Seatbelt or Linux bubblewrap when available.
  Windows has approval rules but no OS-enforced sandbox backend.
- `web_fetch` blocks private/loopback/link-local targets and re-validates each
  redirect.
- MCP servers, extension code and npm/git packages run with the user's
  privileges. Install and configure only sources you trust. MCP tools that do
  not declare `readOnlyHint` require approval/exec policy like shell tools.
- OCR invokes system tools (`pdftotext`, `tesseract`, `pdftoppm`) or the macOS
  Swift toolchain with file paths passed as arguments (no shell interpolation).

## Known limitations

- No Windows OS sandbox backend yet.
- Run `hardeep doctor --online` with your own key to verify your live route; real OpenCode Go and local HTTP provider flows were exercised during development without committing keys.
- npm registry publication requires maintainer credentials; GitHub npm install
  and release tarballs are supported.
