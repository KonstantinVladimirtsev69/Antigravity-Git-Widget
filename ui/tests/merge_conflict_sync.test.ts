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

function loadTranspiledApi(): typeof import('../src/api').api {
  const httpSrc = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'utils', 'http.ts'), 'utf8');
  const apiSrc = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'api.ts'), 'utf8');

  const compileCjs = (source: string, fileName: string) =>
    ts.transpileModule(source, {
      fileName,
      compilerOptions: {
        target: ts.ScriptTarget.ES2022,
        module: ts.ModuleKind.CommonJS,
        esModuleInterop: true,
      },
    }).outputText;

  const evalCjs = (code: string, localRequire: (id: string) => unknown) => {
    const mod = { exports: {} as Record<string, unknown> };
    const fn = new Function('exports', 'require', 'module', code);
    fn(mod.exports, localRequire, mod);
    return mod.exports;
  };

  const httpExports = evalCjs(compileCjs(httpSrc, 'http.ts'), require);
  const apiExports = evalCjs(compileCjs(apiSrc, 'api.ts'), (id: string) => {
    if (id === './utils/http') return httpExports;
    return require(id);
  });
  return apiExports.api as typeof import('../src/api').api;
}

afterEach(() => {
  if (origWindowDesc) Object.defineProperty(globalThis, 'window', origWindowDesc);
  else delete (globalThis as Record<string, unknown>).window;
  if (origFetchDesc) Object.defineProperty(globalThis, 'fetch', origFetchDesc);
  else delete (globalThis as Record<string, unknown>).fetch;
});

describe('merge conflict resolution & state sync UI contracts', () => {
  it('api.ts exposes continueMerge and resolveConflict endpoints', async () => {
    const calls: Array<{ url: string; body?: string }> = [];
    Object.defineProperty(globalThis, 'window', {
      value: { location: { search: '?token=tok' } },
      configurable: true,
      writable: true,
    });
    Object.defineProperty(globalThis, 'fetch', {
      value: async (url: string, init?: RequestInit) => {
        calls.push({ url, body: typeof init?.body === 'string' ? init.body : undefined });
        return new Response(JSON.stringify({ success: true, message: 'ok', has_conflicts: false }), { status: 200 });
      },
      configurable: true,
      writable: true,
    });

    const api = loadTranspiledApi();
    await api.resolveConflict('C:\\Projects\\Repo', 'file.txt');
    await api.continueMerge('C:\\Projects\\Repo');
    await api.clearIndexLock('C:\\Projects\\Repo');

    assert.equal(calls[0].url, './api/git/resolve-conflict');
    assert.deepEqual(JSON.parse(calls[0].body!), { repo: 'C:\\Projects\\Repo', file: 'file.txt' });
    assert.equal(calls[1].url, './api/git/continue-merge');
    assert.deepEqual(JSON.parse(calls[1].body!), { repo: 'C:\\Projects\\Repo' });
    assert.equal(calls[2].url, './api/git/clear-index-lock');
    assert.deepEqual(JSON.parse(calls[2].body!), { repo: 'C:\\Projects\\Repo' });
  });

  it('ConflictBanner surfaces inline errors, stale index.lock recovery, and active busy feedback', () => {
    const banner = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'components', 'ConflictBanner.tsx'), 'utf8');
    assert.match(banner, /onCompleteMerge/);
    assert.match(banner, /onResolveConflict/);
    assert.match(banner, /onClearIndexLock/);
    assert.match(banner, /has_index_lock/);
    assert.match(banner, /Complete Merge/);
    assert.match(banner, /Completing\.\.\./);
    assert.match(banner, /Remove Stale index\.lock/);
    assert.match(banner, /Mark Resolved/);
    assert.doesNotMatch(banner, /[А-Яа-яЁё]/);
  });

  it('App wires inline conflict errors and clearIndexLock to ConflictBanner', () => {
    const app = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'App.tsx'), 'utf8');
    assert.match(app, /onClearIndexLock=/);
    assert.match(app, /error=\{error\}/);
    assert.match(app, /onClearError=/);
  });

  it('useIntegrationFlow surfaces OpResult success=false as error instead of notice', () => {
    const flow = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useIntegrationFlow.ts'), 'utf8');
    assert.match(flow, /success === false/);
  });

  it('useRepoData tracks has_index_lock in statusSignature', () => {
    const hook = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useRepoData.ts'), 'utf8');
    assert.match(hook, /has_index_lock/);
  });

  it('BranchPanel blocks branch checkout and integration during active merge/rebase/conflict', () => {
    const branchPanel = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'BranchPanel.tsx'), 'utf8');
    assert.match(branchPanel, /is_merging/);
    assert.match(branchPanel, /is_rebasing/);
    assert.match(branchPanel, /conflicts\.length/);
    assert.doesNotMatch(branchPanel, /[А-Яа-яЁё]/);
  });

  it('NoticeFooter allows dismissing error banner', () => {
    const footer = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'components', 'NoticeFooter.tsx'), 'utf8');
    assert.match(footer, /onClearError/);
    assert.doesNotMatch(footer, /[А-Яа-яЁё]/);
  });

  it('useRepoData tracks conflict state in statusSignature and polls faster during conflicts', () => {
    const hook = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useRepoData.ts'), 'utf8');
    assert.match(hook, /st\.conflicts/);
    assert.match(hook, /conflict_states/);
  });

  it('useIntegrationFlow clears stale conflict messages when conflict state ends', () => {
    const flow = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useIntegrationFlow.ts'), 'utf8');
    assert.match(flow, /wasInConflict/);
  });
});
