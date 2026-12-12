# Global rules

Answer in short sentences. Ask before you add a dependency.

## Code style

- Rust: no unwrap outside tests, errors carry context.
- Commit messages in English, one line, imperative.
- Never touch generated files under target/.
- Keep functions under sixty lines where that reads better; split by step, not by size alone.

## Reviews

Before a change is called done, run the formatter, the linter and the whole test suite. If one of them is skipped, say so in the summary. A red test is never "unrelated" until someone has read it.
