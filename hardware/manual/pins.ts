// The pin table, read from the program of the button board. It is written down only there: board/watch/src/pins.rs.
// Until that branch is joined with this one, the file is read from its commit.
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const root = join(import.meta.dir, '../..')
/** A file of the project, or of the commit where it was made when it isn't joined yet. */
export function source(path: string, commit: string): string {
  const file = join(root, path); if (existsSync(file)) return readFileSync(file, 'utf8')
  const said = Bun.spawnSync(['git', 'show', `${commit}:${path}`], { cwd: root })
  if (said.exitCode) throw new Error(`${path} is not here, and commit ${commit} is not known. Get that branch first.`)
  return said.stdout.toString()
}
export type Pin = { gp: number; leg: number; to: string; part: string }
export const PINS: Pin[] = (() => {
  const t = source('board/watch/src/pins.rs', 'ac811ae0')
  return [...t.matchAll(/^\s+pin\((\d+), (\d+), .+?, "([^"]*)", (PULL_UP|"[^"]*")\),$/gm)].map(([, gp, leg, to, part]) => ({ gp: +gp, leg: +leg, to, part: part === 'PULL_UP' ? t.match(/PULL_UP: &str = "([^"]*)"/)![1] : part.slice(1, -1) }))
})()
if (PINS.length !== 26) throw new Error(`pins.rs: 26 pins expected, ${PINS.length} read`)
