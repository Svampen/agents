// Roster mod: Hindsight (personal and team) recall default and spawn checks for coder/scribe.

export const ROSTER_VERSION = '5.55';

const RECALL_MAX_TOKENS = 1500;
const RECALL_TOOLS = ['mcp__hindsight__recall', 'mcp__hindsight-team__recall'];

// Main-session spawns that were let through, in order (subagentType only).
const spawnLog = [];

const NUMBERED_LINE = /^\s*\d+[.)]\s/;
// Sections whose numbered lists are context/return items, not build steps.
const SKIP_HEADING =
  /^\s*(?:#+\s*)?(?:\*\*)?(?:context|return|report|background|acceptance|constraints|sources)(?:\*\*)?(?:\s*\([^)]*\))?\s*(?::|$)/i;
const ANY_HEADING = /^\s*(?:#{1,6}\s|(?:\*\*)?[A-Za-z][\w-]*(?:\s[\w-]+){0,3}(?:\*\*)?:)/;
const FILE_EXT =
  /^[\w.-]*\.(?:md|rs|toml|json|jsonc|mjs|cjs|js|ts|tsx|ps1|sh|yml|yaml|txt|lock|py|go|cs|html|css|gitignore)$/i;
const SEGMENT_DOT = /^\.[\w-]+$|^[\w-]+\.[A-Za-z0-9]{1,8}$/;
const STAGE_ALL = /git add -A|git add \.(?![\w\/\-])|add -A|add all|stage all|stage everything/gi;
const NEGATION = /\b(?:never|don't|do not|not|no|avoid|without)\b/i;
const COMMIT_INTENT = [
  /\bgit\s+commit\b/i,
  /\b(?:make|create|write|do)\s+(?:a\s+)?commit\b/i,
  /\bcommit\s+(?:the|these|this|it|them|only|exactly|with|changes?)\b/i,
  /\b(?:stage\s+and|and|then|to)\s+commit\b/i,
  /^\s*commit\b/im,
];

export const DENY_CODER_STEPS =
  'This coder brief looks like several build steps (3 or more numbered items). ' +
  'Split it into one coder launch per step: in parallel if the steps are independent, ' +
  'one after another otherwise. (Numbered lists of context, constraints or return items don\'t count; only the task steps do.) ' +
  'Rewording the list as bullets, letters or prose does not count: split it. If it is genuinely one step, add the sentence ' +
  '"This cannot be split." with the reason, and send it again.';

export const DENY_CODER_TESTS =
  'This coder brief bundles an implementation with a list of new tests (a Tests section with 3 or more items). ' +
  'Launch the implementation and its new tests as separate coder launches, one after the other. ' +
  'If this brief is the tests step, add "Tests only." and send it again. ' +
  'Rewording the list as bullets, letters or prose does not count: split it, or add "This cannot be split." with the reason.';

export const DENY_UNREVIEWED =
  'Code was written by a coder and has not been reviewed since. ' +
  'Send the diff to the reviewer first, then launch the scribe to commit. ' +
  'If review is not needed, add "Review skipped: <reason>" to the scribe brief and send it again.';

export const DENY_STAGING =
  'This commit brief does not say exactly which files to stage. ' +
  'Name the exact file paths to stage (no "git add -A", "git add ." or "stage all"), and send it again.';

export const NOTE_READS =
  'Delegation note: this turn has run 8 Read/Grep/Glob calls in the main session. ' +
  'Bulk reading here is the most expensive pattern; consider handing the rest to explore ' +
  '(or analyst for judgment). Continue inline only if one or two more reads settle the decision.';

export const NOTE_EDITS =
  'Delegation note: this is the 2nd file edit in the main session this turn. ' +
  'File edits default to coder with a precise brief; continue inline only for a tight ' +
  'edit-run-observe debug loop or a trivial single-value change.';

const READ_TOOLS = ['Read', 'Grep', 'Glob'];
const EDIT_TOOLS = ['Edit', 'Write', 'NotebookEdit'];
const READS_THRESHOLD = 8;
const EDITS_THRESHOLD = 2;

// Main-session tool calls in the current turn; reset at turn.start.
const turnCounts = { reads: 0, edits: 0 };

export function resetTurnCounts() {
  turnCounts.reads = 0;
  turnCounts.edits = 0;
}

// Counts one main-session call; returns the note it triggers, if any.
export function noteForToolUse(e) {
  if (e.agent_id) return undefined;
  if (READ_TOOLS.includes(e.tool_name)) {
    turnCounts.reads += 1;
    return turnCounts.reads === READS_THRESHOLD ? NOTE_READS : undefined;
  }
  if (EDIT_TOOLS.includes(e.tool_name)) {
    turnCounts.edits += 1;
    return turnCounts.edits === EDITS_THRESHOLD ? NOTE_EDITS : undefined;
  }
  return undefined;
}

// A numbered line is a build step only when it opens with an imperative build verb.
const FILLER_WORDS = new Set(['also', 'then', 'next', 'finally', 'first', 'and']);
const BUILD_VERBS = new Set([
  'add', 'replace', 'implement', 'write', 'create', 'update', 'remove', 'delete', 'rename', 'move',
  'refactor', 'change', 'fix', 'wire', 'extract', 'introduce', 'port', 'convert', 'migrate', 'edit',
  'insert', 'drop', 'make', 'build', 'split', 'thread', 'check', 'verify', 'ensure', 'document', 'test',
  'modify', 'use', 'handle', 'adjust', 'apply', 'set', 'define', 'expose', 'parse', 'return', 'keep',
  'generate',
]);

function isBuildStepLine(line) {
  const text = line.replace(NUMBERED_LINE, '').replace(/[*`_]/g, '');
  const words = text.toLowerCase().match(/[a-z']+/g) ?? [];
  let i = 0;
  while (i < 2 && i < words.length && FILLER_WORDS.has(words[i])) i += 1;
  return i < words.length && BUILD_VERBS.has(words[i]);
}

function countNumberedLines(prompt) {
  let skipping = false;
  let count = 0;
  for (const line of prompt.split(/\r?\n/)) {
    if (NUMBERED_LINE.test(line)) {
      if (!skipping && isBuildStepLine(line)) count += 1;
    } else if (SKIP_HEADING.test(line)) {
      skipping = true;
    } else if (ANY_HEADING.test(line)) {
      skipping = false;
    }
  }
  return count;
}

// True when the brief names at least one file or directory path.
function hasPath(prompt) {
  const text = prompt.replace(/\be\.g\.|\bi\.e\./gi, ' ');
  for (const raw of text.split(/\s+/)) {
    const t = raw.replace(/^[("'`]+/, '').replace(/[)"'`,;:.]+$/, '');
    if (!t) continue;
    if (/[\/\\]/.test(t)) {
      if (/[\/\\]$/.test(t)) return true;
      if (t.split(/[\/\\]/).some((seg) => SEGMENT_DOT.test(seg))) return true;
    }
    if (FILE_EXT.test(t)) return true;
  }
  return false;
}

function stagesAll(prompt) {
  for (const line of prompt.split(/\r?\n/)) {
    for (const m of line.matchAll(STAGE_ALL)) {
      const before = line.slice(Math.max(0, m.index - 25), m.index);
      if (!NEGATION.test(before)) return true;
    }
  }
  return false;
}

function isCommitBrief(prompt) {
  return COMMIT_INTENT.some((re) => re.test(prompt));
}

// A review or a scribe commit resets the unreviewed-coder gate. The gate means
// "reviewer launched", not "reviewer finished": subagents run in the background.
function coderUnreviewed() {
  const lastCoder = spawnLog.lastIndexOf('coder');
  const reset = Math.max(spawnLog.lastIndexOf('reviewer'), spawnLog.lastIndexOf('scribe-commit'));
  return lastCoder !== -1 && lastCoder > reset;
}

export function checkCoderSteps(e) {
  if (e.subagentType !== 'coder') return undefined;
  if (/cannot be split/i.test(e.prompt)) return undefined;
  return countNumberedLines(e.prompt) >= 3 ? { deny: DENY_CODER_STEPS } : undefined;
}

const LIST_ITEM = /^\s*(?:[-*]|\d+[.)])\s/;
// Headings that ask for new tests; headings about existing tests are rejected.
const TESTS_HEADING_NEW =
  /^(?:new\s+tests?\b[^:]*|tests?(?:\s*\([^)]*\))?(?:\s+to\s+(?:add|write)\b[^:]*|\s*,[^:]*)?)\s*:?\s*$/i;
const TESTS_HEADING_EXISTING = /keep|existing|passing|stay|must pass|to read/i;

function isTestsHeading(heading) {
  return !TESTS_HEADING_EXISTING.test(heading) && TESTS_HEADING_NEW.test(heading);
}

const indentOf = (l) => l.match(/^\s*/)[0].length;

// True when a tests heading (outside Return/Context/... sections) is followed by
// 3 or more list items at the first item's indent level.
function hasTestsList(prompt) {
  const lines = prompt.split(/\r?\n/);
  let skipping = false;
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (LIST_ITEM.test(line)) continue;
    if (/^\s*#+\s/.test(line)) skipping = false;
    const heading = line.replace(/^\s*#+\s*/, '').replace(/[*`]/g, '').trim();
    // A top-level tests heading ends any Return/Context/... section; an indented one stays nested.
    if (isTestsHeading(heading) && indentOf(line) === 0) skipping = false;
    if (!skipping && isTestsHeading(heading)) {
      let items = 0;
      let indent = -1;
      for (let j = i + 1; j < lines.length; j++) {
        const l = lines[j];
        if (LIST_ITEM.test(l)) {
          if (indent < 0) indent = indentOf(l);
          if (indentOf(l) === indent) items += 1;
        } else if (l.trim() === '' || /^\s/.test(l)) continue;
        else break;
      }
      if (items >= 3) return true;
    }
    if (SKIP_HEADING.test(line)) skipping = true;
    else if (ANY_HEADING.test(line) && !isTestsHeading(heading)) skipping = false;
  }
  return false;
}

export function checkCoderTests(e) {
  if (e.subagentType !== 'coder') return undefined;
  if (/cannot be split|tests only|test-only|only tests/i.test(e.prompt)) return undefined;
  return hasTestsList(e.prompt) ? { deny: DENY_CODER_TESTS } : undefined;
}

export function checkScribeReview(e) {
  if (e.subagentType !== 'scribe' || !isCommitBrief(e.prompt)) return undefined;
  if (/review skipped:/i.test(e.prompt)) return undefined;
  return coderUnreviewed() ? { deny: DENY_UNREVIEWED } : undefined;
}

export function checkScribeStaging(e) {
  if (e.subagentType !== 'scribe' || !isCommitBrief(e.prompt)) return undefined;
  if (stagesAll(e.prompt) || !hasPath(e.prompt)) return { deny: DENY_STAGING };
  return undefined;
}

const SPAWN_CHECKS = [checkCoderSteps, checkCoderTests, checkScribeReview, checkScribeStaging];

export function withRecallDefault(e) {
  return e.max_tokens == null ? { ...e, max_tokens: RECALL_MAX_TOKENS } : e;
}

export function register(on, options) {
  on('ui.render', { component: 'SessionMode' }, async ($, e, next) => {
    const label = `roster v${ROSTER_VERSION}`;
    if (e.props.modes.includes(label)) return next(e);
    return next({ ...e, props: { ...e.props, modes: [...e.props.modes, label] } });
  });

  for (const tool of RECALL_TOOLS) {
    on('tool.call', { tool }, async ($, e, next) => {
      return next(withRecallDefault(e));
    });
  }

  on('turn.start', async ($, e, next) => {
    resetTurnCounts();
    return next(e);
  });

  on('classic.PostToolUse', async ($, e, next) => {
    const result = await next(e);
    const note = noteForToolUse(e);
    if (!note) return result;
    const base = result ?? {};
    return { ...base, additionalContext: [...(base.additionalContext ?? []), note] };
  });

  on('agent.spawn', async ($, e, next) => {
    if (e.parentAgentId) return next(e);
    for (const check of SPAWN_CHECKS) {
      const denied = check(e);
      if (denied) return denied;
    }
    const result = await next(e);
    if (!result?.deny) {
      spawnLog.push(e.subagentType === 'scribe' && isCommitBrief(e.prompt) ? 'scribe-commit' : e.subagentType);
    }
    return result;
  });
}
