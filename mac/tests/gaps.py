"""Whether the app loses more blocks of sound than the Mac takes from everybody. For mix_on_a_mac.sh.

    python3 tests/gaps.py alone CONTROL CONTROL START END      only says what the controls lost in that time
    python3 tests/gaps.py judge CONTROL CONTROL ROUND [ROUND]  0: fine, 1: it is the app, 3: measure once more
    python3 tests/gaps.py                                      tests the verdicts

A round is a file with a line "at NAME TIME" for each action of the hand, for "quiet", when the hands rest, and for "end",
and with the lines "gaps0 ...", "recent ..." and "lates ..." that the page said last (mix_on_a_mac.js).

GitHub's Mac loses blocks in every program: in run 51725087698, two that only did a sum of 0.13 ms lost 9 and 5 of them in
two minutes, and the app 7. So the app is measured beside two such programs (control.c). A round is red in two cases:

- the app has more gaps than both controls together;
- the middle value of the longest block of each second is above half of the time that a block has. Then our own code is
  slow, and not only once.

The step fails when two rounds after each other are red, or when the app has a gap at the same action of the hand in both
of them, whatever the controls do.
"""
import statistics
import sys
import tempfile

SLOW = .5


def within(gaps, start, end):
    return [gap for gap in gaps if start <= gap['at'] < end]


def count(gaps):
    return sum(gap['count'] for gap in gaps)


def look(one):
    """What is wrong in this round, and the actions of the hand at which the app had a gap."""
    app = within(one['app'], one['start'], one['end'])
    controls = [within(gaps, one['start'], one['end']) for gaps in one['controls']]
    middle = statistics.median(one['recent']) if one['recent'] else 1
    wrong = []
    if count(app) > sum(map(count, controls)):
        wrong.append(f'{count(app)} gaps, and {" and ".join(str(count(gaps)) for gaps in controls)} in the controls')
    if middle > SLOW:
        wrong.append(f'the longest block of a second mostly takes {middle:.2f} of its time')
    actions = [*one['actions'], ('quiet', one['quiet'])]
    hit = {name for (name, start), (_, end) in zip(actions, actions[1:]) if within(app, start, end)}
    return wrong, hit, middle, app, controls


def judge(rounds, tell=print):
    looks = [look(one) for one in rounds]
    for n, (one, (wrong, hit, middle, app, controls)) in enumerate(zip(rounds, looks), 1):
        tell(f'Round {n}, {one["end"] - one["start"]:.0f} seconds: ' + ('RED, ' + ', and '.join(wrong) if wrong else 'green'))
        tell(f'  the middle of the longest blocks: {middle:.2f} of its time, from {len(one["recent"])} seconds')
        for name, gaps in [('app', app)] + [(f'control {i}', gaps) for i, gaps in enumerate(controls, 1)]:
            tell(f'  {name}: {count(gaps)}' + ''.join(
                f'\n    {gap["at"] - one["start"]:6.2f} s  {gap["why"]}, {gap["count"]}, our own time {gap["ms"]:.2f} ms' for gap in gaps))
        if hit:
            tell('  at the hand: ' + ', '.join(sorted(hit)))
    if len(looks) < 2:
        # A second round is needed when this one is red, or when a gap came at the hand.
        return 'again' if looks[0][0] or looks[0][1] else ''
    first, second = looks[-2:]
    if same := first[1] & second[1]:
        return 'the app had a gap in both rounds at the same action: ' + ', '.join(sorted(same))
    if first[0] and second[0]:
        return 'both rounds are red: ' + '; '.join(first[0] + second[0])
    return ''


def lost(at, why, number, ms):
    return {'at': float(at), 'why': why, 'count': int(number), 'ms': float(ms)}


def control(path):
    lines = open(path).read().splitlines()
    return [lost(*line.split()[1:]) for line in lines if line.startswith('gap ')]


def a_round(path, controls):
    lines = open(path).read().splitlines()
    times = [(name, float(at)) for line in lines if line.startswith('at ') for name, at in [line.split()[1:]]]
    end = dict(times)['end']
    gaps, recent = page(lines, end)
    return {'start': times[0][1], 'end': end, 'quiet': dict(times)['quiet'], 'actions': times[:-2],
            'app': gaps, 'controls': controls, 'recent': recent}


def page(lines, since=0):
    """What the page said. In run 51729364181 its line had stopped 20 seconds before, and the verdict was green. So lines
    from before the end of the round, or with a gap missing, are no answer."""
    said = {line.split()[0]: dict(word.split('=', 1) for word in line.split()[1:]) for line in lines if '=' in line}
    for name in ['lates', 'recent']:
        assert name in said, f'the page never said "{name}"'
        assert float(said[name]['now']) >= since, f'the line "{name}" stopped {since - float(said[name]["now"]):.1f} seconds before the end'
    gaps = [lost(*gap.split(',')) for name in said if name.startswith('gaps') for gap in said[name]['when'].split(';')]
    # A gap of the last moment can stand there before it is counted.
    assert count(gaps) >= int(said['lates']['all']), f'the page counted {said["lates"]["all"]} gaps and named only {count(gaps)}'
    return sorted(gaps, key=lambda gap: gap['at']), [float(n) for n in said['recent']['recent'].split(',')]


