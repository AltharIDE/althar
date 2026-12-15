/** Whether a key is being typed into something, or is a command's: the lab's own keys leave it alone. */
export const isTyping = (event: KeyboardEvent) => {
  const target = event.target as HTMLElement | null
  return (
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    (target !== null && (target.isContentEditable || target.closest('input, textarea, [contenteditable="true"]') !== null))
  )
}
