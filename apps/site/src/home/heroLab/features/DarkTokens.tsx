import dark from '../../../../../../packages/ui/src/styles/dark.css?raw'

/*
 * PROTOTYPE (heroLab): the app's own dark theme (the kit's dark.css), for
 * what stands under `[data-dark]` alone, so a live window can show the app as
 * a coder runs it at night while the page round it stays in daylight. Its one
 * block of tokens, moved off the root; written into the page as it renders,
 * so the prerender has it too.
 */

const SCOPED = `${dark.replace(":root[data-theme='dark']", '[data-dark]')}\n[data-dark] { color-scheme: dark; }`

export function DarkTokens() {
  return <style>{SCOPED}</style>
}
