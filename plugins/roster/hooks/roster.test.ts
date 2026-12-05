import { expect, test } from 'claude-code/testing';
import { ROSTER_VERSION } from './roster.mjs';

const STEPS = 'Do these:\n1. add a\n2. add b\n3. add c';
const COMMIT = 'Commit src/a.ts and docs/b.md with message "x".';

function stubs(on, seen) {
  on('tool.call', async ($, e, next) => {
    seen.push(e);
    return { result: 'ok', text: 'ok' };
  });
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
}

function spawn($, subagentType, prompt) {
  return $.agent.spawn({ tool_use_id: 't', prompt, description: 'd', subagentType, background: false, fork: false, parentModel: 'm' });
}

test('recall gets default max_tokens', async ($, on) => {
  const seen = [];
  on('tool.call', async ($, e, next) => { seen.push(e); return { result: 'ok', text: 'ok' }; });
  await $.tool.call({ tool: 'mcp__hindsight__recall', query: 'q' });
  await $.tool.call({ tool: 'mcp__hindsight__recall', query: 'q', max_tokens: null });
  await $.tool.call({ tool: 'mcp__hindsight__recall', query: 'q', max_tokens: 200 });
  expect(seen.map((e) => e.max_tokens)).toEqual([1500, 1500, 200]);
});

test('team recall gets default max_tokens, explicit kept', async ($, on) => {
  const seen = [];
  on('tool.call', async ($, e, next) => { seen.push(e); return { result: 'ok', text: 'ok' }; });
  await $.tool.call({ tool: 'mcp__hindsight-team__recall', query: 'q' });
  await $.tool.call({ tool: 'mcp__hindsight-team__recall', query: 'q', max_tokens: 200 });
  expect(seen.map((e) => e.max_tokens)).toEqual([1500, 200]);
});

test('SessionMode footer gets the roster version as a mode label, no status', async ($, on) => {
  const statuses = [];
  on('session.start', async ($, e, next) => ({ cwd: e.cwd }));
  on('ui.status', async ($, e, next) => { statuses.push(e.text); return {}; });
  let seenModes;
  on('ui.render', async ($, e, next) => {
    seenModes = e.props.modes;
    return $.ui.resolve(e).Text({ children: 'x' });
  });
  await $.session.start({ cwd: 'c', surface: null, isInteractive: false });
  expect(statuses.length).toBe(0);
  await $.ui.render({ component: 'SessionMode', surface: 'terminal', requestId: 'r', props: { modes: ['focus'] } });
  expect(seenModes).toEqual(['focus', 'roster v' + ROSTER_VERSION]);
});

test('coder numbered steps denied, escape allowed, few steps allowed', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const denied = await spawn($, 'coder', STEPS);
  expect(denied.deny).toContain('This cannot be split.');
  expect((await spawn($, 'coder', STEPS + '\nThis CANNOT be split. one migration.')).deny).toBeUndefined();
  expect((await spawn($, 'coder', '1. a\n2) b')).deny).toBeUndefined();
  expect((await spawn($, 'explore', STEPS)).deny).toBeUndefined();
});

test('scribe commit without review denied, escape allowed', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  expect((await spawn($, 'scribe', COMMIT)).deny).toBeUndefined();
  await spawn($, 'coder', 'one step');
  expect((await spawn($, 'scribe', COMMIT)).deny).toContain('reviewer');
  expect((await spawn($, 'scribe', 'Show git status')).deny).toBeUndefined();
  expect((await spawn($, 'scribe', COMMIT + ' Review skipped: docs only')).deny).toBeUndefined();
});

test('reviewer resets the gate', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  await spawn($, 'coder', 'one');
  await spawn($, 'reviewer', 'review');
  expect((await spawn($, 'scribe', COMMIT)).deny).toBeUndefined();
  await spawn($, 'coder', 'two');
  expect((await spawn($, 'scribe', COMMIT)).deny).toContain('reviewer');
});

test('scribe staging must name files', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  for (const p of ['Commit with git add -A', 'commit: git add . then commit src/a.ts', 'Stage all and commit src/a.ts', 'Please STAGE EVERYTHING and commit', 'commit the change']) {
    expect((await spawn($, 'scribe', p)).deny).toContain('exact file paths');
  }
  expect((await spawn($, 'scribe', 'commit README.md Review skipped: t')).deny).toBeUndefined();
  expect((await spawn($, 'scribe', 'commit src\\a.ts Review skipped: t')).deny).toBeUndefined();
});

