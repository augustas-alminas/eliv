<script lang="ts">
  import './media.css';

  let {
    label,
    caption,
    ratio = '16 / 9',
    width,
  }: {
    /** What would be here, for a screen reader: "Screenshot, 16 by 9". */
    label: string;
    /** What would be here, on screen: "screenshot". */
    caption: string;
    /** The preview's aspect ratio: 16 by 9 by default. */
    ratio?: string;
    width?: string;
  } = $props();
</script>

<div class="vl-media" role="img" aria-label={label} style:--vl-media-ratio={ratio} style:--vl-media-max={width}>{caption}</div>
