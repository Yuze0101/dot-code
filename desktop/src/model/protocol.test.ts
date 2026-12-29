import { expect, test } from "nsh/test";
import { parseStats } from "./protocol";

test("parseStats restores the last context usage from turn records", () => {
  const parsed = parseStats(
    JSON.stringify({
      summary: { turns: 2, input_tokens: 300 },
      records: [
        {
          context_tokens: 100,
          context_window: 1000,
          usage: { input_tokens: 100, output_tokens: 10, cached_tokens: 5 },
          cost_usd: 0.1,
        },
        {
          context_tokens: 194,
          context_window: 450,
          usage: { input_tokens: 0, output_tokens: 0, cached_tokens: 0 },
          cost_usd: null,
        },
      ],
    }),
  );
  expect(parsed.summary?.turns).toBe(2);
  expect(parsed.usage).toEqual({
    contextTokens: 194,
    contextWindow: 450,
    inputTokens: 100,
    outputTokens: 10,
    cachedTokens: 5,
    costUsd: 0.1,
  });
});

test("parseStats handles sessions without recorded turns", () => {
  const parsed = parseStats(JSON.stringify({ summary: null, records: [] }));
  expect(parsed.summary).toBeNull();
  expect(parsed.usage).toBeNull();
});
