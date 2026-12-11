# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0](https://github.com/driftcell/rmcp-codemode/compare/v0.2.1...v0.3.0) - 2026-12-11

### Added

- *(search)* add grouped progressive-disclosure browsing ([#22](https://github.com/driftcell/rmcp-codemode/pull/22))

## [0.2.1](https://github.com/driftcell/rmcp-codemode/compare/v0.2.0...v0.2.1) - 2026-12-10

### Fixed

- *(handler)* tailor non-direct tool guidance ([#19](https://github.com/driftcell/rmcp-codemode/pull/19))

### Other

- add complete api usage guide ([#21](https://github.com/driftcell/rmcp-codemode/pull/21))

## [0.2.0](https://github.com/driftcell/rmcp-codemode/compare/v0.1.1...v0.2.0) - 2026-12-10

### Added

- *(search)* add optional jieba segmentation ([#15](https://github.com/driftcell/rmcp-codemode/pull/15))

### Fixed

- *(ci)* refresh msrv lockfile before checking ([#18](https://github.com/driftcell/rmcp-codemode/pull/18))
- *(search)* normalize unicode and reject tokenless queries ([#11](https://github.com/driftcell/rmcp-codemode/pull/11))
- *(handler)* enforce exposure in get_tool ([#8](https://github.com/driftcell/rmcp-codemode/pull/8))
- *(render)* align empty plaintext search output ([#12](https://github.com/driftcell/rmcp-codemode/pull/12))
- *(search)* clamp zero max limit safely ([#10](https://github.com/driftcell/rmcp-codemode/pull/10))
- *(runtime)* classify quickjs errors structurally ([#9](https://github.com/driftcell/rmcp-codemode/pull/9))
- *(handler)* propagate code mode lifecycle info ([#7](https://github.com/driftcell/rmcp-codemode/pull/7))

### Other

- *(search)* configure jieba through search config ([#17](https://github.com/driftcell/rmcp-codemode/pull/17))
- verify feature combinations and msrv ([#14](https://github.com/driftcell/rmcp-codemode/pull/14))
- clarify operational safety semantics ([#13](https://github.com/driftcell/rmcp-codemode/pull/13))

## [0.1.1](https://github.com/driftcell/rmcp-codemode/compare/v0.1.0...v0.1.1) - 2026-12-10

### Fixed

- preserve javascript contextual keywords ([#4](https://github.com/driftcell/rmcp-codemode/pull/4))

### Other

- use pull request title in quick start ([#5](https://github.com/driftcell/rmcp-codemode/pull/5))
- add release-plz automation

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
