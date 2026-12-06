import { english } from "./locales/en";
import { nativeEnglish, nativeMessageTemplates } from "./locales/native-en";
import { traditionalChinese } from "./locales/zh-TW";

export const INTERFACE_LANGUAGES = [
  ["zh-CN", "简体中文"],
  ["zh-TW", "繁體中文"],
  ["en", "English"],
] as const;
export type InterfaceLanguage = (typeof INTERFACE_LANGUAGES)[number][0];
export const DEFAULT_INTERFACE_LANGUAGE: InterfaceLanguage = "zh-CN";
export const LANGUAGE_STORAGE_KEY = "rove:interface-language";

export function interfaceLanguage(value: unknown): InterfaceLanguage {
  return INTERFACE_LANGUAGES.find(([id]) => id === value)?.[0] ?? DEFAULT_INTERFACE_LANGUAGE;
}

/** Simplified Chinese is the source locale. Named placeholders let other locales reorder values. */
const CATALOGS: Partial<Record<InterfaceLanguage, Readonly<Record<string, string>>>> = {
  en: { ...english, ...nativeEnglish, ...nativeMessageTemplates },
  "zh-TW": traditionalChinese,
};

export function translate(language: InterfaceLanguage, source: string, values?: Record<string, string | number>): string {
  const catalog = CATALOGS[language];
  const message = catalog && Object.hasOwn(catalog, source) ? catalog[source]! : source;
  return values ? message.replace(/\{(\w+)\}/g, (token, key: string) =>
    Object.hasOwn(values, key) ? String(values[key]) : token,
  ) : message;
}

const messageFields: Record<string, string> = {
  count: String.raw`\d+`,
  channel: "Preview|Canary",
  version: String.raw`[\w.-]+`,
  remote: String.raw`[\w.-]+`,
  commit: "[a-f0-9]{8}|未知",
  progress: "[^）]+",
  status: "[^）]+",
  notes: String.raw`[\s\S]*`,
  detail: String.raw`[\s\S]+`,
};
const nativeMessages = Object.keys(nativeMessageTemplates).map((source) => {
  const pattern = source.split(/(\{\w+\})/).map((part, index) => {
    if (index % 2 === 0) return part.replace(/[.*+?^$(){}|[\]\\]/g, "\\$&");
    const field = part.slice(1, -1);
    return "(?<" + field + ">" + messageFields[field] + ")";
  }).join("");
  return { source, pattern: new RegExp("^" + pattern + "$") };
});

/** Localize app-generated messages, keeping release notes and system error details intact. */
export function translateMessage(language: InterfaceLanguage, message: string): string {
  const direct = translate(language, message);
  if (language !== "en" || direct !== message) return direct;
  const text = message.startsWith("Error: ") ? message.slice(7) : message;
  if (text !== message) {
    const translated = translateMessage(language, text);
    return translated === text ? message : translated;
  }
  for (const { source, pattern } of nativeMessages) {
    const values = pattern.exec(message)?.groups;
    if (!values) continue;
    if (values.detail) values.detail = translateMessage(language, values.detail);
    if (values.commit === "未知") values.commit = translate(language, values.commit);
    if (values.notes && !/^\s/.test(values.notes)) values.notes = " " + values.notes;
    return translate(language, source, values);
  }
  return message;
}
