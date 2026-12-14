# ForgeCode

Independent Rust-native AI coding assistant. Active development; not a stable release.

## Current implementation

- Native Rust CLI and egui desktop application sharing one agent engine.
- OpenAI-compatible Chat Completions API with streamed text and incremental tool-call parsing.
- Tool loop with project file listing, file reads, literal search, approved file writes and approved process execution.
- SQLite conversation persistence and OS-keychain API credentials.
- Workspace-relative path validation and Git status/diff/history commands.
- Desktop conversation, workspace explorer, file preview, diff panel and explicit terminal command approval.
- CI matrix for Linux, Windows and macOS.

## Providers

The current adapter targets OpenAI-compatible Chat Completions APIs. Presets: OpenAI, DeepSeek, Mistral, xAI, OpenRouter, Groq, Together AI, Fireworks AI, Ollama and LM Studio. Tool calling depends on the selected model and endpoint supporting the OpenAI tool-calling format. These presets have not all been verified against live accounts.

Anthropic, Google Gemini, Azure OpenAI and AWS Bedrock are not implemented yet.

## Build

Rust stable 1.95+ is required. Linux builds need pkg-config and libdbus development headers for the Secret Service keyring backend.

    cargo build --release
    cargo run -- --help
    cargo run -- chat .
    cargo run -- run "Inspect this project and identify the highest priority issue" .

Set FORGE_PROVIDER and FORGE_MODEL to select an endpoint/model. Set FORGE_BASE_URL for compatible custom endpoints. Credentials can be provided via the matching PROVIDER_API_KEY environment variable or stored with:

    cargo run -- auth openai

For local Ollama, start its service and set FORGE_PROVIDER=ollama. Local endpoints do not require a key.

## CLI

Commands: chat, run, models, providers, config, doctor, auth, workspace, git and version.

## Security notes

The agent asks before every write and process execution. Process invocation uses a program plus argv (not an implicit shell). Workspace paths reject parent traversal and symlink escapes. These checks are not an OS sandbox and cannot eliminate TOCTOU races. Review proposed actions and do not run ForgeCode against untrusted projects.

## Known limitations

- Only OpenAI-compatible provider protocol is currently implemented.
- Agent loop is bounded to 10 model turns and has no robust context compaction/cancellation yet.
- GUI is functional early development, not a polished IDE: no Markdown renderer, syntax highlighting, full conversation browser, or persistent settings UI yet.
- Terminal panel currently accepts a simple executable plus whitespace-separated arguments.
- Git UI currently exposes diff; branch, commit and history workflows remain incomplete.
- Integration tests against mock provider servers and platform packaging are still in progress.

## License

Apache-2.0. See [LICENSE](LICENSE).
