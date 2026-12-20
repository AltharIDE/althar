<script lang="ts">
  import { onMount } from 'svelte'

  export let title: string = 'Untitled'
  let items: string[] = []
  $: count = items.length

  onMount(async () => {
    items = await (await fetch('/items')).json()
  })
</script>

<section class="card" class:open={count > 0} on:click={() => (items = [])}>
  <h2>{title}</h2>
  {#if count === 0}
    <p>Nothing yet</p>
  {:else}
    {#each items as item, i (item)}
      <li>{i}: {item}</li>
    {/each}
  {/if}
  {@html '<b>bold</b>'}
</section>

<style>
  .card { padding: 8px; }
  .open h2 { font-weight: 600; }
</style>
