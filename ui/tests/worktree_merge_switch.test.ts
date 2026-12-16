import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..', '..');

describe('worktree auto-switch after merge contracts', () => {
  it('useIntegrationFlow switches active worktree to target_repo_path on clean cross-worktree merge', () => {
    const flow = fs.readFileSync(path.join(ROOT, 'ui', 'src', 'hooks', 'useIntegrationFlow.ts'), 'utf8');
    const execStart = flow.indexOf('const executeIntegrate =');
    const execEnd = flow.indexOf('const proceedIntegration =', execStart);
    assert.ok(execStart > 0 && execEnd > execStart, 'executeIntegrate block missing');
    const body = flow.slice(execStart, execEnd);

    // Extract the clean-integration `else` branch (not conflict branch).
    const conflictIdx = body.indexOf('res.op_result?.has_conflicts');
    assert.ok(conflictIdx > 0, 'conflict branch missing');
    const cleanBranch = body.slice(conflictIdx);
    const elseIdx = cleanBranch.indexOf('} else {');
    assert.ok(elseIdx > 0, 'clean integration else branch missing');
    const elseBody = cleanBranch.slice(elseIdx);

    assert.match(
      body,
      /res\.target_repo_path/,
      'executeIntegrate must inspect res.target_repo_path',
    );
    assert.match(
      body,
      /normalizeWinPath\(/,
      'Clean cross-worktree switch should compare normalized Windows paths against selectedRepo',
    );
    assert.match(
      elseBody,
      /if\s*\([\s\S]*onSelectRepo\)[\s\S]*onSelectRepo\(/,
      'Clean cross-worktree integration must auto-switch via onSelectRepo',
    );
  });
});
