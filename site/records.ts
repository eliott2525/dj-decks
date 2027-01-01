import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { read, root } from './content'
// @ts-expect-error The standalone viewer has no TypeScript declarations.
import { build } from '../prototypes/player-3d/console.js'

type Decision = { id: string; date: string; choice: string; reason: string; retired: boolean }
const dateOK = (s: string) => /^\d{4}-\d\d-\d\d$/.test(s) && Number.isFinite(Date.parse(s)) &&
  new Date(s).toISOString().slice(0, 10) === s
const plain = (s: string) => s.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/\s+/g,' ').trim().toLowerCase()

function parse(log: string, problems: string[], legacy = false) {
  const rows: Decision[] = []
  const open = new Set<string>()
  const sections = log.split(/^## /m).slice(1)
  if (sections.map(s => s.split('\n')[0]).join('/') !== 'Decided/Still open/Replaced') {
    problems.push('DECISIONS.md needs Decided, Still open and Replaced in that order.')
    return { rows, open }
  }
  const ids = new Set(['decided', 'still-open', 'replaced', 'decisions'])
  const choices = new Set<string>()
  for (const index of [0, 2]) {
    const retired = index === 2
    for (const line of sections[index].split('\n').slice(1)) {
      if (legacy && retired && line === 'Nothing yet.') continue
      if (!line.trim() || line.startsWith('| Date |') || /^\|[-|]+$/.test(line)) continue
      const cells = line.split('|').map(s => s.trim())
      const [, date, choice, last] = cells
      const anchor = last?.match(/ <a id="([a-z][a-z0-9-]*)"><\/a>$/)
      const id = anchor?.[1] ?? ''
      const reason = last?.slice(0, anchor?.index).trim()
      if (cells.length !== 5 || cells[0] || cells[4] || !dateOK(date) || !choice || !reason ||
          (!legacy && !id) || reason.includes('<a id=') || choice.includes('<a id=')) {
        problems.push('Incomplete decision, date or permanent ID: ' + line.slice(0, 90))
        continue
      }
      if (id && ids.has(id)) problems.push('Duplicate decision ID: ' + id)
      if (!retired && choices.has(plain(choice))) problems.push('Duplicate current decision: ' + choice)
      if (retired && (!dateOK(reason.slice(0, 10)) || reason.slice(0, 10) < date || !reason.slice(10).match(/\p{L}/u)))
        problems.push('Give a replacement date and reason for ' + id)
      ids.add(id)
      if (!retired) choices.add(plain(choice))
      rows.push({ id, date, choice, reason, retired })
    }
  }
  if (!legacy) for (const line of sections[1].split('\n').slice(1)) {
    if (!line.trim() || line.startsWith('| Question |') || /^\|[-|]+$/.test(line)) continue
    const match = line.match(/^\| ([^|]+) <a id="([a-z][a-z0-9-]*)"><\/a> \| ([^|]+) \|$/)
    if (!match || !match[1].trim() || !match[3].trim() || match[1].includes('<a id=')) {
      problems.push('Incomplete question, topic ID or chapter: ' + line.slice(0, 90))
      continue
    }
    if (ids.has(match[2]) || open.has(match[2])) problems.push('Duplicate topic ID: ' + match[2])
    open.add(match[2])
  }
  if (!choices.size) problems.push('Missing active decisions.')
  return { rows, open }
}

export function compare(log: string, state: string, base?: { log: string; state: string }, docs: Record<string,string> = {}) {
  const problems: string[] = []
  const { rows, open } = parse(log, problems)
  const active = new Set(rows.filter(r => !r.retired).map(r => r.id))
  // Follow the first decision link, keeping earlier replacements intact.
  const link = /\]\(#([a-z][a-z0-9-]*)\)/g
  const retired = new Map(rows.filter(r => r.retired).map(r => [r.id, r.reason.matchAll(link).next().value?.[1]]))
  const replacement = new Map<string,string>()
  for (const id of retired.keys()) {
    const seen = new Set<string>()
    let target: string | undefined = id
    while (target && retired.has(target) && !seen.has(target)) {
      seen.add(target)
      target = retired.get(target)
    }
    if (target && active.has(target)) replacement.set(id, target)
    else problems.push('Missing or circular replacement link for ' + id)
  }
  const chapter = (s: string) => Number(s.match(/Now: chapter (\d+)/)?.[1])
  const updated = (s: string) => s.match(/Updated (\d{4}-\d\d-\d\d)/)?.[1] ?? ''
  if (!state.match(/^## Next step\n+[^#\s]/m) || !dateOK(updated(state))) problems.push('STATE.md needs a dated next step.')
  const last = rows.flatMap(r => r.retired ? [r.reason.slice(0,10)] : [r.date]).sort().at(-1)
  if (last && last > updated(state)) problems.push('STATE.md predates the latest decision.')
  if (base) {
    if (chapter(state) < chapter(base.state) || updated(state) < updated(base.state)) problems.push('STATE.md moved backwards.')
    const old = parse(base.log, problems, !base.log.includes('<a id='))
    for (const id of old.open) if (!open.has(id) && !active.has(id))
      problems.push('Lost open question. Move its ID to the dated answer when settled: ' + id)
    // A surviving row may follow a replacement named by the retired row. Preserve
    // every other character, including labels, measurements and evidence URLs.
    function sameRecord(before: string, after: string, historical: boolean) {
      if (before === after || historical) return before === after
      const targets = after.matchAll(link)
      return before.replace(link, (original, id) => {
        const next = targets.next().value
        return next && replacement.get(id) === next[1] ? next[0] : original
      }) === after
    }
    for (const before of old.rows) {
      // The first migration can identify old rows only by their original date and choice.
      const after = rows.find(row => before.id ? row.id === before.id : row.choice === before.choice && row.date === before.date)
      if (!after || after.date !== before.date || !sameRecord(before.choice, after.choice, after.retired) || (before.retired && !after.retired)) {
        problems.push('Lost or rewrote a decision. Keep its original row in Replaced: ' + (before.id || before.choice))
      } else if (before.id && after.retired === before.retired && !sameRecord(before.reason, after.reason, after.retired)) {
        problems.push('Reason changed in place. Preserve the evidence and record a replacement: ' + before.id)
      }
    }
  }
  const anchors = new Set(['decided','still-open','replaced','decisions', ...active, ...open])
  for (const [file, text] of Object.entries({ ...docs, 'STATE.md': state, 'DECISIONS.md': log.split('## Replaced')[0] })) {
    for (const [, path, id] of text.matchAll(/\]\(([^)#]*)#([\w-]+)\)/g)) {
      if ((path.endsWith('DECISIONS.md') || (!path && file === 'DECISIONS.md')) && !anchors.has(id))
        problems.push(file + ' refers to a missing or retired decision: ' + id)
    }
  }
  return problems
}

// Execute the actual layout. Groups own all geometry, so skip their drawing callbacks.
export function studyControls(): string[] {
  const groups: { control?: string }[] = []
  const skip = () => {}
  build('player', { box: skip, cyl: skip, mat: skip, plate: skip, label: skip, group() {
    const userData = {}
    groups.push(userData)
    return { userData, scale: { set: skip } }
  } })
  return groups.flatMap(g => g.control && !['wheel','tempo'].includes(g.control) ? [g.control] : [])
}

export function checkControls(model: string[], pins: string, buttons: string, guide: string) {
  const errors: string[] = []
  const aliases: Record<string,string> = { LoopIn: 'in', LoopOut: 'out_exit', Four: 'four_half', Eight: 'eight_double' }
  const wires = [...pins.matchAll(/Use::Key\(Button::(\w+)\)/g)].map(m => m[1])
  const protocol = [...buttons.matchAll(/^\s+(\w+) = \d+,/gm)].map(m => m[1]).filter(b => b !== 'Hand')
  if (!wires.length || wires.sort().join() !== protocol.sort().join()) errors.push('The board pin table and button protocol disagree.')
  const wired = wires.map(b => aliases[b] ?? b.replace(/([a-z])([A-Z])/g,'$1_$2').toLowerCase())
  const proposed = [...(guide.match(/^Proposed switches without a dedicated pin: (.*)$/m)?.[1] ?? '').matchAll(/`([\w-]+)`/g)].map(m => m[1])
  const expected = [...wired, ...proposed]
  for (const id of new Set([...model,...expected])) {
    if (model.filter(x => x === id).length !== 1 || expected.filter(x => x === id).length !== 1)
      errors.push('Reconcile 3D control with pins or study-only list: ' + id)
  }
  return errors
}

const git = (...args: string[]) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trimEnd()
const records = ['STATE.md','DECISIONS.md']
export function checkHandoff(paths: string[]) {
  // A test report or a spec can record a change without inventing a new decision.
  const affectsPlayer = paths.some(p => /^(board|engine|library|link|mac|mixer|screen|three|prototypes)\//.test(p) && !p.endsWith('.md'))
  const recorded = paths.some(p => records.includes(p) || /^(chapters|board|engine|library|link|mac|mixer|screen|three|prototypes)\/.+\.md$/.test(p))
  return affectsPlayer && !recorded ? ['Record the result, limitation or decision in the affected project record with this change.'] : []
}

const tracked = [...records, 'AGENTS.md', ':(glob)**/SPEC.md','board/MIXER.md']
const at = (ref: string) => ({ log: git('show',ref+':DECISIONS.md'), state: git('show',ref+':STATE.md') })
const current = () => ({ log: read('DECISIONS.md'), state: read('STATE.md') })
const baseline = () => process.env.RECORDS_BASE || (git('branch','-r','--list','origin/main') ? 'origin/main' : 'HEAD')

export function checkRecords(files: string[]) {
  const base = baseline()
  const head = process.env.RECORDS_HEAD || 'HEAD'
  const { log, state } = current()
  const docs = Object.fromEntries(files.filter(f => f.endsWith('.md') && !records.includes(f)).map(f => [f,read(f)]))
  const errors = compare(log, state, at(base), docs)
  const fork = git('merge-base',base,head)
  const changed = git('diff','--name-only',fork,base,'--',...tracked)
  if (changed) errors.push('Newer records on main. Reconcile before merging: ' + changed)
  errors.push(...checkHandoff(git('diff','--name-only',fork).split('\n')))
  errors.push(...checkControls(studyControls(), read('board/watch/src/pins.rs'), read('board/message/src/button.rs'), read('prototypes/player-3d/README.md')))
  return errors
}

if (import.meta.main) {
  const base = 'origin/main'
  const head = git('rev-parse','HEAD')
  const here = git('rev-parse','--show-toplevel')
  console.log('Local snapshot. Fetch main first. Check open PRs and other machines separately.')
  console.log('main', git('rev-parse','--short',base), 'checkout', head.slice(0,8))
  const { log,state } = current()
  const errors = compare(log,state,at(base))
  const stale = git('diff','--name-only',git('merge-base',base,head),base,'--',...tracked)
  if (stale) errors.push('Reconcile newer records on main: ' + stale)
  for (const entry of git('worktree','list','--porcelain','-z').split('\0\0')) {
    const [where, commit, branch] = entry.split('\0')
    const path = where.slice(9)
    const oid = commit?.slice(5)
    if (!oid || path === here) continue
    const name = branch?.replace('branch refs/heads/', '') || 'detached'
    try {
      const fork = git('merge-base',base,oid)
      const changes = git('-C',path,'diff','--name-only',fork,'--',...tracked)
      const dirty = git('-C',path,'diff','--name-only','HEAD','--',...tracked)
      if (!changes && !dirty) continue
      console.log(name,oid.slice(0,8),dirty ? 'uncommitted edits' : 'branch edits',changes.split('\n').join(', '))
      const other = readFileSync(join(path,'DECISIONS.md'),'utf8')
      const issues: string[] = []
      const pending = parse(other,issues,!other.includes('<a id=')).rows.filter(r => !r.retired && !log.includes('| '+r.choice+' |'))
      if (issues.length) errors.push('Incomplete decision log in ' + name)
      for (const row of pending) console.log('  review', row.choice)
      if (dirty.split('\n').some(f => f && f !== 'AGENTS.md') || pending.length) errors.push('Review pending records in ' + name)
    } catch { errors.push('Could not compare ' + name) }
  }
  if (errors.length) { console.error(errors.join('\n')); process.exitCode = 1 }
}
