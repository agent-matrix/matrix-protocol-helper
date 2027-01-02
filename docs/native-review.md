# Reviewing a disposable desktop install

The link is a request. Only an affirmative native dialog can submit a pilot install. Use Rust 1.89 or later for the advisory file lock. The helper accepts matching `entity` and `id` parameters and rejects disagreement, options, foreign hubs and conflicting aliases even outside the pilot.

## Rehearse locally

Use an operator-owned directory on a local disk. Place a copy of `src-tauri/tests/fixtures/catalog.json` there and create a writable empty `review.lock` once. Never replace the lock while a client is running. Put the reviewed hello-mcp checkout at `hello-mcp/` under the same directory. Set `MATRIX_INSTALL_REVIEW_DIR` to the absolute directory at app launch. Keep the directory, runtime and checkout outside website and package control. This is a local snapshot with synthetic evidence, without a live catalog fetch.

Use the managed build of [the paired CLI](https://github.com/agent-matrix/matrix-cli/pull/13) and its paired SDK. The desktop pilot supports the Linux offline fixture only. Open `matrix://install?id=hello-mcp`. Review the version, digest, local source, installer, destination, dependencies and write scope. The native confirmation launches the managed CLI with separate arguments for `first-call --checkout <local-path> --yes --json`. Its pinned source checks run before the temporary install. It must report removal, the same release and no probe. No fallback to a system executable or general install.

Replace the snapshot while the dialog is open to test drift. A changed unversioned resolution needs fresh approval and a pinned request cannot change version. Unreviewed releases cannot reach the paired CLI. Close or cancel to discard the request. Repeated links while locked are dropped, including from another process using the same lock. An intentional new request after completion requires new confirmation. The operator controls the managed executable and files. The lock does not protect against a hostile local operator.

## Check and disable

Run `cargo test --manifest-path src-tauri/tests/headless/Cargo.toml` to test the same module without GUI libraries. Set `MATRIX_TEST_CLI` to the absolute reviewed executable in the test environment only and use `-- --include-ignored` for the paired CLI check. Run `cargo test --manifest-path src-tauri/Cargo.toml` on a desktop build host.

Unset `MATRIX_INSTALL_REVIEW_DIR` and restart to restore the prior in-app approval flow. Manual CLI setup stays separate. This does not enroll a release or publish an artifact.
