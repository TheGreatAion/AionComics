<script lang="ts" module>
  import type { Component } from "svelte";

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  type Loader = () => Promise<{ default: Component<any> }>;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const resolved = new Map<Loader, Component<any>>();

  export function warmComponent(load: Loader) {
    if (resolved.has(load)) return;
    load().then((m) => resolved.set(load, m.default)).catch(() => {});
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let { load, props = {} }: { load: Loader; props?: Record<string, any> } = $props();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  let Comp = $state.raw<Component<any> | null>(untrack(() => resolved.get(load) ?? null));

  $effect(() => {
    const loader = load;
    const hit = resolved.get(loader);
    if (hit) {
      Comp = hit;
      return;
    }
    Comp = null;
    let live = true;
    loader().then((m) => {
      resolved.set(loader, m.default);
      if (live) Comp = m.default;
    });
    return () => {
      live = false;
    };
  });
</script>

{#if Comp}
  <Comp {...props} />
{/if}
