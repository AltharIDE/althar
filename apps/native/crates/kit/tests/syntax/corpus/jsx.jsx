import React from 'react'

export const List = ({ items = [], onPick }) => (
  <ul className="list">
    {items.map((item) => (
      <li key={item.id} onClick={() => onPick(item)} data-done={item.done ? 'yes' : 'no'}>
        <strong>{item.title}</strong> <em>by {item.by ?? 'someone'}</em>
      </li>
    ))}
    {items.length === 0 && <li className="empty">Nothing yet</li>}
  </ul>
)

function App() {
  const [picked, setPicked] = React.useState(null)
  return <List items={[{ id: 1, title: 'One' }]} onPick={setPicked} />
}
