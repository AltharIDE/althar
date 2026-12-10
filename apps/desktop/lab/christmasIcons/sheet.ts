import { drawingOf } from './draw/catalog'
import { pictureOf } from './draw/picture'

/*
 * A plain sheet of icons, for drawing them: ?icons=jumper,spruce&size=240 shows each large on paper, then a row of
 * them at Dock sizes on paper and on ink. ?svg=1 puts the drawing inline instead of its PNG.
 */

const params = new URLSearchParams(window.location.search)
const keys = (params.get('icons') ?? 'jumper').split(',')
const size = Number(params.get('size') ?? 240)
const small = (params.get('small') ?? '128,64,48,32,16').split(',').map(Number)

const pictures = await Promise.all(
  keys.map(async (key) => {
    const one = drawingOf(key)
    return one.shipped ?? (await pictureOf(key, one.draw ?? (() => '')))
  }),
)

const sheet = document.getElementById('sheet')!
const big = document.createElement('div')
big.className = 'row light'
keys.forEach((key, i) => {
  const fig = document.createElement('figure')
  fig.innerHTML = `<img src="${pictures[i]}" width="${size}" height="${size}" alt=""><figcaption>${drawingOf(key).name}</figcaption>`
  big.append(fig)
})
sheet.append(big)
for (const tone of ['light', 'dark']) {
  const row = document.createElement('div')
  row.className = `row ${tone}`
  for (const s of small) {
    for (const picture of pictures) row.insertAdjacentHTML('beforeend', `<img src="${picture}" width="${s}" height="${s}" alt="">`)
    row.insertAdjacentHTML('beforeend', '<span style="width:12px"></span>')
  }
  sheet.append(row)
}
document.body.dataset.ready = ''
