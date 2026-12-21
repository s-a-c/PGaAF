# a2ui

## Overview
The `pgaaf-surface-a2ui` workspace crate implements the Google A2UI v1.0 wire surface for PGaAF, including canonical frame codecs, null-safe optional and RE2-safe regex wrappers, discovery-driven UI projections, and the `/v3/a2ui/*` Axum HTTP/SSE router. Bundled Draft 2020-12 JSON Schema definitions live under `schemas/v1_0/` for test validation.

## Subdirectories & Boundaries
- `src`: [./src/README.md](./src/README.md) - A2UI v1.0 wire codec, `A2uiOptional`, `PortableClientRegex`, schema-scoped frame projections, and the `/v3/a2ui/stream` + `/v3/a2ui/action` Axum router.
