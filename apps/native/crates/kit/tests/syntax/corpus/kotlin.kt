package dev.althar.store

import kotlinx.coroutines.flow.Flow

/** A thread's item. */
data class Item(val id: String, val kind: Kind = Kind.REPLY, val tags: List<String> = emptyList())

enum class Kind { REPLY, TOOL }

sealed interface Event {
    object Opened : Event
    data class Moved(val from: Int, val to: Int) : Event
}

class Store(private val limit: Int = 1_000) {
    private val items = mutableListOf<Item>()

    suspend fun load(source: Flow<Item>): Int {
        source.collect { item ->
            if (items.size < limit && item.id.isNotBlank()) items += item
        }
        return items.size
    }

    fun label(item: Item?): String = when (item?.kind) {
        Kind.REPLY -> "Reply ${item.id} (${item.tags.size})"
        Kind.TOOL -> "Tool $item"
        null -> "none"
    }

    companion object {
        const val NAME = "store"
        val RATIO = 1.5e3f
    }
}
