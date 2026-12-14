# ForgeCode

Independent Rust-native AI coding assistant. Early development, not a stable release.

## Status

The first implementation provides a native CLI, an early egui desktop shell, OpenAI-compatible streaming chat, provider presets, model discovery, SQLite history, OS keychain credentials, workspace path checks, explicit confirmation primitives, and Git inspection.

Provider presets: OpenAI, DeepSeek, Mistral, xAI, OpenRouter, Groq, Together AI, Fireworks AI, Ollama and LM Studio. These use the OpenAI Chat Completions protocol. Anthropic, Gemini, Azure OpenAI and Bedrock need separate adapters and are not implemented. Model tool calling is not wired into the conversation loop. The desktop shell is currently an early UI shell; use CLI for live chat.

## Build

Install Rust stable 1.95+ and a C toolchain for bundled SQLite.

    cargo build --release
    cargo run -- --help

Set FORGE_PROVIDER and the matching PROVIDER_API_KEY, then run forge chat . or forge run "Explain this project" .

Use FORGE_MODEL and FORGE_BASE_URL to configure the model and compatible endpoint. Local Ollama is available through FORGE_PROVIDER=ollama.

## CLI

forge chat, forge run, forge models, forge providers, forge config, forge doctor, forge auth, forge workspace, forge git and forge version.

## Security

Workspace path primitives reject traversal and symlink escapes. File writes and process execution primitives require interactive confirmation and commands are not run through an implicit shell. The current model chat path is text-only and does not execute tools. These controls are not a sandbox; do not use untrusted workspaces.

## License

Apache-2.0. See LICENSE.
