import { expect, test } from "@playwright/test";

test("Reader switches Chinese typefaces and keeps Chinese fallbacks in mixed text", async ({ page }) => {
  await page.setContent('<html data-reader-phase="open"><body><article><p>阅读模式 閱讀模式 Reader</p></article></body></html>');
  await page.addStyleTag({ path: "native/src/reader/reader.css" });
  const paragraph = page.locator("article p");
  for (const lang of ["zh", "zh-CN", "zh-Hans", "zh-Hant", "zh-TW", "zh-HK", "zh-MO", "en", ""]) {
    const traditional = ["zh-Hant", "zh-TW", "zh-HK", "zh-MO"].includes(lang);
    await page.evaluate(lang => {
      document.documentElement.lang = lang;
      document.documentElement.dataset.face = "serif";
    }, lang);
    await expect(paragraph).toHaveCSS("font-family", traditional ? /Noto Serif TC/ : /Noto Serif SC/);

    await page.evaluate(() => { document.documentElement.dataset.face = "sans"; });
    if (lang.startsWith("zh")) {
      await expect(paragraph).toHaveCSS("font-family", traditional ? /^"Microsoft JhengHei"/ : /^"Microsoft YaHei"/);
    } else {
      await expect(paragraph).toHaveCSS("font-family", /^system-ui,.*"Microsoft YaHei"/);
    }
  }
});
