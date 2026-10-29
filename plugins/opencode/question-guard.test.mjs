import { test } from "node:test";
import assert from "node:assert/strict";
import { QuestionGuard } from "./question-guard.js";

const asst = (id, parts) => ({ info: { id, role: "assistant" }, parts });
const tool = (callID) => ({ type: "tool", callID });
const fake = (data, calls = { n: 0 }) => ({
  client: {
    session: {
      messages: async () => {
        calls.n++;
        if (data instanceof Error) throw data;
        return { data };
      },
    },
  },
});
const run = async (ctx, sessionID, callID = "c1", toolName = "question") => {
  const hooks = await QuestionGuard(ctx);
  return hooks["tool.execute.before"]({ tool: toolName, sessionID, callID }, { args: {} });
};

test("non-question tools pass without fetching", async () => {
  const calls = { n: 0 };
  await run(fake([], calls), "s1", "c1", "bash");
  assert.equal(calls.n, 0);
});

test("text in same message passes", async () => {
  const ctx = fake([asst("m1", [{ type: "text", text: "hi" }, tool("c1")])]);
  await run(ctx, "s2");
});

test("reasoning only throws", async () => {
  const ctx = fake([asst("m1", [{ type: "reasoning", text: "long" }, tool("c1")])]);
  await assert.rejects(run(ctx, "s3"), /question blocked/);
});

test("whitespace-only text throws", async () => {
  const ctx = fake([asst("m1", [{ type: "text", text: " \n " }, tool("c1")])]);
  await assert.rejects(run(ctx, "s4"), /question blocked/);
});

test("unknown callID falls back to last assistant message", async () => {
  const ok = fake([
    asst("m1", [{ type: "reasoning", text: "x" }]),
    asst("m2", [{ type: "text", text: "visible" }]),
  ]);
  await run(ok, "s5", "nope");
  const bad = fake([
    asst("m1", [{ type: "text", text: "visible" }]),
    asst("m2", [{ type: "reasoning", text: "x" }]),
  ]);
  await assert.rejects(run(bad, "s6", "nope"), /question blocked/);
});

test("third consecutive call passes, then counter resets", async () => {
  const ctx = fake([asst("m1", [{ type: "reasoning", text: "x" }, tool("c1")])]);
  await assert.rejects(run(ctx, "s7"), /question blocked/);
  await assert.rejects(run(ctx, "s7"), /question blocked/);
  await run(ctx, "s7");
  await assert.rejects(run(ctx, "s7"), /question blocked/);
});

test("allowed call resets the counter", async () => {
  const bad = fake([asst("m1", [{ type: "reasoning", text: "x" }, tool("c1")])]);
  const good = fake([asst("m1", [{ type: "text", text: "ok" }, tool("c1")])]);
  await assert.rejects(run(bad, "s8"), /question blocked/);
  await assert.rejects(run(bad, "s8"), /question blocked/);
  await run(good, "s8");
  await assert.rejects(run(bad, "s8"), /question blocked/);
});

test("client failure allows the call", async () => {
  await run(fake(new Error("boom")), "s9");
});
