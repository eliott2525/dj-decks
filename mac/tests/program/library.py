"""Songs, playlists and corrections in the real program, and that all of them are there after quitting."""
from session import expect, run


async def test_what_was_changed_last_is_there_again(s):
    # The last changes are still on their way when the window closes.
    assert await s.page.evaluate("""async () => {
        const [alpha, beta] = app.songs.keys()
        app.change('playlistMake', { name: 'Tonight', ids: [alpha] })
        app.change('playlistAdd', () => ({ id: app.playlists.find(one => one.name === 'Tonight').key, ids: [beta] }))
        app.change('edit', { id: alpha, field: 'key', value: 'Am' })
        return decksBeforeQuit()
    }""")
    await s.end()
    again = await s.again()
    shown = await again.page.evaluate("""() => {
        const { ids } = app.playlists.find(one => one.name === 'Tonight'), all = [...app.songs.keys()]
        return [ids.map(id => all.indexOf(id)), app.songs.get(ids[0]).key, app.songs.size]
    }""")
    assert shown == [[0, 1], 'Am', 3], shown
    await expect(again.page.locator('#lists')).to_contain_text('Tonight')
    await again.quit()


async def test_a_listen_to_a_song_of_the_list(s):
    await s.page.evaluate('app.hear([...app.songs.keys()][0])')
    await s.until('app.hearing?.time > .3')
    await s.page.evaluate('app.hush()')
    await s.until('!app.hearing')
    await s.quit()


async def test_a_change_that_the_program_refuses(s):
    said = await s.page.evaluate("""async () => {
        await app.change('playlistMake', { name: 'One' })
        await app.change('playlistMake', { name: 'Two' })
        const { key } = app.playlists.find(one => one.name === 'Two')
        await app.change('playlistName', { id: key, name: 'One' }).catch(() => {})
        return [app.playlists.map(one => one.name), document.getElementById('say').textContent]
    }""")
    assert {'One', 'Two'} <= set(said[0]) and said[1], said
    await s.quit()


if __name__ == '__main__':
    run(globals())
