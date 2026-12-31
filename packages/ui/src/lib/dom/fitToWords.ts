/**
 * Makes a field as tall as the words in it, `tall` saying how tall that is from what they take. To be measured it is let
 * go of its height, down to a row; what it had is kept under it as margin meanwhile, so what it stands in never gets
 * shorter: a page or a thread at its end, beside it, would be moved up by the browser to fit, and stay there. Set outright
 * rather than left to `field-sizing`, under which the browser itself draws a field a line short for a moment as the last
 * letter of a line is deleted.
 */
export function fitToWords(field: HTMLTextAreaElement, tall: (words: number) => number) {
  const { style } = field
  style.marginBottom = style.height
  style.height = 'auto'
  style.height = `${tall(field.scrollHeight)}px`
  style.marginBottom = ''
}
