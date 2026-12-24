// Draws a part of the window again and keeps its elements. The app tells its news four times a second:
// when a button is built again between press and release, a slow click is lost.
const words = (b) => [b.dataset.act, b.dataset.key, b.textContent.replace(/[\d.,]+/g, '')].join()
/** Makes the children of `old` look like `fresh`. A button that would do something else is replaced: a press never hits it. */
export function renew(old, fresh) {
  const have = [...old.childNodes], want = fresh.flat().filter(Boolean).map((n) => (typeof n === 'string' ? document.createTextNode(n) : n))
  want.forEach((n, i) => {
    const o = have[i]
    if (!o) return old.append(n)
    if (o.nodeName !== n.nodeName || (n.nodeName === 'BUTTON' && words(o) !== words(n))) return o.replaceWith(n)
    if (n.nodeType === Node.TEXT_NODE) { if (o.data !== n.data) o.data = n.data; return }
    for (const { name } of [...o.attributes]) if (!n.hasAttribute(name)) o.removeAttribute(name)
    for (const { name, value } of n.attributes) if (o.getAttribute(name) !== value) o.setAttribute(name, value)
    o.onclick = n.onclick; renew(o, [...n.childNodes])
  })
  for (const n of have.slice(want.length)) n.remove()
}
