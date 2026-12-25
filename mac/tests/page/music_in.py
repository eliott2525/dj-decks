"""Music in: folders, the first start, progress, missing files, and a corrected key or tempo."""
from hand import asked, expect, run


def test_a_folder_is_added(page):
    page.get_by_role('button', name='Add music').click()
    expect(page.locator('#in')).to_contain_text('of 60')
    assert asked(page, 'choose') == [{}]


if __name__ == '__main__':
    run(globals())
