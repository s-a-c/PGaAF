# Episode 5: One Contract, Eight Surfaces

## Step 1: Join pg_catalog with contract metadata

The discover_surface function runs as SECURITY INVOKER. It joins real pg_catalog facts with runtime.contract_metadata annotations. Unsupported client major versions fail with SQLSTATE P0012.

## Step 2: Filter visible operations with FORCE RLS

FORCE ROW LEVEL SECURITY filters every catalog row per caller. Each principal receives only operations allowed for its active tenant, instance, and policy epoch. Hidden operations never leak into OpenAPI or MCP manifests.

## Step 3: Emit version 3.3 manifest and TypeCatalog

Discovery returns version 3.3 with typed inputs, outputs, error codes, and budget weights. It includes reusable JSON Schema definitions in TypeCatalog. Zero diff passes between the emitted manifest and the live SQL catalog.

## Step 4: Isolate wire models inside foundation

All eight surface crates import wire contracts only from crates/foundation. Surface crates carry zero SQL driver dependencies. Cargo metadata checks enforce this rule automatically.

## Step 5: Render eight leaf surfaces

Wave 1 ships CLI, HTTP, and MCP surfaces. Wave 2 adds hypermedia Web and Ratatui TUI surfaces. Wave 3 adds A2UI, Rex live panes, and Desktop-Slint. Desktop-Slint stays outside Cargo default-members.
