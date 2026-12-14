# Legacy extraction record

## Source

- Source repository: the author's personal `my-epic` dotfiles repository.
- Source commit: `7eca985fbb202a62d68b835e52143d6bd1fb7200`
- Extraction tool: `git-filter-repo` (development-only tool).
- Extracted paths:
  - `files/.config/omarchy/plugins/lucia.agentchat` → `apps/desktop`
  - `files/.config/omarchy/plugins/lucia.agents` → `apps/agents`

The filtered history preserves authorship, dates and commit messages, but commit hashes changed. The source working tree's uncommitted changes were not included.

## Sanitization

Before the first push, the complete imported history was rewritten to:

- replace personal home paths with a generic path;
- replace personal host/harness names with neutral names;
- replace author/committer metadata with the project's noreply identity;
- remove equivalent names from commit messages.

The active tree also removed legacy Python runtime files and absolute QML import symlinks. Those files remain available in Git history for reference.

## Verification

- Gitleaks full-history scan: no findings.
- Custom scans for personal paths, hostnames, private keys, token shapes and email addresses: no findings in imported `apps/` history.
- The audit report is in `docs/security/import-audit.md`.

## Notes

The extracted QML/Agents code is legacy reference material being progressively refactored. It is not a production installation and must not be deployed directly.
