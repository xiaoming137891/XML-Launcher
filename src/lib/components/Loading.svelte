<script lang="ts">
  import LoadingSpinner from './LoadingSpinner.svelte';

  interface Props {
    text?: string;
    inline?: boolean;
  }
  let { text = '加载中…', inline = false }: Props = $props();
</script>

<LoadingSpinner {inline} {text} />
