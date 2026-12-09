# Reusable crates on the Gitea Cargo registry

The file-format crates in `crates/` are published to the self-hosted Gitea
Cargo registry, so other Redbox projects can depend on them. They are not on
crates.io.

| Crate | What it does |
|---|---|
| `plc-archive` | inventory.data (ProductLookupCatalog) reader / writer |
| `vistadb3` | VistaDB 3.5 reader / writer (profile.data) |
| `rbrecord` | Redbox record text (Lua table literals in profile.data) parser / serializer, optional `serde` feature |
| `labels` | SLS12 barcode label sheet PDF generation (DataMatrix) |
| `snapstore` | deduplicated, compressed snapshots of the data-file pair |

The crates have no dependencies on each other, so you can publish them in any
order. License: `MIT OR Apache-2.0`.

- Registry name used here: `gitea`
- Sparse index: `sparse+https://git.lunatick.dedyn.io/api/packages/Viper33802/cargo/`
- Package list in the web UI: <https://git.lunatick.dedyn.io/Viper33802/-/packages>

## Using the crates in another project

1. Add the registry, either in that project's `.cargo/config.toml` or
   globally in `~/.cargo/config.toml`:

   ```toml
   [registries.gitea]
   index = "sparse+https://git.lunatick.dedyn.io/api/packages/Viper33802/cargo/"
   ```

2. Depend on the crates with `registry = "gitea"`:

   ```toml
   [dependencies]
   plc-archive = { version = "0.1", registry = "gitea" }
   vistadb3    = { version = "0.1", registry = "gitea" }
   rbrecord    = { version = "0.1", registry = "gitea", features = ["serde"] }
   ```

   Or from the command line:

   ```bash
   cargo add plc-archive --registry gitea
   ```

3. Gitea's package visibility follows the owner (the `Viper33802` account).
   If the account or its packages are not public, reading the index also
   needs a token. In that case, put this in the consumer's
   `~/.cargo/config.toml`:

   ```toml
   [registry]
   global-credential-providers = ["cargo:token"]
   ```

   Then run `cargo login --registry gitea` with a token that has the
   `read:package` scope.

## Publishing (maintainer)

### Token setup (one time, done by you)

1. In Gitea, open **Settings → Applications → Generate New Token**. Give it
   the `write:package` scope (this includes read).
2. Store the token with Cargo. It goes to `~/.cargo/credentials.toml` and
   never into this repo:

   ```bash
   cargo login --registry gitea
   ```

   When prompted, paste the token in the form `Bearer <token>`, with the
   literal word `Bearer`, a space, then the token. Gitea's Cargo registry
   expects that form.

### Release steps

Most crates take their version from `[workspace.package] version` in the
root `Cargo.toml`. A crate that is released on its own sets `version` in its
own `Cargo.toml` instead (vistadb3 does, from 0.2.0). Bump the right one,
commit, then check
before you upload:

```bash
cargo publish -p plc-archive --registry gitea --dry-run
```

Publish each crate:

```bash
cargo publish -p plc-archive --registry gitea
cargo publish -p vistadb3 --registry gitea
cargo publish -p rbrecord --registry gitea
cargo publish -p labels --registry gitea
cargo publish -p snapstore --registry gitea
```

Own versions so far: vistadb3 (from 0.2.0), plc-archive and labels (from 0.1.1).

### The TitleManager crates (titlemgr-core, titlemgr-web, titlemgr-http)

These let another program host TitleManager in a browser (see [web-host.md](web-host.md)).
They are released with the app and share its version (`src-tauri/Cargo.toml`,
`tauri.conf.json`, `package.json`): bump all six together.

- A `v*` tag publishes them from Gitea Actions (`release.yml`, job `crates`). That job needs a
  repository secret **`CARGO_REGISTRY_TOKEN`**: a token with the `write:package` scope, the token
  itself (the job adds `Bearer`). Without the secret the job skips publishing with a warning.
- titlemgr-core depends on the library crates through the registry, so a library change it needs
  must be published (with a new version) **before** the tag.
- By hand, after `npm run build`:

  ```bash
  rm -rf crates/titlemgr-web/dist && cp -R dist crates/titlemgr-web/dist
  cargo publish --registry gitea --allow-dirty -p titlemgr-core -p titlemgr-web -p titlemgr-http
  ```

  `crates/titlemgr-web/dist` is gitignored, hence `--allow-dirty`; the crate's `include` list
  packages it.

Every crate has `publish = ["gitea"]`, so Cargo refuses to send these
crates to crates.io by accident. The app crate (`src-tauri`) has
`publish = false`.

You can't overwrite a version that is already published. To pull a bad
release, yank it (`cargo yank --registry gitea --version X.Y.Z <crate>`) or
delete it in the Gitea package UI, then publish a new version.

The app inside this repo still uses the crates through `path =`
dependencies. Nothing here changes how the app builds.
