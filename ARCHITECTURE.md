# Architecture

The initial implementation is a single Rust package to keep the early development surface small. Modules separate CLI, GUI, provider transport, workspace operations, persistence, configuration and Git inspection.

The provider module implements the OpenAI Chat Completions streaming wire format. Provider presets are configuration, not a claim of vendor-specific SDK support. SQLite stores conversation content and metadata, never provider secrets. The eframe desktop shell is a native Rust interface. As protocol and tool orchestration contracts stabilize, modules can be extracted into independent crates.
