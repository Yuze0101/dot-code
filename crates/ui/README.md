# Dot Code UI

The Native Shell (NSH) application: one Rust component tree, drawn with
`nsh-glyph`, that targets TUI, desktop, web and mobile through `dot-code-host`.

```sh
nsh run crates/ui                 # this machine's backend; --target tui, web, ios, android, ...
nsh check crates/ui               # cargo check of the crate, then type checks App.test.tsx
nsh test crates/ui                # cargo test, then App.test.tsx headless
cargo run -p dot-code-ui          # the desktop backend directly
```

NSH-generated files stay in `crates/ui/.nsh/`; Cargo's in `target/`.
