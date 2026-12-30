// Builds the engine (Rust) into src/engine/staveflow.wasm. Skips the slow part if nothing changed.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const web = dirname(dirname(fileURLToPath(import.meta.url)))
const root = dirname(web)
const target = join(web, 'core/target')
const out = join(web, 'src/engine/staveflow.wasm')
const run = (cmd, args, env) => execFileSync(cmd, args, { cwd: web, stdio: 'inherit', env: { ...process.env, ...env } })

run('cargo', ['build', '--release', '--locked', '--manifest-path', 'core/Cargo.toml',
  '--target', 'wasm32-unknown-unknown'], {
  CARGO_TARGET_DIR: target,
  CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? '3',
  // Keep the folders of this computer out of the file that is published
  RUSTFLAGS: `--remap-path-prefix=${process.env.CARGO_HOME ?? join(homedir(), '.cargo')}=/cargo `
    + `--remap-path-prefix=${root}=/staveflow`,
})

// The functions the TypeScript side mentions; everything else is dropped
const sources = readdirSync(join(web, 'src'), { recursive: true }).filter((f) => /\.(ts|tsx|js)$/.test(f))
const text = sources.map((f) => readFileSync(join(web, 'src', f), 'utf8')).join('\n')
const names = [...new Set(text.match(/\b(web|audio|sf)_[a-z_]+\b/g))].sort()

const raw = join(target, 'wasm32-unknown-unknown/release/staveflow_web.wasm')
const key = createHash('sha256').update(readFileSync(raw)).update(names.join()).digest('hex')
const stamp = join(target, 'staveflow.key')
if (!existsSync(out) || !existsSync(stamp) || readFileSync(stamp, 'utf8') !== key) {
  const have = new Set(WebAssembly.Module.exports(new WebAssembly.Module(readFileSync(raw))).map((e) => e.name))
  const missing = names.filter((n) => !have.has(n))
  if (missing.length) throw new Error(`Not exported by web/core: ${missing.join(', ')}`)
  const graph = [
    { name: 'root', root: true, reaches: ['memory', ...names] },
    ...['memory', ...names].map((n) => ({ name: n, export: n })),
  ]
  const file = (n) => join(target, n)
  writeFileSync(file('exports.json'), JSON.stringify(graph))
  // What Rust 1.89+ and Safari 15 have in common
  const features = ['mutable-globals', 'sign-ext', 'nontrapping-float-to-int', 'bulk-memory', 'multivalue', 'reference-types']
    .map((f) => `--enable-${f}`)
  const bin = join(web, 'node_modules/.bin')
  mkdirSync(dirname(out), { recursive: true })
  execFileSync(join(bin, 'wasm-metadce'), [raw, '--graph-file', file('exports.json'), ...features, '-o', file('small.wasm')])
  run(join(bin, 'wasm-opt'), [file('small.wasm'), ...features, '-O3', '-o', out])
  const module = new WebAssembly.Module(readFileSync(out))
  const imports = WebAssembly.Module.imports(module)
  if (imports.length) throw new Error(`Unexpected imports: ${JSON.stringify(imports)}`)
  writeFileSync(stamp, key)
}
console.log(`engine: ${(statSync(out).size / 1024).toFixed(0)} KB, ${(gzipSync(readFileSync(out)).length / 1024).toFixed(0)} KB compressed`)
