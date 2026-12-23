# CI and release builds

Last updated: 2026-12-22

Builds run on Gitea Actions at `https://git.lunatick.dedyn.io` ([Actions tab](https://git.lunatick.dedyn.io/Viper33802/RB-TitleMgr/actions)). Testers get installers only from releases built here (also copied to GitHub), never from local builds.

## Workflows

| File | Runs on | Does |
|---|---|---|
| `.gitea/workflows/ci.yml` | every push and pull request to `main` (and manually) | `npm ci`, `tsc --noEmit`, frontend build, `cargo test --workspace`, `cargo clippy --workspace --all-targets` (report only) |
| `.gitea/workflows/release.yml` | a pushed `v*` tag (and manually) | tests, then the Tauri bundler on each runner; on a tag, attaches the installers to a Gitea pre-release |

Sample-data tests (`VISTADB_SAMPLE`, `PLC_SAMPLE`, `VISTADB_DUMP`) skip in CI: real `profile.data` / `inventory.data` (`input/`) are never committed, uploaded or attached.

## Runners

Two self-hosted runners serve all repositories on the instance (setup details: RB-ModTool `docs/runners.md`). There is **no Windows runner**.

| Label (`runs-on`) | Where | Used for |
|---|---|---|
| `ubuntu-latest` | Docker on TrueNAS (`catthehacker/ubuntu:act-24.04`) | CI; Linux `.deb` / `.rpm` / `.AppImage`; Windows NSIS installer cross-built with `cargo-xwin` |
| `macos-latest` | directly on the M3 Max Mac (host mode, Homebrew Rust, Node from nvm) | macOS `.dmg` and zipped `.app`, Apple Silicon only |

The macOS job only runs while the Mac is on and its runner is running; until then it waits in the queue. Its runner has no Node.js on `PATH`, so that job uses shell steps only and adds the newest nvm Node itself.

## Release files

`RB-TitleMgr-<tag>-windows-x64-setup.exe`, `-linux-amd64.deb`, `-linux-x86_64.rpm`, `-linux-x86_64.AppImage`, `-macos-arm64.dmg`, `-macos-arm64.app.zip`.

- Nothing is code-signed: Windows SmartScreen and macOS Gatekeeper warn on first launch (macOS: right-click → Open).
- File names use the tag, but the version the app reports comes from `src-tauri/tauri.conf.json`; bump it before tagging.

## Making a release

```bash
git tag v0.1.0-alpha.1
git push origin v0.1.0-alpha.1
```

Both jobs attach their files to the same release. To check a release build without publishing, run the `release` workflow manually from the Actions tab (Linux/Windows installers are kept as a run artifact; the macOS job only builds).

## GitHub copy

The repo and its tags reach [GitHub](https://github.com/viper33802/RB-TitleMgr) through a Gitea push mirror. Releases are not part of a mirror, so each build job also uploads its files to the GitHub release for the tag (`scripts/github-release-upload.sh`).

- **Secret:** `GH_RELEASE_TOKEN` in the Gitea repo's Actions secrets: a GitHub fine-grained token for this repository only, with *Contents: Read and write*. It expires, so renew it when the step starts failing with 401. Without it the step is skipped with a warning.
- **Mirror:** turn on *Sync when new commits are pushed*. The step waits up to 30 minutes for the tag to arrive; if it gives up, synchronize the mirror and re-run the job.
- **Notes:** title and notes are copied from the Gitea release when the GitHub release is first created. Later edits are not copied.
