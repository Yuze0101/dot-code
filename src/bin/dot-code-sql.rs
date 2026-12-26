#![forbid(unsafe_code)]

fn main() -> anyhow::Result<()> {
    dot_code::workers::sql::main()
}
