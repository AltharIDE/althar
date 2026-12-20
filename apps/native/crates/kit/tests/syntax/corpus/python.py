"""A module docstring."""
from __future__ import annotations

import asyncio
from dataclasses import dataclass, field
from typing import Iterable, Optional

LIMIT: int = 0x10 + 1_000 + 3.5j.imag


@dataclass(frozen=True)
class Item:
    """One item, with its kind."""

    id: str
    kind: str = "reply"
    tags: list[str] = field(default_factory=list)

    def label(self, *, upper: bool = False) -> str:
        text = f"{self.kind}:{self.id!r} ({len(self.tags)} tags)"
        return text.upper() if upper else text


async def read(items: Iterable[Item], limit: Optional[int] = None) -> list[Item]:
    out = []
    for i, item in enumerate(items):
        if limit is not None and i >= limit:
            break
        elif item.kind not in ("reply", "tool") or not item.id:
            continue
        out.append(item)
    await asyncio.sleep(0)
    return [x for x in out if x.id.startswith(r"\d") is False]


lambda x, y=2: x ** y // 3 % 4
raise ValueError(b"bytes", 'café 😀') from None
