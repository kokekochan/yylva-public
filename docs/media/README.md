# Landing page media

- **Algiz mark:** The path geometry is from [the Qt app’s AlgizRune component](../../apps/desktop/AlgizRune.qml), using the mint from [its theme tokens](../../apps/desktop/ThemeTokens.js). The dark backing is for legibility on either GitHub theme.
- **Inbox and Review:** Actual product Qt Quick windows captured offscreen with Qt 6.8.2, software rendering and test doubles. Project names, runs, checks and diffs are synthetic fixtures.
- **Terminal:** Actual Rust terminal client in Foot under an isolated Sway compositor, using a generated clipboard fixture. The window rim is drawn by the compositor.

These are product captures, not proposed designs. No personal session or live provider supplied the content. Landing-page PNGs preserve the original image pixels and omit nonessential PNG metadata. Yylva_ original artwork and captures are provided under the repository’s [Apache 2.0 license](../../LICENSE).

To capture Qt fixtures on Linux with [Qt Quick Test](../../tests/qt-desktop/README.md), use a fresh temporary directory:

```sh
shots=$(mktemp -d)
bash tests/e2e/qt-desktop.sh --capture "$shots"
```

See [disposable display checks](../../TESTING.md#optional-disposable-displays) for terminal reproduction. These captures do not verify a live provider, local compositor rule or system clipboard.
