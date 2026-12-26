# Releasing

Dot Code ships as three things:

- **crates.io crate `dot-code-cli`** — the single Rust package containing the library, the
  `dot-code` binary and the three worker binaries (`dot-code-{bash,javascript,sql}`);
  `cargo install dot-code-cli` installs all four.
- **GitHub Release bundles** — `dot-code-<triple>.tar.gz|zip`: the `dot-code` binary, the three
  `dot-code-{bash,javascript,sql}` workers, `code_modes/*.toml`, licenses and optional `shell/niu`.
- **npm wrapper `dot-code-cli`** — installs the `dot-code` command; its postinstall downloads the
  matching platform bundle from the GitHub release for its version.

`crates/xtask` is the only remaining workspace-internal crate (`publish = false`).

## Version bump

1. `Cargo.toml`: `[workspace.package] version` (the `dot-code-cli` package inherits it).
2. `npm/package.json`: `version`.
3. `cargo check --workspace` (refreshes `Cargo.lock`), then commit.

## Cut a release

```sh
git tag -a v0.1.2 -m "dot-code v0.1.2"
git push origin v0.1.2
```

The tag push runs `.github/workflows/release.yml`:

| job | what it does |
|---|---|
| `bundle` (matrix) | `cargo build --workspace --release --locked` + `xtask bundle`; archives `dot-code-<triple>.tar.gz`. Linux runs on the self-hosted runner `[self-hosted, linux, x64]`; macOS runs on a hosted runner and is `continue-on-error`. Windows bundles are temporarily disabled (DuckDB/V8 MSVC link conflict). |
| `release` | creates/updates the GitHub release and uploads the archives (runs whenever any bundle succeeded). |
| `publish` | calls the reusable `publish.yml`: sets the npm version from the tag, publishes the `dot-code-cli` crate to crates.io when `CARGO_REGISTRY_TOKEN` is set, and runs `npm publish --access public` in `npm/`. |

Publishing can be re-run without rebuilding bundles:

```sh
gh workflow run publish.yml -f tag=v0.1.2 --ref main
```

## Secrets and environment

| name | where | used for |
|---|---|---|
| `NPM_TOKEN` | repository secret (passed as `NODE_AUTH_TOKEN`) | `npm publish`; needs a granular access token with package write **and "Bypass 2FA" enabled** (CI cannot answer an OTP) |
| `CARGO_REGISTRY_TOKEN` | `crates io release` environment | `cargo publish --locked` for the single `dot-code-cli` crate; the step is skipped while the token is unset |

For local npm publishes: `npm login` (or put the token in `~/.npmrc` as
`//registry.npmjs.org/:_authToken=...`).

## npm package name

`dot-code` is rejected by npm as too similar to the existing `dotcode` package; the package is
`dot-code-cli` and the installed binary is still `dot-code`. A brand-new package can briefly
show a `0.0.0-stage` placeholder while npm finishes processing the first publish — `latest`
switches to the real version when it lands.

## CI and branch protection

- `ci.yml` runs on pushes/PRs to `main` only: `linux (self-hosted)` on the self-hosted runner
  (`[self-hosted, linux, x64]`), plus a non-blocking macOS job on a hosted runner. Windows is
  temporarily excluded from both CI and release bundles.
- `main` protection: pull request required (0 approvals), strict required status check
  `linux (self-hosted)`, linear history, no force pushes or deletions.
- Self-hosted runner: `actions-runner/dot-code` registered for this repo (labels
  `self-hosted, linux, x64`), run as a systemd user unit when installed on a workstation.
