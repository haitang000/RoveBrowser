import { isSettingsUrl, normalizeSettingsUrl, searchUrl, type Settings } from "./settings";
export const HISTORY_URL = "rove://history";
export function isHistoryUrl(input = ""): boolean {
  return /^(?:rove|era):\/\/history\/?$/i.test(input);
}
export const LOCAL_PATH_ERROR = "请输入带盘符的 Windows 绝对路径";

function unquotePath(input: string): string {
  return input.trim().replace(/^"|"$/g, "");
}

export function isLocalPath(input: string): boolean {
  return /^(?:file:|[a-z]:|[\\/]|(?:\.\.?|~)[\\/])/i.test(unquotePath(input));
}

export function localFileUrl(input: string): string | undefined {
  const text = unquotePath(input);
  try {
    const url = /^[a-z]:[\\/]/i.test(text)
      ? new URL(`file:///${text.slice(0, 2)}${text.slice(2).split(/[\\/]/).map(encodeURIComponent).join("/")}`)
      : new URL(text);
    if (url.protocol === "file:" && !url.host && /^\/[a-z]:(?:\/|$)/i.test(url.pathname) && !/%(?:00|2f|5c)/i.test(url.pathname))
      return url.href;
  } catch { /* Invalid paths have no navigation target. */ }
}

export function address(input: string, settings?: Partial<Settings>): string {
  const value = input.trim();
  if (!value) return "era://newtab";
  if (value === "era://newtab") return value;
  if (isSettingsUrl(value)) return normalizeSettingsUrl(value);
  if (isHistoryUrl(value)) return HISTORY_URL;
  if (isLocalPath(value)) throw new Error(LOCAL_PATH_ERROR);
  if (/^https?:\/\//i.test(value)) {
    try {
      return new URL(value).href;
    } catch {
      throw new Error("地址格式不正确");
    }
  }
  if (/^[a-z][a-z\d+.-]*:/i.test(value) && !/^localhost:\d/i.test(value))
    throw new Error("仅支持 HTTP 和 HTTPS 网页");
  if (
    !/\s/.test(value) &&
    (/^[\w-]+(\.[\w-]+)+(?::\d+)?(?:[/?#]|$)/.test(value) ||
      /^localhost(?::\d+)?(?:\/|$)/.test(value))
  )
    return new URL(`https://${value}`).href;
  return searchUrl(value, settings);
}

export function tabAddress(input: string, settings?: Partial<Settings>): string {
  if (isLocalPath(input)) {
    const url = localFileUrl(input);
    if (url) return url;
    throw new Error(LOCAL_PATH_ERROR);
  }
  return address(input, settings);
}

export function displayFilePath(url = ""): string {
  if (!url.startsWith("file:")) return "";
  try {
    return decodeURIComponent(new URL(url).pathname.slice(1)).replace(/\//g, "\\");
  } catch {
    return url;
  }
}

export function host(url: string): string {
  try {
    const u = new URL(url);
    return /^https?:$/.test(u.protocol) ? u.hostname.replace(/^www\./, "") : "";
  } catch {
    return "";
  }
}
