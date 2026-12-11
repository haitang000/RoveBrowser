import qrcode from "qrcode-generator";

const quietZone = 4; // The QR standard requires a four-module white margin.
const maxUrlBytes = 2331; // Version 40, byte mode, medium error correction.

export function pageQr(input: string): { url: string; size: number; path: string } {
  const url = new URL(input);
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password)
    throw new Error("Only credential-free web URLs are supported");

  // URL serialization emits ASCII (percent encoding and Punycode) so the
  // encoder's byte mode works for internationalized URLs without an ECI hint.
  if (url.href.length > maxUrlBytes) throw new Error("URL exceeds QR capacity");
  const qr = qrcode(0, "M");
  qr.addData(url.href);
  qr.make();

  const modules = qr.getModuleCount();
  let path = "";
  for (let row = 0; row < modules; row++) {
    for (let col = 0; col < modules; col++) {
      if (qr.isDark(row, col)) path += `M${col + quietZone} ${row + quietZone}h1v1h-1z`;
    }
  }
  return { url: url.href, size: modules + quietZone * 2, path };
}
