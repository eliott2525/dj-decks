"""Music out: playlists onto a stick, for the player."""
from hand import expect, run


def test_the_way_out_is_there(page):
    expect(page.locator('#out').get_by_role('button').first).to_be_visible()


if __name__ == '__main__':
    run(globals())
