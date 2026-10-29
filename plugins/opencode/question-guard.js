// Question guard (OpenCode plugin): rejects a `question` call when the
// assistant message making it has no visible text. Some models write the
// explanation only in their thinking, which the user never sees, then ask a
// question without context. A thrown error reaches the model; a prompt rule
// did not. Fails open, and lets a call through after 2 consecutive blocks.

const MAX_BLOCKS = 2;
const MESSAGE =
  "question blocked: nothing visible was written in this turn. Anything you wrote while thinking is not shown to the user. " +
  "Write the explanation the user needs as a normal message now, then call question again with self-contained question text. " +
  "Do not assume an answer or continue without asking.";

// Consecutive blocks per sessionID.
const blocks = new Map();

export const QuestionGuard = async (ctx) => ({
  "tool.execute.before": async (input) => {
    if (input.tool !== "question") return;

    let visible = true;
    try {
      const res = await ctx.client.session.messages({ path: { id: input.sessionID } });
      const asst = res.data.filter((m) => m.info.role === "assistant");
      const msg =
        asst.find((m) => m.parts.some((p) => p.type === "tool" && p.callID === input.callID)) ??
        asst[asst.length - 1];
      visible = msg.parts.some(
        (p) => p.type === "text" && typeof p.text === "string" && p.text.trim() !== "",
      );
    } catch {
      visible = true;
    }

    if (visible) {
      blocks.delete(input.sessionID);
      return;
    }
    const n = blocks.get(input.sessionID) ?? 0;
    if (n >= MAX_BLOCKS) {
      blocks.delete(input.sessionID);
      return;
    }
    blocks.set(input.sessionID, n + 1);
    throw new Error(MESSAGE);
  },
});
