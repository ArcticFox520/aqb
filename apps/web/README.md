# AQB Next Web

React 19 + TypeScript + Vite 8 + Tailwind CSS 4 + shadcn/ui Base Nova.

## Development

```bash
pnpm install
pnpm --dir apps/web dev
```

Vite runs at `http://127.0.0.1:5173` and proxies `/api` to the Phase 1 Axum
server at `http://127.0.0.1:8787`.

## Verification

```bash
pnpm --dir apps/web lint
pnpm --dir apps/web typecheck
pnpm --dir apps/web test
pnpm --dir apps/web build
```

Phase 1 only exposes the dashboard and settings shell. Planned modules stay
disabled in navigation until their implementation phases.
