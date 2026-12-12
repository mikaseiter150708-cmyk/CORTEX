//! The built-in AI of spec 22: the wire protocol between the service and its helper process
//! `cortex-llm`, and the JSON-schema grammar that keeps the model's answers valid JSON.
//!
//! The helper itself (`src/main.rs`) loads an open model with llama.cpp (Metal) when built with the
//! `engine` feature. The service side — starting it on demand, the model catalogue and download,
//! the provider — lives in `cortex-core` (`llm::builtin`, `models`).

pub mod grammar;
pub mod proto;
