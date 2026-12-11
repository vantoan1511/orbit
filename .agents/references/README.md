# Orbit Curated Knowledge Base & Reference Catalog

This directory contains on-demand architectural decisions (ADRs) and domain gotchas for Orbit.

> **Progressive Disclosure Principle**:
> Do not read all files at once. Read this index first, then inspect only the specific document relevant to your task.

---

## Catalog Index

### 1. Architecture Decision Records (`architecture/`)
Deep rationale explaining **why** the system is built this way.
- [adr-002-configuration-system.md](file:///d:/Projects/orbit/.agents/references/architecture/adr-002-configuration-system.md) — Backend-controlled settings model and `~/.orbit/config.json`.
- [adr-003-storage-and-state.md](file:///d:/Projects/orbit/.agents/references/architecture/adr-003-storage-and-state.md) — Storage tiers and native desktop state persistence.

### 2. Hard-Earned Gotchas & Troubleshooting (`gotchas/`)
Domain traps and non-obvious quirks discovered during development.
- [updater-backward-compat.md](file:///d:/Projects/orbit/.agents/references/gotchas/updater-backward-compat.md) — Elevation-free `asInvoker` installer contract and backward compatibility for legacy Orbit updaters.

---

## How This Knowledge Base is Maintained
1. **Self-Improving via `/implement`**: When an unexpected deviation or gotcha is solved during implementation, the agent records it into the corresponding `gotchas/` file.
2. **Curated from User Corrections**: Repeated user corrections in `.agents/logs/` are synthesized into these reference docs using `curate_knowledge.py`.
3. **Repository Evidence Over Doc Text**: If a doc and the source code disagree, the source code and tests are authoritative. Docs capture invariants and rationale.
