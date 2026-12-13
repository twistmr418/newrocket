# Contributing

- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test` before opening a pull request.
- A new or changed physics model needs a reference case in `validation/cases` with its source.
- A new material value needs a source in the same file. Never copy MMPDS or MatWeb data.
- Code ported from OpenRocket must keep its original copyright notice and say which file it came from.
- If AI tools helped, say so in the pull request and describe how you checked the result.
