# Third-party notices

Dot Code is MIT-licensed. It incorporates or adapts code and protocol designs from
third-party open-source projects:

## Freehands

Portions of the code-mode protocol, worker SDK, Bash, JavaScript and SQL workers,
prompts, and process-management patterns are adapted from
[zachgrayio/freehands](https://github.com/zachgrayio/freehands) under the MIT License.
See `licenses/Freehands-LICENSE.txt`.

Additional third-party components bundled by the ported workers are listed in:

- `licenses/freehands-javascript-NOTICES.md` (V8, oxc, and related crates)
- `licenses/freehands-sql-NOTICES.md` (DuckDB, Arrow, and related crates)

## Dot Code (previous main branch)

The provider client layer (OpenAI Responses, OpenAI-compatible Chat Completions, Anthropic
Messages), image handling, context helpers and magpie gateway discovery are adapted from the
previous Dot Code implementation under the project's MIT License.

## Bundled shell (Windows and uniform Bash parity)

Release bundles may include [niubash](https://github.com/unixwin/niubash) (`niu`), which is
MIT-licensed and bundles its own third-party components. Keep niubash's license and notices
with the redistributed binary.

## Rust crates

The binary is built from crates listed in `Cargo.lock`; their licenses are available from
their respective repositories. Use `cargo license` or `cargo deny` for a full dependency
report when redistributing.
