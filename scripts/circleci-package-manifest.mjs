// Only this small, allowlisted directory is exposed as CircleCI artifacts.
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { copyFile, mkdir, readFile, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";

const { version } = JSON.parse(await readFile("package.json", "utf8"));
const platform = process.argv[2];
const { CIRCLE_SHA1: revision, CIRCLE_BRANCH: branch, CIRCLE_TAG: tag } = process.env;
if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)
    || !/^[a-f0-9]{40}$/i.test(revision ?? "")
    || (tag ? tag !== "v" + version : branch !== "main")) {
  throw Error("Artifact version, commit, or release ref does not match the build.");
}
const suffixes = { windows: ["windows-x64-setup.exe", "windows-x64.zip"], linux: ["linux-x64.tar.gz"] };
if (!Object.hasOwn(suffixes, platform)) throw Error("Expected windows or linux.");
const output = "circleci-artifacts";
await mkdir(output, { recursive: true });
const assets = [];
for (const suffix of suffixes[platform]) {
  const name = `Rove-${version}-${suffix}`;
  const source = join("release", name);
  const info = await stat(source);
  if (!info.isFile() || info.size === 0) throw Error(`Empty or missing package: ${name}`);
  const destination = join(output, name);
  await copyFile(source, destination);
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(destination)) hash.update(chunk);
  assets.push({ name, bytes: info.size, sha256: hash.digest("hex") });
}
await writeFile(join(output, "manifest.json"), JSON.stringify({
  schema: 1,
  source: "circleci",
  channel: tag ? "preview" : "canary",
  version,
  ref: tag ? "refs/tags/" + tag : "refs/heads/main",
  commit: revision.toLowerCase(),
  platform,
  assets,
}, null, 2) + "\n");