test('push and PR briefs are not commit briefs', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  await spawn($, 'coder', 'one step');
  for (const p of ['push the commit', 'open a PR for these commits', 'git log since last commit', 'push to origin and open a pull request']) {
    expect((await spawn($, 'scribe', p)).deny).toBeUndefined();
  }
});

test('scribe commit resets the gate until the next coder', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  await spawn($, 'coder', 'one');
  expect((await spawn($, 'scribe', COMMIT + ' Review skipped: docs only')).deny).toBeUndefined();
  expect((await spawn($, 'scribe', COMMIT)).deny).toBeUndefined();
  await spawn($, 'coder', 'two');
  expect((await spawn($, 'scribe', COMMIT)).deny).toContain('reviewer');
});

test('negated staging phrases pass', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  for (const p of ['commit src/a.ts, never use git add -A', 'commit src/a.ts. Do not stage all files', "commit src/a.ts, don't git add ."]) {
    expect((await spawn($, 'scribe', p)).deny).toBeUndefined();
  }
  expect((await spawn($, 'scribe', 'commit src/a.ts; not x\nstage all')).deny).toContain('exact file paths');
});

test('path detection is strict', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  for (const p of ['commit the change, e.g. the docs', 'commit it (i.e. all)', 'commit for v5.16', 'commit 1.5 changes', 'commit and/or push', 'commit commit/push']) {
    expect((await spawn($, 'scribe', p)).deny).toContain('exact file paths');
  }
  for (const p of ['commit docs/HISTORY.md', 'commit install.ps1', 'commit plugins/roster/', 'commit .gitignore']) {
    expect((await spawn($, 'scribe', p)).deny).toBeUndefined();
  }
});

test('numbered return lists do not count as coder steps', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const brief = ['Goal: fix x.', 'Return:', '1. result', '2. changed files', '3. verified', 'Notes: none'].join('\n');
  expect((await spawn($, 'coder', brief)).deny).toBeUndefined();
  const ctx = ['**Context**:', '1. a', '2. b', '3. c', 'Steps:', '1. x', '2. y'].join('\n');
  expect((await spawn($, 'coder', ctx)).deny).toBeUndefined();
  const tasks = ['Context:', '1. a', 'Tasks:', '1. add x', '2. add y', '3. add z'].join('\n');
  expect((await spawn($, 'coder', tasks)).deny).toContain('This cannot be split.');
});

test('numbered spec lists (non-verb items) are not coder steps', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const brief = [
    'Resolution order:',
    '1. Explicit `chat_id` on the request wins (unchanged).',
    '2. No `chat_id`: continue the item\'s session.',
    '3. Else: the most recent session.',
    '4. Else `None` → a new session is minted.',
  ].join('\n');
  expect((await spawn($, 'coder', brief)).deny).toBeUndefined();
});

test('numbered build steps with filler words are denied', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const brief = ['Do:', '1. Replace the bullet at foo.md', '2. Also check line ~571', '3. **Add** a dated changelog note'].join('\n');
  expect((await spawn($, 'coder', brief)).deny).toContain('This cannot be split.');
});

const TESTS_LIST = 'Implement x in a.ts.\nTests (follow the patterns), one per step at least:\n- t1\n- t2\n- t3\n\nNotes: none';

test('headings about existing tests do not deny', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  for (const h of ['Tests to keep passing:', 'Tests that must stay green:', 'Test files to read:']) {
    expect((await spawn($, 'coder', `Implement x.\n${h}\n- a_test\n- b_test\n- c_test`)).deny).toBeUndefined();
  }
  expect((await spawn($, 'coder', 'Implement x.\nTests to add:\n- a\n- b\n- c')).deny).toContain('separate coder launches');
});

test('tests list inside a Return section does not deny', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  expect((await spawn($, 'coder', 'Implement x.\nReturn:\n  Tests:\n  - a\n  - b\n  - c')).deny).toBeUndefined();
  expect((await spawn($, 'coder', 'Return:\n- r\n## Tests\n- a\n- b\n- c')).deny).toContain('separate coder launches');
});

