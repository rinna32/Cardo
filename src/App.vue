<script setup lang="ts">
</script>

<template>
  <main class="shell">
    <p class="eyebrow">Моя библиотека</p>
    <h1 class="display">Карточки</h1>
  </main>
</template>

<style>
:root {
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Helvetica Neue", Arial, sans-serif;
  color: #14110f;
  background-color: #f6f1e7;
  -webkit-font-smoothing: antialiased;
}

body {
  margin: 0;
}

.shell {
  padding: 48px 24px;
}

.eyebrow {
  font-family: ui-monospace, "SF Mono", Menlo, monospace;
  font-size: 11px;
  letter-spacing: 0.16em;
  text-transform: uppercase;
  color: #8a7f70;
  margin: 0;
}

.display {
  font-family: ui-serif, "New York", Georgia, "Times New Roman", serif;
  font-weight: 600;
  font-size: 42px;
  letter-spacing: -0.025em;
  margin: 6px 0 0;
}
</style>
