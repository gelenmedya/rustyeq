# Security policy

## Supported versions

Only the latest release gets security fixes. rustyeq updates itself from this repository's releases (the copy installed
from rustyfiles' add-on store is updated by the store), so the latest version is one restart away.

| Version | Supported |
|---|---|
| Latest release | Yes |
| Anything older | No: update first |

## Reporting a vulnerability

Please report security problems **privately**, not in a public issue:

- **GitHub:** [Report a vulnerability](https://github.com/gelenmedya/rustyeq/security/advisories/new) (the repository's
  private security advisories).

Tell us what an attacker can do, on which version, and how to reproduce it (a proof of concept helps). rustyeq writes into
Equalizer APO's configuration folder, reads files it downloads from AutoEq and spinorama, runs as an MCP server for AI
assistants and updates itself: reports about any of these are welcome.

## What happens next

- We confirm the report, usually within a day.
- We fix it and ship it in the next release, which for a real vulnerability is soon.
- The advisory is published once the fixed release is out, crediting you unless you prefer otherwise.

## Scope

In scope: the rustyeq app, its MCP server, the installer and the updater. Out of scope: problems that need an attacker who
already runs code as your user or as an administrator, and bugs in Windows or in Equalizer APO itself (report those to
Microsoft or to [Equalizer APO](https://sourceforge.net/projects/equalizerapo/)).
