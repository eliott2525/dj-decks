// Reads the project's own Markdown files. The website and the check both use this, so they always agree.
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

export const root = join(import.meta.dir, '..')
export const read = (path: string) => readFileSync(join(root, path), 'utf8')

export type Chapter = { number: number; name: string; know: string; doing: string; test: string; folder?: string }
export type Stage = { number: number; name: string; intro: string; chapters: Chapter[]; result: string }

export const chapterFolders = readdirSync(join(root, 'chapters')).sort()

export function readRoadmap(): Stage[] {
  return read('ROADMAP.md').split(/^## /m).slice(1).map((block) => {
    const title = block.match(/^Stage (\d+): (.+)/)
    if (!title) throw new Error(`ROADMAP.md: not a stage: "${block.split('\n')[0]}"`)
    const chapters = [...block.matchAll(/^\| (\d+)\. (.+?) \| (.+?) \| (.+?) \| (.+?) \|$/gm)].map(([, n, name, know, doing, test]) => ({
      number: Number(n), name, know, doing, test,
      folder: chapterFolders.find((folder) => Number(folder.slice(0, 2)) === Number(n)),
    }))
    return {
      number: Number(title[1]), name: title[2], chapters,
      intro: block.split('\n').slice(1).join('\n').split('|')[0].trim(),
      result: block.match(/\*\*You end up with:\*\* (.+)/)?.[1] ?? '',
    }
  })
}

export function readState() {
  const text = read('STATE.md')
  const now = text.match(/\*\*Now: chapter (\d+), (.+?)\.\*\* Updated (\d{4}-\d\d-\d\d)/)
  if (!now) throw new Error('STATE.md must contain "**Now: chapter N, Name.** Updated YYYY-MM-DD"')
  const next = text.match(/## Next step\n+([\s\S]+?)\n+## /)?.[1] ?? ''
  return { chapter: Number(now[1]), name: now[2], updated: now[3], next, lines: text.trimEnd().split('\n').length }
}

/** Same anchors as GitHub. */
export const slug = (heading: string) =>
  heading.toLowerCase().replace(/<[^>]+>/g, '').replace(/[^\p{L}\p{N}\s-]/gu, '').trim().replace(/\s/g, '-')
