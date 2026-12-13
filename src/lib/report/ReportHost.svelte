<script lang="ts">
  // Everything of a report that shows: the box, marking up a screenshot, the tools working on the
  // window, a sent report's replies, the note after a crash and the note when the team answers.
  import { rep } from "./report.svelte";
  import ReportSheet from "./ReportSheet.svelte";
  import Markup from "./Markup.svelte";
  import PointAt from "./PointAt.svelte";
  import Recorder from "./Recorder.svelte";
  import ReportThread from "./ReportThread.svelte";
  import CrashNote from "./CrashNote.svelte";
  import ReplyNote from "./ReplyNote.svelte";
</script>

{#if rep.report && !rep.hidden && !rep.markup}<ReportSheet />{/if}
{#if rep.markup}<Markup />{/if}
{#if rep.tool === "point"}<PointAt />{/if}
{#if rep.tool === "steps" || rep.tool === "clip"}<Recorder />{/if}
{#if rep.thread && !rep.report}<ReportThread />{/if}
{#if rep.crash && !rep.report}<CrashNote />{:else if rep.news.length && !rep.report && !rep.thread}<ReplyNote />{/if}
