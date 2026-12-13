import { expect, test } from "@playwright/test";
import { settingsFor } from "../../src/lib/settings";

for (const mode of ["normal", "system reduced", "Rove reduced", "media disabled", "update disabled"] as const) {
  test(`sidebar widgets blur in and out with ${mode} motion`, async ({ page }) => {
    const state = {
      spaces: [{ id: "personal", name: "Personal", color: "sky" }],
      activeSpace: "personal", activeTab: "home",
      tabs: [
        { id: "home", spaceId: "personal", title: "Home", url: "rove://newtab", pinned: false },
        { id: "background", spaceId: "personal", title: "Music", url: "https://example.com/music", pinned: false },
      ],
      favorites: [], pins: [], theme: "light" as const, sidebarCollapsed: false, closed: [],
      settings: settingsFor({
        reduceMotion: mode === "Rove reduced",
        animationOverrides: mode === "media disabled" ? { mediaCard: false }
          : mode === "update disabled" ? { updateNotice: false } : {},
      }),
    };
    await page.emulateMedia({ reducedMotion: mode === "system reduced" ? "reduce" : "no-preference" });
    await page.route("**/favicon.ico", route => route.abort());
    await page.addInitScript(state => {
      window.__ERA_NATIVE__ = true;
      window.__ERA_INITIAL_STATE__ = state;
      window.ipc = { postMessage() {} };
      window.addEventListener("transitionrun", event => {
        const slot = event.target;
        if (event.propertyName !== "filter" || !(slot instanceof HTMLElement) ||
            !slot.classList.contains("sidebar-card-slot")) return;
        const card = slot.querySelector(".now-playing-card") ? "media" : "update";
        const phase = slot.classList.contains("sidebar-card-leave-active") ? "leave" : "enter";
        const root = document.documentElement;
        root.dataset.widgetMotion = [...new Set([...(root.dataset.widgetMotion ?? "").split(" "), card + "-" + phase])].filter(Boolean).join(" ");
      });
    }, state);
    await page.goto("/");
    await expect(page.locator(".now-playing-stack")).toHaveAttribute("aria-hidden", "true");
    const toggle = (shown: boolean) => page.evaluate(shown => {
      window.__ERA_RECEIVE__?.({ type: "audio", id: "background", playing: shown });
      window.__ERA_RECEIVE__?.({
        type: "updateStatus", phase: shown ? "checking" : "idle", channel: "preview", message: "",
      });
    }, shown);
    const media = page.locator(".sidebar-card-slot").filter({ has: page.locator(".now-playing-card") });
    const update = page.locator(".sidebar-card-slot").filter({ has: page.locator(".update-notice") });
    const root = page.locator("html");
    const effects = mode === "normal" ? ["media", "update"]
      : mode === "media disabled" ? ["update"] : mode === "update disabled" ? ["media"] : [];
    await toggle(true);
    for (const effect of effects) {
      await expect(root).toHaveAttribute("data-widget-motion", new RegExp(`${effect}-enter`));
    }
    for (const card of [media, update]) {
      await expect(card).toBeVisible();
      await expect(card).not.toHaveClass(/sidebar-card-enter-active/);
      await expect(card).toHaveCSS("filter", "none");
    }
    await toggle(false);
    for (const effect of effects) {
      await expect(root).toHaveAttribute("data-widget-motion", new RegExp(`${effect}-leave`));
    }
    await expect(media).toHaveCount(0);
    await expect(update).toHaveCount(0);
    const observed = (await root.getAttribute("data-widget-motion") ?? "").split(" ").filter(Boolean);
    expect(observed.sort()).toEqual(effects.flatMap(effect => [`${effect}-enter`, `${effect}-leave`]).sort());
  });
}
