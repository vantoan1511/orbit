import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import viteConfig from '../../../vite.config.ts'
import { readYaml, type CompositeAction, type GitHubWorkflow } from './workflowTestHelpers.ts'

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

function normalizeNeeds(needs: string | string[] | undefined): string[] {
  if (!needs) return []
  return Array.isArray(needs) ? needs : [needs]
}

describe('GitHub Actions CI & Release Workflow Optimization Contracts', () => {
  it('.github/workflows/ci.yml defines path-aware parallel frontend & rust jobs with dependency warming and sidecar artifact handoff', () => {
    const ci = readYaml<GitHubWorkflow>('.github/workflows/ci.yml')
    const jobs = ci.jobs ?? {}

    // shift-left job: immediate, no needs, ubuntu-latest
    const shiftLeft = jobs['shift-left']
    assert.ok(shiftLeft, 'ci.yml must define a shift-left job')
    assert.equal(shiftLeft['runs-on'], 'ubuntu-latest')
    assert.deepEqual(normalizeNeeds(shiftLeft.needs), [])

    // changes job: dorny/paths-filter@v3 with frontend and rust outputs
    const changes = jobs.changes
    assert.ok(changes, 'ci.yml must define a changes job')
    assert.equal(changes['runs-on'], 'ubuntu-latest')
    assert.deepEqual(normalizeNeeds(changes.needs), [])
    assert.ok(changes.outputs?.frontend, 'changes job must expose frontend output')
    assert.ok(changes.outputs?.rust, 'changes job must expose rust output')
    const filterStep = (changes.steps ?? []).find((s) => s.uses === 'dorny/paths-filter@v3')
    assert.ok(filterStep, 'changes job must use dorny/paths-filter@v3')
    assert.match(String(filterStep.if ?? ''), /github\.event_name\s*==\s*'pull_request'/)

    // deps-node job: needs changes, gated on workflow_dispatch || frontend == 'true', warms node_modules via composite action
    const depsNode = jobs['deps-node']
    assert.ok(depsNode, 'ci.yml must define a deps-node job')
    assert.equal(depsNode['runs-on'], 'ubuntu-latest')
    assert.deepEqual(normalizeNeeds(depsNode.needs), ['changes'])
    assert.match(
      String(depsNode.if ?? ''),
      /github\.event_name\s*==\s*'workflow_dispatch'\s*\|\|\s*needs\.changes\.outputs\.frontend\s*==\s*'true'/
    )
    const warmNodeStep = (depsNode.steps ?? []).find(
      (s) => s.uses === './.github/actions/setup-node-deps'
    )
    assert.ok(warmNodeStep, 'deps-node must use ./.github/actions/setup-node-deps')
    assert.equal(warmNodeStep.with?.mode, 'warm')

    // parallel frontend jobs: frontend-typecheck, frontend-lint, frontend-test
    for (const jobName of ['frontend-typecheck', 'frontend-lint', 'frontend-test'] as const) {
      const job = jobs[jobName]
      assert.ok(job, `ci.yml must define a ${jobName} job`)
      assert.equal(job['runs-on'], 'ubuntu-latest')
      assert.deepEqual(normalizeNeeds(job.needs), ['deps-node'])
      const steps = job.steps ?? []
      const restoreIdx = steps.findIndex((s) => s.uses === './.github/actions/setup-node-deps')
      assert.ok(restoreIdx !== -1, `${jobName} must use ./.github/actions/setup-node-deps`)

      if (jobName === 'frontend-typecheck') {
        const tmpCacheIdx = steps.findIndex(
          (s) =>
            s.uses === 'actions/cache@v4' &&
            String(s.with?.path ?? '').includes('node_modules/.tmp')
        )
        assert.ok(
          tmpCacheIdx > restoreIdx,
          'frontend-typecheck must cache node_modules/.tmp after setup-node-deps restore'
        )
      }
      if (jobName === 'frontend-lint') {
        const eslintCacheIdx = steps.findIndex(
          (s) =>
            s.uses === 'actions/cache@v4' && String(s.with?.path ?? '').includes('.eslintcache')
        )
        assert.ok(
          eslintCacheIdx > restoreIdx,
          'frontend-lint must cache .eslintcache after setup-node-deps restore'
        )
      }
    }

    // deps-cargo job: needs changes, gated on workflow_dispatch || rust == 'true', caches cargo registry/git + guarded cargo fetch
    const depsCargo = jobs['deps-cargo']
    assert.ok(depsCargo, 'ci.yml must define a deps-cargo job')
    assert.equal(depsCargo['runs-on'], 'windows-latest')
    assert.deepEqual(normalizeNeeds(depsCargo.needs), ['changes'])
    assert.match(
      String(depsCargo.if ?? ''),
      /github\.event_name\s*==\s*'workflow_dispatch'\s*\|\|\s*needs\.changes\.outputs\.rust\s*==\s*'true'/
    )
    const cargoSteps = depsCargo.steps ?? []
    const cargoCacheStep = cargoSteps.find((s) => s.uses === 'actions/cache@v4')
    assert.ok(cargoCacheStep, 'deps-cargo must use actions/cache@v4')
    const cargoCachePath = String(cargoCacheStep.with?.path ?? '')
    assert.ok(cargoCachePath.includes('~/.cargo/registry/index'))
    assert.ok(cargoCachePath.includes('~/.cargo/registry/cache'))
    assert.ok(cargoCachePath.includes('~/.cargo/git/db'))
    assert.match(
      String(cargoCacheStep.with?.key ?? ''),
      /cargo-deps-\$\{\{\s*runner\.os\s*\}\}-\$\{\{\s*hashFiles\('Cargo\.lock'\)\s*\}\}/
    )
    const fetchStep = cargoSteps.find((s) => (s.run ?? '').includes('cargo fetch --locked'))
    assert.ok(fetchStep, 'deps-cargo must run cargo fetch --locked')
    assert.match(String(fetchStep.if ?? ''), /cache-hit\s*!=\s*'true'/)

    // gpui-sidecar job: needs deps-cargo, setup-rust-env (setup-node: 'true', shared-key: rust-gpui-sidecar), builds & uploads artifact
    const gpuiSidecar = jobs['gpui-sidecar']
    assert.ok(gpuiSidecar, 'ci.yml must define a gpui-sidecar job')
    assert.equal(gpuiSidecar['runs-on'], 'windows-latest')
    assert.deepEqual(normalizeNeeds(gpuiSidecar.needs), ['deps-cargo'])
    const sidecarSteps = gpuiSidecar.steps ?? []
    const sidecarSetup = sidecarSteps.find((s) => s.uses === './.github/actions/setup-rust-env')
    assert.ok(sidecarSetup, 'gpui-sidecar must use ./.github/actions/setup-rust-env')
    assert.equal(String(sidecarSetup.with?.['setup-node']), 'true')
    assert.equal(sidecarSetup.with?.['shared-key'], 'rust-gpui-sidecar')
    const uploadStep = sidecarSteps.find((s) => s.uses === 'actions/upload-artifact@v4')
    assert.ok(uploadStep, 'gpui-sidecar must upload artifact via actions/upload-artifact@v4')
    assert.equal(uploadStep.with?.name, 'gpui-sidecar-debug')
    assert.equal(uploadStep.with?.path, 'src-tauri/binaries/orbit-gpui-*.exe')
    assert.equal(uploadStep.with?.['if-no-files-found'], 'error')

    // parallel rust-clippy & rust-test jobs: need gpui-sidecar, download artifact, distinct shared-keys, zero npm ci
    const rustJobs: Array<[string, string, string | undefined]> = [
      ['rust-clippy', 'rust-clippy', 'clippy'],
      ['rust-test', 'rust-test', undefined]
    ]
    for (const [jobName, sharedKey, components] of rustJobs) {
      const job = jobs[jobName]
      assert.ok(job, `ci.yml must define a ${jobName} job`)
      assert.equal(job['runs-on'], 'windows-latest')
      assert.deepEqual(normalizeNeeds(job.needs), ['gpui-sidecar'])
      const steps = job.steps ?? []
      assert.ok(
        !steps.some((s) => /\bnpm\s+ci\b/.test(s.run ?? '')),
        `${jobName} must not run npm ci`
      )
      const setupStep = steps.find((s) => s.uses === './.github/actions/setup-rust-env')
      assert.ok(setupStep, `${jobName} must use ./.github/actions/setup-rust-env`)
      assert.equal(setupStep.with?.['shared-key'], sharedKey)
      if (components) {
        assert.equal(setupStep.with?.components, components)
      }
      const downloadStep = steps.find((s) => s.uses === 'actions/download-artifact@v4')
      assert.ok(
        downloadStep,
        `${jobName} must download sidecar artifact via actions/download-artifact@v4`
      )
      assert.equal(downloadStep.with?.name, 'gpui-sidecar-debug')
      assert.equal(downloadStep.with?.path, 'src-tauri/binaries')
    }
  })

  it('.github/actions/setup-node-deps/action.yml caches exact node_modules without restore-keys in warm mode and restores with guarded fallback npm ci', () => {
    const action = readYaml<CompositeAction>('.github/actions/setup-node-deps/action.yml')
    const steps = action.runs?.steps ?? []

    for (const step of steps) {
      if (step.run) {
        assert.ok(step.shell?.trim(), `setup-node-deps run step "${step.name}" must specify shell`)
      }
    }

    const warmCache = steps.find((s) => s.uses === 'actions/cache@v4')
    assert.ok(warmCache, 'setup-node-deps must define warm actions/cache@v4 step')
    assert.equal(warmCache.with?.path, 'node_modules')
    assert.match(
      String(warmCache.with?.key ?? ''),
      /node-modules-\$\{\{\s*runner\.os\s*\}\}-node22-\$\{\{\s*hashFiles\('package-lock\.json'\)\s*\}\}/
    )
    assert.equal(
      warmCache.with?.['restore-keys'],
      undefined,
      'setup-node-deps warm cache must not use restore-keys'
    )

    const restoreCache = steps.find((s) => s.uses === 'actions/cache/restore@v4')
    assert.ok(restoreCache, 'setup-node-deps must define restore actions/cache/restore@v4 step')
    assert.equal(restoreCache.with?.path, 'node_modules')

    const npmCiSteps = steps.filter((s) => /\bnpm\s+ci\b/.test(s.run ?? ''))
    assert.ok(
      npmCiSteps.length >= 2,
      'setup-node-deps must guard npm ci in both warm and restore modes'
    )
    for (const step of npmCiSteps) {
      assert.match(String(step.if ?? ''), /cache-hit\s*!=\s*'true'/)
    }
  })

  it('.github/actions/setup-rust-env/action.yml configures cargo-deps restore, sccache, rust-cache@v2, and conditional lld-link.exe', () => {
    const action = readYaml<CompositeAction>('.github/actions/setup-rust-env/action.yml')
    const steps = action.runs?.steps ?? []

    for (const step of steps) {
      if (step.run) {
        assert.ok(step.shell?.trim(), `setup-rust-env run step "${step.name}" must specify shell`)
      }
    }

    const cargoRestore = steps.find((s) => s.uses === 'actions/cache/restore@v4')
    assert.ok(cargoRestore, 'setup-rust-env must restore cargo-deps via actions/cache/restore@v4')
    assert.match(
      String(cargoRestore.with?.key ?? ''),
      /cargo-deps-\$\{\{\s*runner\.os\s*\}\}-\$\{\{\s*hashFiles\('Cargo\.lock'\)\s*\}\}/
    )

    assert.ok(
      steps.some((s) => String(s.uses ?? '').startsWith('mozilla-actions/sccache-action')),
      'setup-rust-env must configure mozilla-actions/sccache-action'
    )

    const envAndLinkerScript = steps.map((s) => s.run ?? '').join('\n')
    assert.match(envAndLinkerScript, /RUSTC_WRAPPER=sccache/)
    assert.match(envAndLinkerScript, /SCCACHE_GHA_ENABLED=true/)
    assert.match(envAndLinkerScript, /CARGO_INCREMENTAL=0/)
    assert.match(envAndLinkerScript, /lld-link\.exe/)
    assert.match(envAndLinkerScript, /CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER/)

    const rustCache = steps.find((s) => s.uses === 'swatinem/rust-cache@v2')
    assert.ok(rustCache, 'setup-rust-env must use swatinem/rust-cache@v2')
    assert.equal(rustCache.with?.['cache-on-failure'], true)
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
