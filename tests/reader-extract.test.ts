import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { expect, it, vi } from "vitest";

const script = readFileSync(new URL("../native/src/reader/extract.js", import.meta.url), "utf8");
type Reader = { prepare(): void; take(): string | null; parse: ReturnType<typeof vi.fn<() => string | null>> };

function readerFixture(idle = true) {
  const tasks: (() => void)[] = [];
  const schedule = (run: () => void) => { tasks.push(run); };
  const location = { href: "https://example.com/first" };
  const window = { requestIdleCallback: idle ? schedule : undefined, __roveReader: undefined as unknown as Reader };
  runInNewContext(script, { window, location, setTimeout: schedule });
  const reader = window.__roveReader;
  reader.parse = vi.fn(() => JSON.stringify({ url: location.href }));
  return { reader, tasks, location };
}

it.each([true, false])("coalesces repeated Reader preparation (idle callback: %s)", (idle) => {
  const { reader, tasks } = readerFixture(idle);
  for (let i = 0; i < 20; i++) reader.prepare();
  expect(tasks).toHaveLength(1);
  tasks[0]();
  reader.prepare();
  expect(reader.take()).toContain("/first");
  expect(reader.parse).toHaveBeenCalledTimes(1);
});

it("opening Reader before the idle callback parses once and reuses the result", () => {
  const { reader, tasks } = readerFixture();
  reader.prepare();
  const article = reader.take();
  tasks[0]();
  expect(reader.take()).toBe(article);
  expect(reader.parse).toHaveBeenCalledTimes(1);
});

it("ignores obsolete preparations and never returns the previous SPA article", () => {
  const { reader, tasks, location } = readerFixture();
  reader.prepare();
  location.href = "https://example.com/second";
  reader.prepare();
  tasks[0]();
  expect(reader.parse).not.toHaveBeenCalled();
  tasks[1]();
  expect(reader.take()).toContain("/second");
  location.href = "https://example.com/third";
  reader.prepare();
  location.href = "https://example.com/fourth";
  tasks[2]();
  expect(reader.parse).toHaveBeenCalledTimes(1);
  expect(reader.take()).toContain("/fourth");
  expect(reader.parse).toHaveBeenCalledTimes(2);
});

it("allows a user to retry an unsuccessful background extraction", () => {
  const { reader, tasks } = readerFixture();
  reader.parse.mockReturnValueOnce(null);
  reader.prepare();
  tasks[0]();
  expect(reader.take()).toContain("/first");
  expect(reader.parse).toHaveBeenCalledTimes(2);
});