def test():
    gap = lambda at, number=1: {'at': at, 'why': 'leftOut', 'count': number, 'ms': .2}
    def one(app=(), a=(), b=(), recent=(.1, .2, .3)):
        return {'start': 100, 'end': 130, 'quiet': 110, 'actions': [('volume', 101), ('low', 104), ('ear', 107)],
                'app': list(app), 'controls': [list(a), list(b)], 'recent': list(recent)}
    quiet = lambda *_: None
    say = lambda *rounds: judge(rounds, quiet)
    assert say(one()) == ''
    # As many as both together is no more than the Mac takes. One more is red, and a gap of two blocks counts as two.
    assert say(one([gap(115), gap(120)], [gap(116)], [gap(121)])) == ''
    assert say(one([gap(115), gap(120)], [gap(116)])) == 'again'
    assert say(one([gap(115, 2)], [gap(116)])) == 'again'
    # What came before or after the round doesn't count.
    assert say(one([gap(99), gap(130)])) == ''
    # A gap at the hand asks for a second round, also when the controls had more.
    assert say(one([gap(105)], [gap(105, 3)])) == 'again'
    assert say(one([gap(105)], [gap(105, 3)]), one()) == ''
    assert say(one([gap(105)], [gap(105, 3)]), one([gap(102)], [gap(102, 3)])) == ''
    assert 'low' in say(one([gap(105)], [gap(105, 3)]), one([gap(106)], [gap(102, 3)]))
    # Red once can be the Mac. Red twice isn't.
    assert say(one([gap(115)]), one()) == ''
    assert 'both rounds' in say(one([gap(115)]), one([gap(125)]))
    # Slow all the time, without a gap. One slow second says nothing.
    assert say(one(recent=[.1, .1, .9])) == ''
    assert 'mostly takes' in say(one(recent=[.6, .7, .2]), one(recent=[.6, .7, .8]))
    # A page that said nothing is no proof.
    assert say(one(recent=[])) == 'again'
    # What the page and a control write is what is read.
    with tempfile.TemporaryDirectory() as home:
        def write(name, text):
            with open(f'{home}/{name}', 'w') as file:
                file.write(text)
            return f'{home}/{name}'
        lost_by = control(write('control', 'gap 105.250 tookTooLong 1 6.21\nend 900 blocks\n'))
        assert lost_by == [{'at': 105.25, 'why': 'tookTooLong', 'count': 1, 'ms': 6.21}]
        told = a_round(write('round', 'at volume 101.0\nat low 104.5\nat quiet 110\nat end 130\n'
                             'gaps0 when=99.5,readyTooLate,1,0.2;105.001,leftOut,2,0.61\nrecent now=131 recent=0.1,0.32\n'
                             'lates now=131.2 all=3 slowest=2,decks,1,1,mixer,0\n'), [lost_by, []])
        assert (told['start'], told['quiet'], told['end'], told['recent']) == (101, 110, 130, [.1, .32])
        assert told['actions'] == [('volume', 101), ('low', 104.5)] and [gap['count'] for gap in told['app']] == [1, 2]
        assert look(told)[1] == {'low'} and say(told) == 'again'
        times, recents = 'at volume 101.0\nat quiet 110\nat end 130\n', 'recent now=131 recent=0.1\n'
        assert say(a_round(write('quiet', times + recents + 'lates now=131 all=0 slowest=none\n'), [[], []])) == ''
        # A page that stopped, or that names fewer gaps than it counts, gets no verdict.
        for wrong in ['lates now=129 all=0', 'lates now=131 all=2', '']:
            try:
                a_round(write('wrong', times + recents + wrong + '\n'), [[], []])
            except AssertionError:
                continue
            raise SystemExit(f'"{wrong}" got a verdict')
    print('The verdicts are right.')


def main(way=None, *given):
    if way is None:
        return test()
    controls = [control(path) for path in given[:2]]
    if way == 'alone':
        start, end = map(float, given[2:])
        for n, gaps in enumerate(controls, 1):
            inside = within(gaps, start, end)
            print(f'MEASURED: control {n} alone, {end - start:.0f} seconds: {count(inside)} gaps' + ''.join(
                f'\n    {gap["at"] - start:6.2f} s  {gap["why"]}, {gap["count"]}, its own time {gap["ms"]:.2f} ms' for gap in inside))
        return 0
    said = judge([a_round(path, controls) for path in given[2:]])
    print('VERDICT:', {'': 'fine', 'again': 'measure once more'}.get(said, said))
    return {'': 0, 'again': 3}.get(said, 1)


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:]))
