import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import viteConfig from '../../../vite.config.ts'

describe('Rust Build Profile & Crate Type Contracts', () => {
  it('Cargo.toml configures lean dev debuginfo while preserving release ThinLTO', () => {
    const cargoToml = fs.readFileSync(path.resolve('Cargo.toml'), 'utf8')

    assert.match(
      cargoToml,
      /\[profile\.dev\][\s\S]*?debug\s*=\s*"line-tables-only"/,
      'Cargo.toml [profile.dev] must configure debug = "line-tables-only"'
    )
    assert.match(
      cargoToml,
      /\[profile\.dev\.package\."\*\"\][\s\S]*?debug\s*=\s*0/,
      'Cargo.toml [profile.dev.package."*"] must configure debug = 0'
    )
    assert.match(
      cargoToml,
      /\[profile\.release\][\s\S]*?lto\s*=\s*"thin"/,
      'Cargo.toml [profile.release] must retain lto = "thin"'
    )
  })

  it('src-tauri/Cargo.toml builds only rlib crate-type for desktop', () => {
    const tauriCargoToml = fs.readFileSync(path.resolve('src-tauri/Cargo.toml'), 'utf8')

    assert.match(
      tauriCargoToml,
      /\[lib\][\s\S]*?crate-type\s*=\s*\[\s*"rlib"\s*\]/,
      'src-tauri/Cargo.toml [lib] must set crate-type = ["rlib"]'
    )
    assert.doesNotMatch(
      tauriCargoToml,
      /staticlib|cdylib/,
      'src-tauri/Cargo.toml must not build unused mobile staticlib or cdylib crate types'
    )
  })
})

function flattenPluginNames(plugins: unknown): string[] {
  if (!Array.isArray(plugins)) return []
  const names: string[] = []
  for (const entry of plugins) {
    if (Array.isArray(entry)) {
      names.push(...flattenPluginNames(entry))
    } else if (entry && typeof entry === 'object' && 'name' in entry) {
      const name = (entry as { name?: unknown }).name
      if (typeof name === 'string') {
        names.push(name)
      }
    }
  }
  return names
}

describe('Tauri, Vite & ESLint Build Optimization Contracts', () => {
  it('src-tauri/tauri.conf.json runs beforeBuildCommand with --with-frontend and retains lzma compression', () => {
    const tauriConf = JSON.parse(fs.readFileSync(path.resolve('src-tauri/tauri.conf.json'), 'utf8'))

    assert.equal(
      tauriConf.build?.beforeBuildCommand,
      'node --experimental-strip-types scripts/build-gpui-sidecar.ts --with-frontend'
    )
    assert.equal(tauriConf.bundle?.windows?.nsis?.compression, 'lzma')
  })

  it('vite.config.ts conditionally enables vueDevTools only in serve mode', () => {
    assert.equal(
      typeof viteConfig,
      'function',
      'vite.config.ts must export a defineConfig(({ command }) => ...) function'
    )

    const buildConfig = viteConfig({ command: 'build', mode: 'production' })
    const serveConfig = viteConfig({ command: 'serve', mode: 'development' })

    const buildPlugins = flattenPluginNames(buildConfig.plugins)
    const servePlugins = flattenPluginNames(serveConfig.plugins)

    assert.equal(
      buildPlugins.some((name) => name.toLowerCase().includes('devtools')),
      false,
      `vueDevTools must be excluded during build, found: ${buildPlugins.join(', ')}`
    )
    assert.equal(
      servePlugins.some((name) => name.toLowerCase().includes('devtools')),
      true,
      `vueDevTools must be included during serve, found: ${servePlugins.join(', ')}`
    )
  })

  it('package.json enables ESLint --cache on lint and defines lint:check without --fix', () => {
    const pkg = JSON.parse(fs.readFileSync(path.resolve('package.json'), 'utf8'))
    const scripts = pkg.scripts ?? {}

    assert.match(String(scripts.lint ?? ''), /--cache/, 'scripts.lint must include --cache')
    assert.match(
      String(scripts['lint:check'] ?? ''),
      /--cache/,
      'scripts["lint:check"] must include --cache'
    )
    assert.match(
      String(scripts['lint:check'] ?? ''),
      /--max-warnings\s+0/,
      'scripts["lint:check"] must include --max-warnings 0'
    )
    assert.doesNotMatch(
      String(scripts['lint:check'] ?? ''),
      /--fix/,
      'scripts["lint:check"] must not pass --fix'
    )
  })
})

function extractJobBlock(yml: string, jobName: string): string {
  const marker = `\n  ${jobName}:`
  const start = yml.indexOf(marker)
  assert.ok(start !== -1, `workflow must define a ${jobName} job`)
  const rest = yml.slice(start + marker.length)
  const nextJobMatch = rest.match(/\n  [a-zA-Z0-9_-]+:/)
  return nextJobMatch?.index !== undefined
    ? yml.slice(start, start + marker.length + nextJobMatch.index)
    : yml.slice(start)
}

describe('GitHub Actions CI & Release Workflow Optimization Contracts', () => {
  it('.github/workflows/ci.yml defines parallel deps-node & deps-cargo jobs feeding frontend & rust with layered caching', () => {
    const ciYml = fs.readFileSync(path.resolve('.github/workflows/ci.yml'), 'utf8')

    const depsNodeBlock = extractJobBlock(ciYml, 'deps-node')
    const frontendBlock = extractJobBlock(ciYml, 'frontend')
    const depsCargoBlock = extractJobBlock(ciYml, 'deps-cargo')
    const rustBlock = extractJobBlock(ciYml, 'rust')

    // deps-node job contracts
    assert.match(
      depsNodeBlock,
      /runs-on:\s*ubuntu-latest/,
      'deps-node job must run on ubuntu-latest'
    )
    assert.doesNotMatch(
      depsNodeBlock,
      /needs:/,
      'deps-node job must run in parallel without needs:'
    )
    assert.match(depsNodeBlock, /uses:\s*actions\/cache@v4/, 'deps-node must use actions/cache@v4')
    assert.match(depsNodeBlock, /path:\s*node_modules/, 'deps-node must cache node_modules')
    assert.match(
      depsNodeBlock,
      /key:\s*node-modules-\$\{\{\s*runner\.os\s*\}\}-node22-\$\{\{\s*hashFiles\('package-lock\.json'\)\s*\}\}/,
      'deps-node must key node_modules cache on runner.os, node22, and package-lock.json'
    )
    assert.doesNotMatch(
      depsNodeBlock,
      /restore-keys:/,
      'deps-node must not use restore-keys for node_modules to prevent stale dependencies'
    )
    assert.match(
      depsNodeBlock,
      /if:\s*steps\.cache-node-modules\.outputs\.cache-hit\s*!=\s*'true'[\s\S]*?run:\s*npm ci/,
      'deps-node must guard npm ci with cache-hit != true'
    )

    // deps-cargo job contracts
    assert.match(
      depsCargoBlock,
      /runs-on:\s*windows-latest/,
      'deps-cargo job must run on windows-latest'
    )
    assert.doesNotMatch(
      depsCargoBlock,
      /needs:/,
      'deps-cargo job must run in parallel without needs:'
    )
    assert.match(
      depsCargoBlock,
      /uses:\s*actions\/cache@v4/,
      'deps-cargo must use actions/cache@v4'
    )
    assert.match(
      depsCargoBlock,
      /~\/\.cargo\/registry\/index[\s\S]*?~\/\.cargo\/registry\/cache[\s\S]*?~\/\.cargo\/git\/db/,
      'deps-cargo must cache ~/.cargo/registry/index, ~/.cargo/registry/cache, and ~/.cargo/git/db'
    )
    assert.match(
      depsCargoBlock,
      /key:\s*cargo-deps-\$\{\{\s*runner\.os\s*\}\}-\$\{\{\s*hashFiles\('Cargo\.lock'\)\s*\}\}/,
      'deps-cargo must key cargo-deps cache on runner.os and Cargo.lock'
    )
    assert.match(
      depsCargoBlock,
      /if:\s*steps\.cache-cargo-deps\.outputs\.cache-hit\s*!=\s*'true'[\s\S]*?run:\s*cargo fetch --locked/,
      'deps-cargo must guard cargo fetch --locked with cache-hit != true'
    )

    // frontend job contracts
    assert.match(
      frontendBlock,
      /runs-on:\s*ubuntu-latest/,
      'frontend job must run on ubuntu-latest'
    )
    assert.match(frontendBlock, /needs:\s*deps-node/, 'frontend job must depend on deps-node')
    assert.match(
      frontendBlock,
      /uses:\s*actions\/cache\/restore@v4[\s\S]*?path:\s*node_modules/,
      'frontend job must restore node_modules via actions/cache/restore@v4'
    )
    assert.match(
      frontendBlock,
      /if:\s*steps\.restore-node-modules\.outputs\.cache-hit\s*!=\s*'true'[\s\S]*?run:\s*npm ci/,
      'frontend job must guard fallback npm ci with restore-node-modules cache-hit != true'
    )
    const restoreNodeModulesIdx = frontendBlock.indexOf('actions/cache/restore@v4')
    const frontendToolsCacheIdx = frontendBlock.indexOf('frontend-tools-')
    assert.ok(
      restoreNodeModulesIdx !== -1 &&
        frontendToolsCacheIdx !== -1 &&
        restoreNodeModulesIdx < frontendToolsCacheIdx,
      'frontend job must restore node_modules before caching frontend tool caches'
    )
    assert.match(
      frontendBlock,
      /\.eslintcache[\s\S]*?node_modules\/\.tmp/,
      'frontend job must cache .eslintcache and node_modules/.tmp'
    )
    assert.match(frontendBlock, /npm run lint:check/, 'frontend job must run npm run lint:check')

    // rust job contracts
    assert.match(rustBlock, /runs-on:\s*windows-latest/, 'rust job must run on windows-latest')
    assert.match(rustBlock, /needs:\s*deps-cargo/, 'rust job must depend on deps-cargo')
    assert.doesNotMatch(rustBlock, /\bnpm ci\b/, 'rust job must not run npm ci')
    assert.match(
      rustBlock,
      /uses:\s*actions\/cache\/restore@v4[\s\S]*?cargo-deps-\$\{\{\s*runner\.os\s*\}\}-\$\{\{\s*hashFiles\('Cargo\.lock'\)\s*\}\}/,
      'rust job must restore cargo-deps via actions/cache/restore@v4'
    )
    assert.match(
      rustBlock,
      /swatinem\/rust-cache@v2[\s\S]*?shared-key:\s*rust-ci/,
      'rust job must configure swatinem/rust-cache@v2 with shared-key: rust-ci'
    )
    assert.match(
      rustBlock,
      /swatinem\/rust-cache@v2[\s\S]*?cache-on-failure:\s*true/,
      'rust job must configure swatinem/rust-cache@v2 with cache-on-failure: true'
    )
    assert.match(
      rustBlock,
      /mozilla-actions\/sccache-action/,
      'rust job must install sccache via mozilla-actions/sccache-action'
    )
    assert.match(rustBlock, /RUSTC_WRAPPER:\s*sccache/, 'rust job must set RUSTC_WRAPPER: sccache')
    assert.match(
      rustBlock,
      /SCCACHE_GHA_ENABLED:\s*['"]?true['"]?/,
      'rust job must enable SCCACHE_GHA_ENABLED'
    )
    assert.match(
      rustBlock,
      /CARGO_INCREMENTAL:\s*['"]?0['"]?/,
      'rust job must disable CARGO_INCREMENTAL for sccache'
    )
    assert.match(
      rustBlock,
      /lld-link\.exe/,
      'rust job must detect and conditionally configure lld-link.exe'
    )
    assert.match(
      rustBlock,
      /CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER/,
      'rust job must set CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER when lld-link is available'
    )
  })

  it('.github/workflows/release.yml caches node_modules and cargo-deps, hardens rust-cache, and configures sccache + conditional lld-link before tauri:build', () => {
    const releaseYml = fs.readFileSync(path.resolve('.github/workflows/release.yml'), 'utf8')

    assert.match(
      releaseYml,
      /id:\s*cache-node-modules[\s\S]*?uses:\s*actions\/cache@v4[\s\S]*?path:\s*node_modules[\s\S]*?key:\s*node-modules-\$\{\{\s*runner\.os\s*\}\}-node22-\$\{\{\s*hashFiles\('package-lock\.json'\)\s*\}\}/,
      'release.yml must cache node_modules keyed on package-lock.json'
    )
    assert.match(
      releaseYml,
      /if:\s*steps\.meta\.outputs\.should_release\s*==\s*'true'\s*&&\s*steps\.cache-node-modules\.outputs\.cache-hit\s*!=\s*'true'[\s\S]*?run:\s*npm ci/,
      'release.yml must skip npm ci when cache-node-modules hits'
    )
    assert.match(
      releaseYml,
      /id:\s*cache-cargo-deps[\s\S]*?uses:\s*actions\/cache@v4[\s\S]*?~\/\.cargo\/registry\/index[\s\S]*?~\/\.cargo\/registry\/cache[\s\S]*?~\/\.cargo\/git\/db[\s\S]*?key:\s*cargo-deps-\$\{\{\s*runner\.os\s*\}\}-\$\{\{\s*hashFiles\('Cargo\.lock'\)\s*\}\}/,
      'release.yml must cache cargo-deps keyed on Cargo.lock'
    )
    assert.match(
      releaseYml,
      /swatinem\/rust-cache@v2[\s\S]*?shared-key:\s*rust-release/,
      'release.yml must configure swatinem/rust-cache@v2 with shared-key: rust-release'
    )
    assert.match(
      releaseYml,
      /swatinem\/rust-cache@v2[\s\S]*?cache-on-failure:\s*true/,
      'release.yml must configure swatinem/rust-cache@v2 with cache-on-failure: true'
    )

    const sccacheActionIdx = releaseYml.indexOf('mozilla-actions/sccache-action')
    const lldIdx = releaseYml.indexOf('lld-link.exe')
    const tauriBuildIdx = releaseYml.indexOf('npm run tauri:build')

    assert.ok(sccacheActionIdx !== -1, 'release.yml must use mozilla-actions/sccache-action')
    assert.ok(lldIdx !== -1, 'release.yml must detect lld-link.exe')
    assert.ok(tauriBuildIdx !== -1, 'release.yml must run npm run tauri:build')
    assert.ok(
      sccacheActionIdx < tauriBuildIdx,
      'release.yml must configure sccache before npm run tauri:build'
    )
    assert.ok(
      lldIdx < tauriBuildIdx,
      'release.yml must configure conditional lld-link before npm run tauri:build'
    )
    assert.match(
      releaseYml,
      /RUSTC_WRAPPER:\s*sccache/,
      'release.yml must set RUSTC_WRAPPER: sccache'
    )
    assert.match(
      releaseYml,
      /SCCACHE_GHA_ENABLED:\s*['"]?true['"]?/,
      'release.yml must enable SCCACHE_GHA_ENABLED'
    )
    assert.match(
      releaseYml,
      /CARGO_INCREMENTAL:\s*['"]?0['"]?/,
      'release.yml must disable CARGO_INCREMENTAL for sccache'
    )
  })
})
