import assert from 'node:assert/strict';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { afterEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..', '..');
const require = createRequire(import.meta.url);
const ts = require(path.join(ROOT, 'ui', 'node_modules', 'typescript', 'lib', 'typescript.js')) as typeof import('typescript');

const origWindowDesc = Object.getOwnPropertyDescriptor(globalThis, 'window');
const origFetchDesc = Object.getOwnPropertyDescriptor(globalThis, 'fetch');

function loadTranspiledHttp(): typeof import('../src/utils/http') {
  const httpSrc = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'utils', 'http.ts'), 'utf8');
  const compiled = ts.transpileModule(httpSrc, {
    fileName: 'http.ts',
    compilerOptions: {
      target: ts.ScriptTarget.ES2022,
      module: ts.ModuleKind.CommonJS,
      esModuleInterop: true,
    },
  }).outputText;
  const mod = { exports: {} as Record<string, unknown> };
  const fn = new Function('exports', 'require', 'module', compiled);
  fn(mod.exports, require, mod);
  return mod.exports as typeof import('../src/utils/http');
}

afterEach(() => {
  if (origWindowDesc) Object.defineProperty(globalThis, 'window', origWindowDesc);
  else delete (globalThis as Record<string, unknown>).window;
  if (origFetchDesc) Object.defineProperty(globalThis, 'fetch', origFetchDesc);
  else delete (globalThis as Record<string, unknown>).fetch;
});

describe('merge hang fix & widget reload contracts', () => {
  it('http.ts aborts hung requests after timeoutMs instead of hanging busy state', async () => {
    Object.defineProperty(globalThis, 'window', {
      value: { location: { search: '' }, setTimeout, clearTimeout },
      configurable: true,
      writable: true,
    });
    Object.defineProperty(globalThis, 'fetch', {
      value: (_url: string, init?: RequestInit) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => {
            const err = new Error('Aborted');
            err.name = 'AbortError';
            reject(err);
          });
        }),
      configurable: true,
      writable: true,
    });

    const { request } = loadTranspiledHttp();
    await assert.rejects(
      () => request('./api/prs?repo=test', { timeoutMs: 40 } as RequestInit & { timeoutMs?: number }),
      /timed out/i,
    );
  });

  it('HeaderBar reload button stays clickable even while busy and uses Reload widget label', () => {
    const header = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'components', 'HeaderBar.tsx'), 'utf8');
    const reloadIdx = header.indexOf('onClick={onRefresh}');
    assert.ok(reloadIdx > 0, 'onRefresh button missing');
    const snippet = header.slice(Math.max(0, reloadIdx - 120), reloadIdx + 160);
    assert.doesNotMatch(snippet, /disabled=\{busy\}/);
    assert.match(snippet, /Reload widget/);
    assert.doesNotMatch(header, /[А-Яа-яЁё]/);
  });

  it('App.tsx reloads widget on onRefresh while preserving selectedRepo across reload', () => {
    const app = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'App.tsx'), 'utf8');
    assert.match(app, /RELOAD_REPO_STORAGE_KEY/);
    assert.match(app, /window\.location\.reload\(\)/);
    assert.match(app, /reloadSavedRepo/);
  });

  it('useRepoData.ts updates status without awaiting slow PR/graph network calls', () => {
    const hook = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useRepoData.ts'), 'utf8');
    const loadIdx = hook.indexOf('void loadSecondaryData(');
    assert.ok(loadIdx > 0, 'loadSecondaryData should be launched non-blocking after setStatus');
    assert.match(hook, /api\.getPrs\([^\n]*\)\.catch\(\(\) => null\)/);
    assert.match(hook, /api\.getGraph\([^\n]*\)\.catch\(\(\) => null\)/);
  });
});
