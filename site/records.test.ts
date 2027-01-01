import { expect, test } from 'bun:test'
import { read } from './content'
import { checkHandoff, checkControls, compare, studyControls } from './records'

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
  expect(compare(log + replacement.replace('Simplify', '2027-01-01. Simplify'), state, {log:changed,state}).join()).toContain('rewrote')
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

test('the 3D study accounts for every switch and each unwired proposal exactly once', () => {
  const model = studyControls()
  const guide = read('prototypes/player-3d/README.md')
  const pins = read('board/watch/src/pins.rs')
  const buttons = read('board/message/src/button.rs')
  expect(checkControls(model,pins,buttons,guide)).toEqual([])
  expect(checkControls([...model,'nudge'],pins,buttons,guide).join()).toContain('nudge')
  expect(checkControls(model,pins.replace('Key(Button::Play)','Free'),buttons,guide).join()).toContain('protocol')
  expect(checkControls(model,pins,buttons,guide.replace('`back`','')).join()).toContain('back')
})

test('player changes need a record while unrelated tooling can move independently', () => {
  expect(checkHandoff(['screen/src/lib.rs'])).toHaveLength(1)
  expect(checkHandoff(['screen/src/lib.rs','screen/SPEC.md'])).toEqual([])
  expect(checkHandoff(['site/build.ts'])).toEqual([])
})
