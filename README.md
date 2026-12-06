# AERA

AERA is a personal-first macOS desktop AI assistant built with **Tauri 2**, **React 19**, **TypeScript**, **Rust**, and **SQLite**.

## Architecture Overview

AERA enforces a strict separation between its Rust intelligence core and React desktop interface:

- **Rust Core (`src-tauri/src/`)**: Source of truth for AI provider adapters, centralized provider & variant resolution, per-variant model catalog resolution, Quick / Conversation / Deep routing, resilient fallback, SSE streaming & cancellation lifecycle, AEAD encrypted credential vault, Personal Memory extraction/retrieval, User Preferences, and SQLite persistence.
- **React 19 Desktop UI (`src/`)**: Two-window macOS layout (main workspace + synchronized floating sidebar) providing AI Chat, Settings (Provider Variant Management, Model Routing, Response Preferences), and Personal Memory management.

## Multi-Provider Intelligence & Provider Variants

### Provider vs Provider Variant

AERA separates **Providers** (protocol adapters) from **Provider Variants** (user-defined API key configurations):

| Parent Provider (`provider_id`) | Shared Adapter | Protocol & Auth |
| --- | --- | --- |
| `tokenmurah` | `TokenMurahProvider` | `POST /v1/chat/completions`, `GET /v1/models`, `Authorization: Bearer <key>` |
| `openai` | `OpenAIProvider` | `POST https://api.openai.com/v1/chat/completions`, `GET /v1/models`, `Authorization: Bearer <key>` |
| `gemini` | `GeminiProvider` | `POST https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` & `:streamGenerateContent?alt=sse`, `GET /v1beta/models`, `x-goog-api-key` |

- Multiple user-defined variants (e.g. `TokenMurah Cheap`, `TokenMurah Performance`, `OpenAI Personal`, `OpenAI Work`) are stored in SQLite (`provider_variants`, migration v4) and share a single parent protocol adapter per provider.
- Execution resolves `Provider → Provider Variant → Credential → Shared Adapter → Model` via stateless per-request `VariantBoundProvider` bindings so concurrent requests across variants never share or overwrite credentials.

### Security & Credential Storage

- Credentials are keyed by variant UUID (`variant:<uuid>`) inside AERA's AEAD ChaCha20-Poly1305 vault (`vault/credentials.vault` + `vault/.vault.key`, HKDF-SHA256 derived encryption subkey, atomic `0600` file / `0700` directory creation).
- API keys are never stored in SQLite or plaintext files, never logged, never included in `Debug` output or error messages, and never returned to the React frontend.
- Honest security trade-off: `keyring` (macOS Login Keychain) is intentionally disabled on unsigned/ad-hoc development builds to prevent repeated macOS Keychain password prompts across rebuilds; local `0600` files protect against other OS users on the machine but are not equivalent to macOS Keychain ACL/hardware isolation for processes running under the same user UID.
- On startup, legacy provider-level credentials are idempotently migrated to default variants (`TokenMurah Default`, `OpenAI Default`, `Gemini Default`) and verified via readback before removing legacy entries.

## Development & Validation

### Build Frontend

```bash
npm run build
```

### Format, Check, and Test Rust Backend

```bash
cd src-tauri
cargo fmt --check
cargo check
cargo test
```
