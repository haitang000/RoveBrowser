export const AWAKE_SITES_STORAGE_KEY = "rove.awakeSites";

/** Exact DNS hostname, canonicalized by the URL parser; paths and ports are irrelevant. */
export function awakeSiteKey(value: string): string | undefined {
  try {
    const url = new URL(value);
    if (url.protocol !== "http:" && url.protocol !== "https:") return undefined;
    const host = url.hostname.replace(/\.+$/, "");
    return host.length > 0 && host.length <= 253 ? host : undefined;
  } catch {
    return undefined;
  }
}

export function normalizeAwakeSites(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return [...new Set(value.filter((site): site is string =>
    typeof site === "string" && awakeSiteKey(`https://${site}/`) === site,
  ))].sort();
}
