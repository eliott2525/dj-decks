"""What goes through several parts, as a DJ does it: a transition from the list to both decks."""
from pathlib import Path
import re
from hand import deck, expect, picture, run, until

WINDOW = Path(__file__).resolve().parents[2] / 'window'


def selectors(file):
    text = re.sub(r'/\*.*?\*/', '', file.read_text(), flags=re.S)
    text = re.sub(r'@[^{};]*\{', '{', text)
    # A comma inside of brackets doesn't end a selector.
    return [one.strip() for many in re.findall(r'([^{}]+)\{', text) for one in re.split(r',(?![^(]*\))', many)]


def test_no_part_dresses_the_pieces_of_another(page):
    """Two parts can take the same class for different things. Then a rule must name a place or a piece of its own part."""
    # window.css says where the pieces of all parts stand, so it may name them.
    rules = {file.name: selectors(file) for file in WINDOW.glob('*.css') if file.name != 'window.css'}
    screens = {'one', 'two', 'music'}  # On the body, for everybody
    pieces = lambda rule: set(re.findall(r'\.([a-zA-Z][\w-]*)', rule)) - screens
    named = {name: pieces(' '.join(all)) for name, all in rules.items()}
    # In base.css, a class behind another one is only a state of that piece.
    named['base.css'] = {found[1] for one in rules['base.css'] if (found := re.match(r'\.([\w-]+)', one))}
    clashes = [f'{rule} of {name} also means something in {other}' for name in rules for rule in rules[name]
               if name != 'base.css' and '#' not in rule and pieces(rule)
               for other in rules if other != name and pieces(rule) <= named[other]]
    assert not clashes, clashes


def test_two_songs_one_after_the_other(page):
    rows = page.locator('.row')
    rows.nth(0).dblclick()
    until(page, 'app.decks[0]')
    page.get_by_role('button', name='Play, deck A').click()
    until(page, 'app.moving(0)')
    # Deck A plays, so the next song goes onto the other one.
    rows.nth(2).dblclick()
    until(page, 'app.decks[1]')
    page.get_by_role('button', name='Play, deck B').click()
    until(page, 'app.moving(0) && app.moving(1)')
    assert [deck(page, n)['id'] for n in (0, 1)] == ['0', '2']
    # A song that is put on a playing deck stays out, and the window says why.
    page.evaluate('app.load(0, "4")')
    expect(page.locator('#decks .name.a')).to_contain_text('Deck A is playing')
    assert deck(page, 0)['id'] == '0'
    for name in ['Library', 'One deck', 'Two decks']:
        page.locator('#screens').get_by_role('button', name=name).click()
        page.wait_for_timeout(200)
        picture(page, name.replace(' ', '-'))
    assert page.evaluate('decksBeforeQuit()')


if __name__ == '__main__':
    run(globals())
