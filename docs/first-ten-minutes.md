# Your first ten minutes with Yylva_

Change one file, check the diff, apply the change and undo it. You drive
the real Rust client and daemon. A test worker supplies two scripted turns.
The walkthrough creates a temporary Git repository, a separate home and
a private database. It leaves your checkout and installed profile alone.

## Before you start

Use a trusted checkout on Linux. Install Git, Bash, jq, a C compiler and
Rust through rustup. Install GNU coreutils and util-linux with
`setpriv --pdeathsig`. Keep Git and jq on the normal system path
(`/usr/bin` or `/bin`). Use a UTF-8 terminal. A window of 116 columns by
32 rows fits the example. No model login, token, GUI or installation of
Yylva_ is necessary.

From the repository root, build once with the
[pinned toolchain](../rust-toolchain.toml).

```sh
cargo build --workspace --bins --locked
```

Allow extra time for the first build. Cargo and rustup may download
dependencies. With a populated cache, add `--offline` to the Cargo command.

## Minute 1 · Find the waiting run

```sh
tools/try-yylva
```

The dashboard opens on **Runs**. Look for **Update proof.txt**. The worker
has submitted a plan and is waiting for you. Press **Enter** to inspect it.
Read the expected result. The file should contain `after`.

## Minutes 2–4 · Approve the plan

Press **a** with the plan visible. Read the prompt and press **Enter**.
Press **r** to refresh until the run shows **Done**. The worker has
changed a file in its own worktree. The project's copy still says `before`.

## Minutes 5–7 · Review the exact change

Press **v** to open Reviews. The list starts empty. Press **n** to create
a review. Look for one file in **Changed files** and check the numbered
diff for `proof.txt`.

```diff
-before
+after
```

Press **a**, then **Enter** to approve the review. The dashboard now
offers **A apply**. Approval records your decision. It leaves the
project's file unchanged.

## Minutes 8–10 · Apply and undo

1. Press **Shift+A**. Confirm **Apply to workspace** with **Enter**.
   The temporary project now contains `after`.
2. Press **u**. Confirm **Undo in workspace** with **Enter**.
   The project contains `before` again. **A apply** becomes available.
3. Press **q** to go back one level at a time until the dashboard closes.
   From this screen it takes three presses. Expect **Walkthrough closed**.
   The script stops its own daemon and removes the temporary project.

To stop early, cancel an open confirmation with **Esc**. Back out with
**q**. Run the same command again for a fresh project.

## Check the result independently

On Linux with util-linux `script` installed, the
[keyboard test](../tests/e2e/first-run.sh) drives these steps and reads
the file after approval, after apply and after undo. It checks cleanup too.

```sh
bash tests/e2e/first-run.sh
```

For the forest prompt and image paste, see the [terminal guide](terminal.md).
For the same decisions in Qt, see the [desktop keys](../apps/desktop/README.md). Live model quality,
remote devices and real desktop integration need separate owner checks.
