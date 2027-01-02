<template>
  <section class="card" :class="{ open }" @click="toggle">
    <h2 v-if="title">{{ title.toUpperCase() }}</h2>
    <p v-else v-text="'Untitled'" />
    <ul>
      <li v-for="(item, i) in items" :key="item.id">{{ i }}: {{ item.label }}</li>
    </ul>
    <slot name="footer" :count="items.length" />
  </section>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'

const props = defineProps<{ title?: string; items: Array<{ id: string; label: string }> }>()
const open = ref(false)
const count = computed(() => props.items.length)
function toggle() {
  open.value = !open.value
}
</script>

<style scoped>
.card { padding: 8px; color: v-bind(color); }
.card.open h2 { font-weight: 600; }
</style>
