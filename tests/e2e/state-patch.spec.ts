import { expect, test } from "@playwright/test";

test.beforeEach(async ({ page }) => {
  await page.route("**/favicon.ico", route => route.abort());
  await page.addInitScript(() => {
    const bridge = new EventTarget();
    window.__ERA_NATIVE__ = true;
    window.ipc = { postMessage() {} };
    window.chrome ??= {};
    window.chrome.webview = {
      postMessage() {},
      addEventListener: (type, listener) => bridge.addEventListener(type, listener as EventListener),
      removeEventListener: (type, listener) => bridge.removeEventListener(type, listener as EventListener),
    };
    Object.assign(window, { dispatchNative: (data: unknown) => bridge.dispatchEvent(new MessageEvent("message", { data })) });
  });
  await page.goto("/");
  await expect(page.locator(".sidebar")).toBeVisible();
});

test("regular tab updates preserve the bookmark index while pinned tab changes refresh it", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { useBrowser } = await import("/src/stores/browser.ts");
    const b = useBrowser();
    const send = (window as Window & { dispatchNative(data: unknown): void }).dispatchNative;
    const state = JSON.parse(JSON.stringify(b.state));
    send({ type: "state", state });
    const update = (id: string) => {
      const row = state.tabs.find((tab: { id: string }) => tab.id === id);
      send({ type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [{ ...row, title: "Updated" }] } } });
    };
    const initial = b.liveBookmarks;
    update("start");
    const reused = b.liveBookmarks === initial;
    update("github");
    return { reused, title: b.liveBookmarks.get("pin-github")?.title };
  });
  expect(result).toEqual({ reused: true, title: "Updated" });
});

test("native title patches retain runtime caches and closing a tab prunes them", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { useBrowser } = await import("/src/stores/browser.ts");
    const b = useBrowser();
    const send = (window as Window & { dispatchNative(data: unknown): void }).dispatchNative;
    const state = JSON.parse(JSON.stringify(b.state));
    send({ type: "state", state });
    window.__ERA_RECEIVE__!({ type: "audio", id: "github", playing: true });
    window.__ERA_RECEIVE__!({ type: "sleep", id: "wiki", asleep: true });
    window.__ERA_RECEIVE__!({ type: "thumbnails", images: { github: "fixture" } });
    const audio = b.audio, asleep = b.asleep, thumbnails = b.thumbnails, settings = b.state.settings;
    const row = { ...state.tabs.find((tab: { id: string }) => tab.id === "github"), title: "Updated title" };
    send({ type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [row] } } });
    const afterTitle = {
      title: b.state.tabs.find(tab => tab.id === "github")!.title,
      audio: b.audio === audio, asleep: b.asleep === asleep, thumbnails: b.thumbnails === thumbnails,
      settings: b.state.settings === settings, image: b.thumbnails.github,
    };
    send({ type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [{ ...row, url: "https://github.com/changed" }] } } });
    const invalidated = !("github" in b.thumbnails);
    send({ type: "statePatch", fields: {}, removed: [], lists: { tabs: { upsert: [], order: ["start"] } } });
    return { afterTitle, invalidated, audio: Object.keys(b.audio), asleep: Object.keys(b.asleep) };
  });
  expect(result).toEqual({
    afterTitle: { title: "Updated title", audio: true, asleep: true, thumbnails: true, settings: true, image: "fixture" },
    invalidated: true, audio: [], asleep: [],
  });
});

test("native acknowledgments preserve newer widget drafts and a separate transport snapshot", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { useBrowser } = await import("/src/stores/browser.ts");
    const b = useBrowser();
    const send = (window as Window & { dispatchNative(data: unknown): void }).dispatchNative;
    send({ type: "state", state: JSON.parse(JSON.stringify(b.state)) });
    const first = { displayName: "Ada", widgets: [{ id: "notes", kind: "notes", size: "small", text: "first" }] };
    const latest = { ...first, widgets: [{ ...first.widgets[0], size: "wide", text: "latest" }] };
    b.send({ type: "newTabUpdate", settings: first });
    b.send({ type: "newTabUpdate", settings: latest });
    const transport: string[] = [];
    const receive = window.__ERA_RECEIVE__!;
    window.__ERA_RECEIVE__ = event => {
      receive(event);
      if (event.state) transport.push(event.state.newTab?.widgets[0]?.text ?? "");
    };
    send({ type: "statePatch", fields: { newTab: first }, removed: [], lists: {} });
    const afterOldAck = JSON.parse(JSON.stringify(b.state.newTab));
    send({ type: "statePatch", fields: { activeTab: "wiki" }, removed: [], lists: {} });
    const afterUnrelated = JSON.parse(JSON.stringify(b.state.newTab));
    send({ type: "statePatch", fields: { newTab: latest }, removed: [], lists: {} });
    return { latest, afterOldAck, afterUnrelated, final: b.state.newTab, transport };
  });
  expect(result.afterOldAck).toEqual(result.latest);
  expect(result.afterUnrelated).toEqual(result.latest);
  expect(result.final).toEqual(result.latest);
  expect(result.transport).toEqual(["first", "first", "latest"]);
});
