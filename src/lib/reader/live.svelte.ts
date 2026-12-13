// The book open in the reader, for what lives outside it (a report picks up the page you're on).
import type { Ctl } from "./ctl.svelte";

export const live = $state({ c: null as Ctl | null });
