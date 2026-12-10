// Makes a smaller copy of a shot, to look at: node lab/christmasIcons/shrink.mjs <in.png> <out.png> <width> [left top width height]
import sharp from '../../../../node_modules/.bun/sharp@0.35.5/node_modules/sharp/dist/index.mjs'
const [input, out, width, ...crop] = process.argv.slice(2)
let image = sharp(input)
if (crop.length === 4) {
  const [left, top, w, h] = crop.map(Number)
  image = image.extract({ left, top, width: w, height: h })
}
await image
  .resize({ width: Number(width) })
  .png()
  .toFile(out)
