# Third-party notices

This file records known third-party components. It is updated as dependencies are added.

## Omarchy Agents plugin

- Component: `apps/agents/`
- Origin: Omarchy `plugins/agents` and the author's user-owned derivative
- License: MIT (as declared by the original plugin manifest)
- Notes: Preserved for the integrated Agents experience. The original manifest is retained in `apps/agents/manifest.json`.

## Rust crates

Rust dependencies are declared in `Cargo.toml` and locked in `Cargo.lock`. Their licenses are reviewed in CI with `cargo deny`. The lockfile is the authoritative dependency inventory.

## Icons and fonts

Provider/vendor marks are trademarks of their respective owners and are used for identification only. Monochrome assets are derived from permissively licensed sources or original artwork. Asset provenance is tracked in `assets/PROVENANCE.md` as assets are added.

## Terminal editor

The TUI depends on [ratatui-textarea 0.9.5](https://github.com/ratatui/ratatui-textarea)
for composition and review comments. Both use the same Ratatui backend.
The animated forest is original. Clipboard reads call external
[wl-clipboard](https://github.com/bugaevc/wl-clipboard) or
[xclip](https://github.com/astrand/xclip) on request.

the MIT License

Copyright (c) 2022 rhysd
Copyright (c) The Ratatui Developers

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies
of the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR
THE USE OR OTHER DEALINGS IN THE SOFTWARE.
