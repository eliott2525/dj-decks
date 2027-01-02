import { expect, test } from 'bun:test'
import { read } from './content'
import { checkHandoff, checkControls, compare, pendingTopics, studyControls } from './records'

const state = '**Now: chapter 5, Pi.** Updated 2027-01-01.\n## Next step\nTry a stick.'
const row = '| 2026-12-26 | Use a homemade wheel | Choose the fit <a id="wheel"></a> |'
const log = '## Decided\n' + row + '\n## Still open\n## Replaced\n'
const base = { log, state }
const replacement = '| 2027-01-01 | Change the support | Simplify assembly <a id="support"></a> |'
const changed = log.replace(row, replacement) + row.replace('Choose the fit','2027-01-01. See [new design](#support)')

test('a dated replacement preserves the decision and retires its incoming links', () => {
  expect(compare(changed, state, base)).toEqual([])
  expect(compare(changed, state, base, { 'board/SPEC.md': '[wheel](../DECISIONS.md#wheel)' }).join()).toContain('retired')
  expect(compare(changed.replace('2027-01-01. See', 'See'), state, base).join()).toContain('replacement date')
  expect(compare(changed.replace('[new design](#support)', 'later study'), state, base).join()).toContain('replacement link')
  expect(compare(changed.replace('#support', '#wheel'), state, base).join()).toContain('replacement link')
  expect(compare(log + replacement.replace('Simplify', '2027-01-01. Simplify'), state, {log:changed,state}).join()).toContain('rewrote')
})

test('a question can be clarified or answered but its topic cannot disappear', () => {
  const question = '| Which support? <a id="support"></a> | 7 |'
  const asked = log.replace('## Still open', '## Still open\n' + question)
  const prior = {log:asked, state}
  expect(compare(asked.replace('Which', 'What kind of'), state, prior)).toEqual([])
  expect(compare(log.replace(row, row+'\n'+replacement), state, prior)).toEqual([])
  expect(compare(log, state, prior).join()).toContain('Lost open question')
  expect(compare(asked.replace('id="support"', 'id="wheel"'), state).join()).toContain('Duplicate')
  expect(compare(asked.replace(' <a id="support"></a>', ''), state).join()).toContain('Incomplete question')
})

test('historical replacements can form a chain but cannot point in a circle', () => {
  const latest = '| 2027-01-01 | Use a bearing | Test the fit <a id="bearing"></a> |'
  const chain = changed.replace(replacement, latest) + '\n' +
    replacement.replace('Simplify assembly','2027-01-01. Use a [bearing](#bearing)')
  expect(compare(chain, state, {log:changed,state})).toEqual([])
  expect(compare(chain.replace('#bearing', '#wheel'), state).join()).toContain('circular')
  expect(compare(chain.replace('#support', '#bearing'), state, {log:changed,state}).join()).toContain('Reason changed')
})

test('dependent decisions can follow a replacement without rewriting evidence', () => {
  const dependent = '| 2026-12-27 | Test the [wheel](#wheel) | Measure the [wheel](#wheel) using [this method](test.md) <a id="trial"></a> |'
  const withTrial = (s: string) => s.replace('## Still open', dependent + '\n## Still open')
  const prior = { state, log: withTrial(log) }
  const updated = withTrial(changed).replaceAll('](#wheel)', '](#support)')
  expect(compare(updated, state, prior)).toEqual([])
  expect(compare(withTrial(changed), state, prior).join()).toContain('retired')
  expect(compare(updated.replace('Measure', 'Ignore'), state, prior).join()).toContain('Reason changed')
  expect(compare(updated.replace('test.md', 'other.md'), state, prior).join()).toContain('Reason changed')
  expect(compare(updated.replace('](#support)', '](#trial)'), state, prior).join()).toContain('rewrote')
})

test('drops, edits in place, duplicate IDs and repeated choices fail', () => {
  for (const bad of [log.replace(row,replacement),log.replace('homemade','salvaged'),log.replace('Choose','Ignore'),
    log.replace(row,row+'\n'+replacement.replace('support"', 'wheel"')),log.replace(row,row+'\n'+row.replace('wheel"','other"')),
    log.replace('12-26','02-30'),log.replace('Choose the fit ',''),log.replace('id="wheel"','id=""')])
    expect(compare(bad, state, base).length).toBeGreaterThan(0)
})

test('a branch cannot silently rewind the chapter, empty the next step or keep an old date', () => {
  for (const s of [state.replace('chapter 5','chapter 3'),state.replace('Try a stick.',''),state.replace('2027-01-01','2026-12-25')])
    expect(compare(log,s,base).length).toBeGreaterThan(0)
})

test('legacy migration still protects the Mac rows', () => {
  const prior = {log:log.replace(' <a id="wheel"></a>',''),state}
  expect(compare(log,state,{ ...prior, log:prior.log+"Nothing yet." })).toEqual([])
  expect(compare(log,state,prior)).toEqual([])
  expect(compare(log.replace(row,replacement),state,prior).join()).toContain('Lost')
})

test('worktrees report changed evidence, deleted and replaced topics, including history', () => {
  for (const other of [log.replace('Choose','Inspect'), log.replace(row,''), log.replace('id="wheel"', 'id="rim"'), changed])
    expect(pendingTopics(log, other, log)).toContain('wheel')
  expect(pendingTopics(changed, changed.replace('See','Try'), changed)).toContain('wheel')
  expect(pendingTopics(log, changed, changed)).toEqual([])
  expect(pendingTopics(log, log, changed)).toEqual([])
  const legacy = log.replace(' <a id="wheel"></a>', '')
  expect(pendingTopics(legacy,legacy.replace('Choose','Inspect'),log).join()).toContain('homemade')
  expect(pendingTopics(legacy,legacy,log)).toEqual([])
})

test('the 3D study accounts for every switch and each unwired proposal exactly once', () => {
  const model = studyControls()
  const guide = read('prototypes/player-3d/README.md')
  const pins = read('board/watch/src/pins.rs')
  const buttons = read('board/message/src/button.rs')
  expect(checkControls(model,pins,buttons,guide)).toEqual([])
  expect(checkControls([...model,'nudge'],pins,buttons,guide).join()).toContain('nudge')
  expect(checkControls(model,pins.replace('Key(Button::Play)','Free'),buttons,guide).join()).toContain('protocol')
  const swapped = buttons.replace('JumpBack = 7','JumpBack = 8').replace('JumpAhead = 8','JumpAhead = 7')
  expect(checkControls(model,pins,swapped,guide).join()).toContain('JumpBack')
  expect(checkControls(model,pins,buttons.replace('Hand = 31','Hand = 30'),guide).join()).toContain('Hand')
  expect(checkControls(model,pins,buttons,guide.replace('`back`','')).join()).toContain('back')
})

test('player changes need a record while unrelated tooling can move independently', () => {
  expect(checkHandoff(['screen/src/lib.rs'])).toHaveLength(1)
  expect(checkHandoff(['screen/src/lib.rs','screen/SPEC.md'])).toEqual([])
  expect(checkHandoff(['screen/src/lib.rs','mixer/SPEC.md'])).toHaveLength(1)
  expect(checkHandoff(['screen/src/lib.rs','mixer/src/lib.rs','mixer/SPEC.md']).join()).toContain('screen')
  expect(checkHandoff(['screen/src/lib.rs','STATE.md'],'[result](../../screen/SPEC.md#trial)')).toEqual([])
  expect(checkHandoff(['screen/src/lib.rs','STATE.md'],'[result](mixer/SPEC.md)')).toHaveLength(1)
  expect(checkHandoff(['site/build.ts'])).toEqual([])
})
