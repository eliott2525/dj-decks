// Fails when the project's memory is stale, broken or contains something private.
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join, normalize } from 'node:path'
import { $ } from 'bun'
import { checkRecords } from './records'
import { chapterFolders, read, readRoadmap, readState, root, slug } from './content'

const problems: string[] = []
const need = (ok: unknown, message: string) => { if (!ok) problems.push(message) }

const state = readState()
const chapters = readRoadmap().flatMap((stage) => stage.chapters)
need(state.lines <= 40, `STATE.md has ${state.lines} lines. Keep it under 40 by rewriting it.`)
need(chapters.every((c, i) => c.number === i + 1), 'ROADMAP.md: the chapters are not numbered 1, 2, 3...')
need(chapters[state.chapter - 1]?.name === state.name, `STATE.md says chapter ${state.chapter} is "${state.name}", ROADMAP.md says "${chapters[state.chapter - 1]?.name}".`)
need(chapters[state.chapter - 1]?.folder, `Chapter ${state.chapter} is current but has no folder in chapters/.`)
for (const folder of chapterFolders) {
  need(existsSync(join(root, 'chapters', folder, 'README.md')), `chapters/${folder} has no README.md.`)
  need(Number(folder.slice(0, 2)) <= state.chapter, `chapters/${folder} was written before we reached it.`)
}

const files = (await $`git ls-files --cached --others --exclude-standard`.cwd(root).text()).trim().split('\n').filter((f) => existsSync(join(root, f)))
problems.push(...checkRecords(files))
const anchors = (file: string) => [
  ...[...read(file).matchAll(/^#+ (.+)$/gm)].map((m) => slug(m[1])),
  ...[...read(file).matchAll(/<a id="([^"]+)"><\/a>/g)].map((m) => m[1]),
]
for (const file of files.filter((f) => f.endsWith('.md'))) {
  for (const [, href] of read(file).matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^https?:/.test(href)) continue
    const [path, hash] = href.split('#')
    const target = path ? normalize(join(dirname(file), path)) : file
    need(existsSync(join(root, target)), `${file}: broken link to ${href}`)
    if (hash && target.endsWith('.md') && existsSync(join(root, target))) need(anchors(target).includes(hash), `${file}: no heading for ${href}`)
  }
}

const secret: [RegExp, string][] = [
  [/[\w.+-]+@[\w-]+\.(com|net|org|legal|fr|io|dev)\b/i, 'an email address'],
  [/\/(home|Users)\/[a-z][\w-]*/i, 'a path from a private computer'],
  [/[\w-]+\.ts\.net\b/i, 'a private network address'],
  [/\b(sk|ghp|gho|xox[abp])[-_][\w-]{16,}/, 'something that looks like a key'],
]
for (const file of files.filter((f) => !/\.(woff2?|png|jpg|pdf|wav|mp3|aac|m4a|flac|aiff?)$|^bun\.lock$/.test(f)))
  for (const [pattern, what] of secret) {
    const hit = read(file).split('\n').findIndex((line) => pattern.test(line))
    need(hit < 0, `${file}:${hit + 1} contains ${what}.`)
  }

await $`bun site/build.ts`.cwd(root).quiet()
const dist = join(root, 'dist')
for (const page of readdirSync(dist).filter((f) => f.endsWith('.html'))) {
  const html = readFileSync(join(dist, page), 'utf8')
  for (const [, href] of html.matchAll(/(?:href|src)="([^"]+)"/g)) {
    if (/^https?:/.test(href)) continue
    const [path, hash] = href.split('#')
    const target = join(dist, path || page)
    need(existsSync(target), `Website: ${page} links to ${href}, which doesn't exist.`)
    if (hash && existsSync(target)) need(readFileSync(target, 'utf8').includes(`id="${hash}"`), `Website: ${page} links to ${href}, which has no such section.`)
  }
}

if (problems.length) { console.error(problems.map((p) => `✗ ${p}`).join('\n')); process.exit(1) }
console.log(`✓ ${files.length} files checked. We are at chapter ${state.chapter}, ${state.name}.`)
