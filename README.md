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

The OpenAI-compatible adapter supports OpenAI, DeepSeek, Mistral, xAI, OpenRouter, Groq, Together AI, Fireworks AI, Ollama and LM Studio. Dedicated streaming/function-calling adapters are implemented for Anthropic Messages API, Google Gemini Generative Language API and Azure OpenAI deployment endpoints. Tool calling depends on the selected model and endpoint supporting the relevant API feature. These integrations have not all been verified against live provider accounts.

AWS Bedrock is not implemented; its SigV4 signing and model-specific request formats need a dedicated adapter.

## Build

Rust stable 1.95+ is required. `Cargo.lock` is committed and CI uses `--locked` to make dependency resolution reproducible. Linux builds need pkg-config and libdbus development headers for the Secret Service keyring backend.

    cargo build --release
    cargo run -- --help
    cargo run -- chat .
    cargo run -- run "Inspect this project and identify the highest priority issue" .

Set FORGE_PROVIDER and FORGE_MODEL to select an endpoint/model. Set FORGE_BASE_URL for compatible custom endpoints. Credentials can be provided via the matching PROVIDER_API_KEY environment variable or stored with:

    cargo run -- auth openai

The tag-triggered release workflow produces platform binary archives (tar.gz on Linux/macOS, zip on Windows). It does not yet produce signed installers such as MSI, DEB or PKG.

For local Ollama, start its service and set FORGE_PROVIDER=ollama. Local endpoints do not require a key. For Anthropic set FORGE_PROVIDER=anthropic; for Gemini set FORGE_PROVIDER=gemini; for Azure set FORGE_PROVIDER=azure, AZURE_OPENAI_ENDPOINT (or FORGE_BASE_URL) to the full deployment URL, FORGE_MODEL to the deployment name, and optionally AZURE_OPENAI_API_VERSION.

## Validation

Run the same checks used by GitHub Actions:

    cargo fmt --all -- --check
    cargo clippy --all-targets --all-features -- -D warnings
    cargo test --all-features
    cargo build --release
    cargo build --no-default-features --release

The test suite includes workspace path/symlink boundaries, write-size limits, denied file/process operations, secret environment filtering and child-process isolation, agent tool-loop simulations, provider SSE parsing and a local mock HTTP server for the OpenAI-compatible streaming adapter. Anthropic and Gemini streaming event conversion have focused parser tests. No provider test uses a real API key or external service. Live-provider compatibility still needs validation with real accounts.

CI runs this matrix on Ubuntu, Windows and macOS. The subprocess-isolation test uses a CI-provided sentinel environment variable to verify that child processes do not inherit it. A check is considered passed only when the corresponding GitHub Actions job reports success for the current PR head; cancelled, queued, action-required and failed runs are not passes.

## CLI

Commands: chat, run, models, providers, config, doctor, auth, workspace, git and version.

## Security notes

The agent asks before every write and process execution; a rejected operation terminates the current agent turn rather than allowing a different tool to bypass the denial. Process invocation uses a program plus argv (not an implicit shell). Child processes start with a cleared environment and receive only non-secret parent variables; known secret values are redacted from captured output. Workspace paths reject parent traversal and symlink escapes. These checks are not an OS sandbox and cannot eliminate TOCTOU races. Review proposed actions and do not run ForgeCode against untrusted projects.

## Known limitations

- AWS Bedrock is not implemented; provider adapters have not all been verified against live accounts.
- Agent loop is bounded to 10 model turns and has no robust context compaction, cancellation or token/usage accounting.
- GUI is functional early development, not a polished IDE: no Markdown renderer, syntax highlighting, or persistent conversation browser. Provider/model selection is in-memory; API keys are stored in the OS keychain.
- Terminal panel currently accepts a simple executable plus whitespace-separated arguments.
- Git UI exposes status, diff and history; branch switching, staging, commit creation and push workflows remain incomplete.
- Local mock-HTTP coverage exercises the OpenAI-compatible, Anthropic Messages, Gemini Generative Language and Azure OpenAI streaming adapters (including tool-call conversion and provider auth headers). The mocks do not validate live provider accounts, current model availability or provider-side billing/quotas. Release archives are automated; signed native installers are not yet produced.

## License

Apache-2.0. See [LICENSE](LICENSE).
