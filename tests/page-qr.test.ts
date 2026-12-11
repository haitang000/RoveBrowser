import { describe, expect, it } from "vitest";
import { pageQr } from "../src/lib/page-qr";

describe("page QR", () => {
  it("serializes international addresses and leaves a quiet zone", () => {
    const qr = pageQr("https://例子.test/页面?词=海棠");
    expect(qr.url).toBe("https://xn--fsqu00a.test/%E9%A1%B5%E9%9D%A2?%E8%AF%8D=%E6%B5%B7%E6%A3%A0");
    expect(qr.path).toMatch(/^M4 4h1v1h-1z/);
    const modules = [...qr.path.matchAll(/M(\d+) (\d+)/g)].flatMap(([, x, y]) => [Number(x), Number(y)]);
    expect(Math.min(...modules)).toBe(4);
    expect(Math.max(...modules)).toBe(qr.size - 5);
  });

  it.each(["file:///secret", "era://newtab", "https://name:secret@example.test", "https://example.test/" + "a".repeat(2400)])(
    "won't render non-web, credential-bearing, or overlong addresses",
    (url) => expect(() => pageQr(url)).toThrow(),
  );
});
