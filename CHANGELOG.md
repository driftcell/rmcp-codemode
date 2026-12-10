# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-10

### Added

- `CodeMode` middleware for progressive tool discovery and sandboxed JavaScript orchestration over existing `rmcp` servers.
- Fielded BM25F search, namespace filtering, exact tool lookup, and configurable tool exposure controls.
- TypeScript declaration generation with schema sanitization and namespace collision validation.
- QuickJS execution with tool policies, resource limits, console capture, cooperative cancellation, and safe result serialization.
- Markdown fence removal and line-preserving TypeScript input preprocessing.
- Global, per-request, and keyed catalog scopes with paginated tool discovery.
- Configurable renderers and bounded execution-result output.

[unreleased]: https://github.com/driftcell/rmcp-codemode/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/driftcell/rmcp-codemode/releases/tag/v0.1.0
