//! The plugin process (02 §10.3) as its own program, for the tests of `cortex-core`; the app runs
//! the same code as `cortex plugin-host`.

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(u8::try_from(cortex_core::plugins::host::run()).unwrap_or(1))
}
