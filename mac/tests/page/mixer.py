"""The strip of each deck, the headphones and the outputs."""
from hand import run


def test_the_volume_follows_the_hand(page):
    fader = page.get_by_role('slider', name='Volume, deck A')
    box = fader.bounding_box()
    page.mouse.move(box['x'] + box['width'] / 2, box['y'] + 8)
    page.mouse.down()
    page.mouse.move(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2, steps=6)
    page.mouse.up()
    page.wait_for_function('Math.abs(pretend.desk.controls.fader[0] - .5) < .05')


if __name__ == '__main__':
    run(globals())
