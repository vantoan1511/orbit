import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { spawnSync } from 'node:child_process'
import {
  readYaml,
  type CompositeAction,
  type GitHubWorkflow,
  type WorkflowJob
} from './workflowTestHelpers.ts'

function jobRunCommands(job: WorkflowJob | undefined): string[] {
  return (job?.steps ?? []).map((step) => step.run ?? '').filter(Boolean)
}

describe('Shift-Left PR CI Workflow & verify_shift_left Contracts', () => {
  it('verify_shift_left.py auto-detects GITHUB_ACTIONS=true to bypass branch safety and scan all repo files', () => {
    const pythonCmd = process.platform === 'win32' ? 'python' : 'python3'
    const res = spawnSync(pythonCmd, ['.agents/scripts/verify_shift_left.py'], {
      encoding: 'utf8',
      env: {
        ...process.env,
        GITHUB_ACTIONS: 'true'
      }
    })

    assert.equal(res.status, 0, `verify_shift_left.py failed with: ${res.stderr || res.stdout}`)
    assert.match(
      res.stdout,
      /CI environment detected/i,
      'verify_shift_left.py should log CI environment detection'
    )

    const inspectMatch = res.stdout.match(/Files to inspect:\s*(\d+)/i)
    assert.ok(inspectMatch, 'verify_shift_left.py must report count of files to inspect')
    const count = parseInt(inspectMatch[1], 10)
    assert.ok(count > 50, `Expected more than 50 files inspected in CI mode, but found: ${count}`)
  })

  it('ci.yml triggers on pull_request, push to main, and workflow_dispatch, protecting main from concurrency cancellation', () => {
    const ci = readYaml<GitHubWorkflow>('.github/workflows/ci.yml')

    assert.deepEqual(ci.on?.pull_request?.branches, ['main', 'release/**', 'hotfix/**', 'feat/**'])
    assert.deepEqual(ci.on?.push?.branches, ['main'])
    assert.ok(
      ci.on && 'workflow_dispatch' in ci.on,
      'ci.yml must support manual workflow_dispatch runs'
    )

    assert.equal(
      ci.concurrency?.['cancel-in-progress'],
      "${{ github.ref != 'refs/heads/main' }}",
      'ci.yml must protect refs/heads/main from concurrency cancellation'
    )
    assert.match(
      String(ci.concurrency?.group ?? ''),
      /github\.event\.pull_request\.number/,
      'ci.yml concurrency.group must scope to github.event.pull_request.number'
    )
    assert.equal(ci.permissions?.contents, 'read')
    assert.equal(ci.permissions?.['pull-requests'], 'read')
  })

  it('pr-labeler.yml suppresses stale runs with concurrency cancel-in-progress: true', () => {
    const labeler = readYaml<GitHubWorkflow>('.github/workflows/pr-labeler.yml')

    assert.equal(
      labeler.concurrency?.['cancel-in-progress'],
      true,
      'pr-labeler.yml must enable concurrency.cancel-in-progress: true'
    )
    assert.match(
      String(labeler.concurrency?.group ?? ''),
      /github\.event\.pull_request\.number/,
      'pr-labeler.yml concurrency.group must include github.event.pull_request.number'
    )
  })

  it('ci.yml executes all seven required Shift-Left verification gates across parallel jobs', () => {
    const ci = readYaml<GitHubWorkflow>('.github/workflows/ci.yml')
    const jobs = ci.jobs ?? {}

    const expectedGates: Array<[string, string]> = [
      ['shift-left', 'python3 .agents/scripts/verify_shift_left.py'],
      ['frontend-typecheck', 'npm run type-check'],
      ['frontend-lint', 'npm run lint:check'],
      ['frontend-test', 'npm test'],
      ['gpui-sidecar', 'npm run gpui:build:dev'],
      ['rust-clippy', 'cargo clippy --workspace --all-targets -- -D warnings'],
      ['rust-test', 'cargo test --workspace']
    ]

    for (const [jobName, command] of expectedGates) {
      const commands = jobRunCommands(jobs[jobName])
      assert.ok(
        commands.some((cmd) => cmd.includes(command)),
        `ci.yml job "${jobName}" must execute "${command}"`
      )
    }
  })

  it('composite actions configure Node 22 + npm cache, stable Rust toolchain, and root workspace rust-cache@v2', () => {
    const nodeAction = readYaml<CompositeAction>('.github/actions/setup-node-deps/action.yml')
    const rustAction = readYaml<CompositeAction>('.github/actions/setup-rust-env/action.yml')

    assert.equal(nodeAction.runs?.using, 'composite')
    const nodeSteps = nodeAction.runs?.steps ?? []
    const setupNodeStep = nodeSteps.find((step) => step.uses === 'actions/setup-node@v4')
    assert.ok(setupNodeStep, 'setup-node-deps must use actions/setup-node@v4')
    assert.equal(String(setupNodeStep.with?.['node-version']), '22')
    assert.equal(setupNodeStep.with?.cache, 'npm')
    assert.ok(
      nodeSteps.some((step) => /\bnpm\s+ci\b/.test(step.run ?? '')),
      'setup-node-deps must run npm ci on cache miss'
    )

    assert.equal(rustAction.runs?.using, 'composite')
    const rustSteps = rustAction.runs?.steps ?? []
    assert.ok(
      rustSteps.some((step) => step.uses === 'dtolnay/rust-toolchain@stable'),
      'setup-rust-env must install dtolnay/rust-toolchain@stable'
    )
    const rustCacheStep = rustSteps.find((step) => step.uses === 'swatinem/rust-cache@v2')
    assert.ok(rustCacheStep, 'setup-rust-env must use swatinem/rust-cache@v2')
    const workspaces = String(rustCacheStep.with?.workspaces ?? '')
    assert.match(workspaces, /\.\s*->\s*target/)
    assert.ok(
      !workspaces.includes('src-tauri -> target'),
      'setup-rust-env rust-cache must not include legacy duplicate src-tauri -> target workspace'
    )
  })

  it('root Cargo.toml defines all three workspace crates and workspace clippy lints enforced by --workspace', () => {
    const cargoPath = path.resolve('Cargo.toml')
    assert.ok(fs.existsSync(cargoPath), 'root Cargo.toml must exist')

    const content = fs.readFileSync(cargoPath, 'utf8')
    assert.match(content, /"crates\/orbit-core"/)
    assert.match(content, /"src-tauri"/)
    assert.match(content, /"src-gpui"/)
    assert.match(content, /\[workspace\.lints\.clippy\][\s\S]*?unwrap_used\s*=\s*"deny"/)
    assert.match(content, /\[workspace\.lints\.clippy\][\s\S]*?expect_used\s*=\s*"deny"/)
  })

  it('GEMINI.md and README.md document feat/** integration branches and releasable main workflow', () => {
    const geminiContent = fs.readFileSync(path.resolve('GEMINI.md'), 'utf8')
    const readmeContent = fs.readFileSync(path.resolve('README.md'), 'utf8')

    assert.match(geminiContent, /feat\/<initiative>|feat\/\*\*/)
    assert.match(geminiContent, /main.*releasable|releasable.*main/i)

    assert.match(readmeContent, /feat\/<initiative>/)
    assert.match(readmeContent, /main.*releasable|releasable.*main/i)
  })
})
