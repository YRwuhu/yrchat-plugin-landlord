# YRChat Landlord Plugin

An external Dou Dizhu example plugin for YRChat. The web UI lives at the repository root and the sandboxed Rust/WASM game core lives in `src-plugin/`.

## Requirements

- Node.js 18 or newer
- pnpm 11
- Rust stable with the `wasm32-wasip2` target

```powershell
rustup target add wasm32-wasip2
pnpm install
```

## Development

`pnpm dev` starts a browser preview with a local game-state mock. `pnpm check` type-checks the UI and runs the Rust rule-engine tests.

## Package

```powershell
pnpm build
```

The build creates `dist/dev.yrchat.landlord-<version>.yrplugin`. Install it from YRChat's game settings page.
