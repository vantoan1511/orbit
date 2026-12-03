import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { parse } from 'yaml'

export interface WorkflowStep {
  id?: string
  name?: string
  uses?: string
  if?: string
  run?: string
  shell?: string
  with?: Record<string, unknown>
}

export interface WorkflowJob {
  name?: string
  'runs-on'?: string
  needs?: string | string[]
  if?: string
  outputs?: Record<string, string>
  steps?: WorkflowStep[]
}

export interface GitHubWorkflow {
  on?: {
    pull_request?: { branches?: string[] }
    push?: { branches?: string[] }
    workflow_dispatch?: unknown
  }
  concurrency?: {
    group?: string
    'cancel-in-progress'?: boolean | string
  }
  permissions?: Record<string, string>
  jobs?: Record<string, WorkflowJob>
}

export interface CompositeAction {
  runs?: {
    using?: string
    steps?: WorkflowStep[]
  }
}

export function readYaml<T>(relativePath: string): T {
  const fullPath = path.resolve(relativePath)
  assert.ok(fs.existsSync(fullPath), `${relativePath} must exist`)
  return parse(fs.readFileSync(fullPath, 'utf8')) as T
}