test('top-level Tests after Context is denied', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const a = 'Goal: x.\n\nContext: see foo.rs:10.\n\nTests:\n- a\n- b\n- c';
  const b = 'Goal: x.\n\nContext:\n- foo.rs:10\n\nTests:\n- a\n- b\n- c';
  expect((await spawn($, 'coder', a)).deny).toContain('separate coder launches');
  expect((await spawn($, 'coder', b)).deny).toContain('separate coder launches');
});

test('only top-level tests items count', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  expect((await spawn($, 'coder', 'Tests:\n- one test\n  - sub a\n  - sub b\n  - sub c')).deny).toBeUndefined();
});

test('expanded verbs and double filler count as steps', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const brief = ['Do:', '1. Modify a.ts', '2. Finally, then add b', '3. Use c'].join('\n');
  expect((await spawn($, 'coder', brief)).deny).toContain('This cannot be split.');
});

test('coder tests list of 3+ items denied, escapes allowed, 2 items allowed', async ($, on) => {
  on('agent.spawn', async ($, e, next) => ({ model: 'm', agentId: 'a1' }));
  const denied = await spawn($, 'coder', TESTS_LIST);
  expect(denied.deny).toContain('separate coder launches');
  expect((await spawn($, 'coder', '## Tests\n* a\n* b\n* c')).deny).toContain('separate coder launches');
  expect((await spawn($, 'coder', TESTS_LIST + '\nTests only.')).deny).toBeUndefined();
  expect((await spawn($, 'coder', TESTS_LIST + '\nThis cannot be split. one unit.')).deny).toBeUndefined();
  expect((await spawn($, 'coder', 'Implement x.\nTests:\n- t1\n- t2')).deny).toBeUndefined();
});

const NOTE_READS = 'Delegation note: this turn has run 8 Read/Grep/Glob calls';
const NOTE_EDITS = 'Delegation note: this is the 2nd file edit';

function baseStubs(on) {
  on('turn.start', async ($, e, next) => ({ turnId: e.turnId }));
  on('classic.PostToolUse', async ($, e, next) => ({}));
}

function newTurn($, turnId) {
  return $.turn.start({ text: 'go', turnId });
}

async function post($, tool_name, extra = {}) {
  const r = await $.classic.PostToolUse({ hook_event_name: 'PostToolUse', session_id: 's', transcript_path: 't', cwd: 'c', tool_name, tool_input: {}, tool_response: {}, tool_use_id: 'u', ...extra });
  return r?.additionalContext ?? [];
}

test('reads note fires once at the 8th call, resets on a new turn', async ($, on) => {
  baseStubs(on);
  await newTurn($, 'r1');
  const tools = ['Read', 'Grep', 'Glob'];
  for (let i = 1; i <= 7; i++) expect(await post($, tools[i % 3])).toEqual([]);
  expect((await post($, 'Read'))[0]).toContain(NOTE_READS);
  expect(await post($, 'Grep')).toEqual([]);
  expect(await post($, 'Glob')).toEqual([]);
  await newTurn($, 'r2');
  for (let i = 1; i <= 7; i++) expect(await post($, 'Read')).toEqual([]);
  expect((await post($, 'Read'))[0]).toContain(NOTE_READS);
});

test('edits note fires at the 2nd edit, once, and resets', async ($, on) => {
  baseStubs(on);
  await newTurn($, 'e1');
  expect(await post($, 'Edit')).toEqual([]);
  expect((await post($, 'Write'))[0]).toContain(NOTE_EDITS);
  expect(await post($, 'Edit')).toEqual([]);
  await newTurn($, 'e2');
  expect(await post($, 'Edit')).toEqual([]);
  expect((await post($, 'Edit'))[0]).toContain(NOTE_EDITS);
});

test('subagent calls do not count', async ($, on) => {
  baseStubs(on);
  await newTurn($, 'a1');
  for (let i = 0; i < 10; i++) expect(await post($, 'Read', { agent_id: 'sub', agent_type: 'explore' })).toEqual([]);
  for (let i = 0; i < 3; i++) expect(await post($, 'Edit', { agent_id: 'sub', agent_type: 'coder' })).toEqual([]);
  expect(await post($, 'Edit')).toEqual([]);
});
