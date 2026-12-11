import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { readFile, readdir, mkdir, copyFile, writeFile } from 'node:fs/promises'
import { join, dirname, resolve } from 'node:path'
import { parseArgs } from 'node:util'

const { values: options } = parseArgs({
  options: { target: { type: 'string' }, output: { type: 'string' }, 'rust-only': { type: 'boolean' } },
})
const target = options.target ?? 'x86_64-pc-windows-msvc'
const output = options.output ?? 'licenses'
const windowsCargo = process.platform === 'win32' && process.env.USERPROFILE
  ? join(process.env.USERPROFILE, '.cargo', 'bin', 'cargo.exe')
  : null
const cargo = windowsCargo && existsSync(windowsCargo) ? windowsCargo : 'cargo'
const result = spawnSync(cargo, [
  'metadata', '--locked', '--manifest-path', 'native/Cargo.toml',
  '--format-version', '1', '--filter-platform', target,
], { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 })
if (result.error) throw result.error
if (result.status !== 0) throw Error(result.stderr)

const metadata = JSON.parse(result.stdout)
const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]))
const reachable = new Set()
function walk(id) {
  if (reachable.has(id)) return
  reachable.add(id)
  for (const dependency of nodes.get(id)?.dependencies ?? []) walk(dependency)
}
walk(metadata.resolve.root)

const records = []
async function collect(ecosystem, name, version, license, root) {
  const destination = join(output, 'dependencies', ecosystem, `${name.replaceAll('/', '_')}-${version}`)
  const names = (await readdir(root)).filter(file => /^(licen[cs]e|copying|notice)([.-]|$)/i.test(file))
  await mkdir(destination, { recursive: true })
  const files = []
  for (const file of names) {
    try {
      await copyFile(join(root, file), join(destination, file))
      files.push(file)
    } catch (error) {
      if (error.code !== 'EISDIR') throw error
    }
  }
  records.push({ ecosystem, name, version, license, files })
}
for (const pkg of metadata.packages) {
  if (pkg.id !== metadata.resolve.root && reachable.has(pkg.id)) {
    await collect('rust', pkg.name, pkg.version, pkg.license, dirname(pkg.manifest_path))
  }
}

const npmVisited = new Set()
async function collectNpm(name) {
  if (npmVisited.has(name)) return
  npmVisited.add(name)
  const root = resolve('node_modules', name)
  const pkg = JSON.parse(await readFile(join(root, 'package.json'), 'utf8'))
  await collect('npm', name, pkg.version, pkg.license, root)
  for (const dependency of Object.keys(pkg.dependencies ?? {})) await collectNpm(dependency)
}
if (!options['rust-only']) {
  const pkg = JSON.parse(await readFile('package.json', 'utf8'))
  for (const name of Object.keys(pkg.dependencies)) await collectNpm(name)
}
const index = options['rust-only'] ? 'RUST-DEPENDENCIES.json' : 'DEPENDENCIES.json'
await writeFile(join(output, index), JSON.stringify(records, null, 2) + '\n')
const count = records.reduce((total, record) => total + record.files.length, 0)
console.log(`Collected ${records.length} locked dependency records and ${count} license/notice files.`)
